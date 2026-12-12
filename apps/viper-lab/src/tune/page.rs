//! What the tuner prints and writes: the space, a run's summary, and the report
//! (`tune.md`, `tune.json`): each program's candidates ranked with their reasons, the
//! points over all programs with the held-out ones apart, and the game's comparisons.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use anyhow::Result;
use viper_record::Comparison;
use viper_record::stats::median;

use super::ReportArgs;
use super::eval::{Fidelity, Outcome, status_name};
use super::holdout;
use super::rank::{self, Candidate, Tally};
use super::record::{self, Entry};
use super::search::Trail;
use super::space::{NEEDS, Space};
use crate::json::Json;

pub fn space(space: &Space, digests: &[String]) -> String {
    let mut text = String::new();
    let distinct: BTreeSet<&String> = digests.iter().collect();
    writeln!(
        text,
        "{} switches searched, {} points ({} options digests){}",
        space.dims.len(),
        space.points.len(),
        distinct.len(),
        if space.inexact {
            ", inexact values included: a study only"
        } else {
            ""
        }
    )
    .unwrap();
    for dim in &space.dims {
        let values: Vec<String> = dim
            .values
            .iter()
            .map(|v| format!("{}{}", v.text, if v.exact { "" } else { " (inexact)" }))
            .collect();
        writeln!(
            text,
            "  {}: {} — {}",
            dim.switch.name,
            values.join(", "),
            dim.switch.why
        )
        .unwrap();
    }
    writeln!(text, "kept at their default:").unwrap();
    for (name, why) in &space.kept {
        writeln!(text, "  {name}: {why}").unwrap();
    }
    writeln!(text, "dependencies:").unwrap();
    for (switch, value, other, allowed) in NEEDS {
        writeln!(
            text,
            "  {switch}={value} needs {other} in {}",
            allowed.join(", ")
        )
        .unwrap();
    }
    text
}

/// The least, the median and the most of `values`, with `decimals`.
fn spread(values: &mut [f64], decimals: usize) -> String {
    if values.is_empty() {
        return "-".to_owned();
    }
    values.sort_by(f64::total_cmp);
    let (least, most) = (values[0], values[values.len() - 1]);
    format!(
        "{least:.decimals$} / {:.decimals$} / {most:.decimals$}",
        median(values)
    )
}

/// A run's numbers: evaluations, refusals, distinct DXILs by program, time.
pub fn run_summary(
    space: &Space,
    trails: &[Trail],
    new: usize,
    seconds: f64,
    fidelity: Fidelity,
) -> String {
    let all: Vec<&Outcome> = trails.iter().flatten().map(|(_, o)| o).collect();
    let count = |name: &str| all.iter().filter(|o| status_name(o.status) == name).count();
    let mut distinct: Vec<f64> = trails
        .iter()
        .map(|t| {
            let classes: BTreeSet<String> = t
                .iter()
                .filter(|(_, o)| o.feasible())
                .map(|(_, o)| o.class(fidelity))
                .collect();
            classes.len() as f64
        })
        .collect();
    let total: f64 = distinct.iter().sum();
    let mut ms: Vec<f64> = all.iter().map(|o| 1e3 * o.seconds).collect();
    format!(
        "{} programs, {} points each in the space; {} evaluations at {} ({new} new, {} from the journal), \
         {} refused, {} failed; distinct DXILs a program (min / median / max): {}, {total} in all, \
         {:.2} points a DXIL; ms a translation (min / median / max): {}; {seconds:.2} s wall",
        trails.len(),
        space.points.len(),
        all.len(),
        fidelity.name(),
        all.len() - new,
        count("refused"),
        count("failed"),
        spread(&mut distinct, 0),
        all.len() as f64 / total.max(1.0),
        spread(&mut ms, 3)
    )
}

fn cell(t: &Tally) -> [String; 5] {
    [
        format!("{} of {}", t.changed, t.programs),
        t.infeasible.to_string(),
        t.compiled.to_string(),
        t.vector_pct
            .map_or("-".to_owned(), |v| format!("{v:+.2} %")),
        format!("{} / {}", t.better, t.worse),
    ]
}

fn tally_json(t: &Tally) -> Json {
    Json::obj([
        ("programs", Json::from(t.programs as u64)),
        ("changed", Json::from(t.changed as u64)),
        ("infeasible", Json::from(t.infeasible as u64)),
        ("compiled", Json::from(t.compiled as u64)),
        ("vector_pct", Json::from(t.vector_pct)),
        ("better", Json::from(t.better as u64)),
        ("worse", Json::from(t.worse as u64)),
    ])
}

fn isa_cell(isa: Option<&Outcome>) -> String {
    let Some(isa) = isa.filter(|o| o.feasible()) else {
        return "-".to_owned();
    };
    let n = |name: &str| isa.counter(name).map_or("?".to_owned(), |v| v.to_string());
    format!(
        "{} / {} / {} / {}",
        n("vector"),
        n("scalar"),
        n("vgprs"),
        n("scratch_bytes")
    )
}

fn game_cell(c: Option<&Comparison>) -> String {
    let Some(c) = c else { return "-".to_owned() };
    format!(
        "B/A {:.3} [{:.3}, {:.3}] {:?}, {} runs a side (confirm in a new campaign)",
        c.ratio.estimate,
        c.ratio.low,
        c.ratio.high,
        c.verdict,
        c.candidate.runs.len()
    )
}

fn candidate_json(space: &Space, c: &Candidate, game: Option<&Comparison>) -> Json {
    let labels = c
        .points
        .iter()
        .map(|&n| Json::from(space.label(&space.points[n]).as_str()));
    let counters =
        |o: &Outcome| Json::obj(o.counters.iter().map(|(k, v)| (k.as_str(), Json::from(*v))));
    Json::obj([
        ("state", Json::from(c.state.name())),
        ("points", Json::Arr(labels.collect())),
        ("dxil", Json::from(c.translation.dxil.as_deref())),
        ("dxil_counters", counters(&c.translation)),
        (
            "isa",
            Json::from(c.isa.as_ref().and_then(|o| o.isa.as_deref())),
        ),
        ("isa_counters", c.isa.as_ref().map_or(Json::Null, counters)),
        (
            "reasons",
            Json::Arr(c.reasons.iter().map(|r| Json::from(r.as_str())).collect()),
        ),
        ("game", game.map_or(Json::Null, |g| serde_json_to(&g.ratio))),
    ])
}

fn serde_json_to(value: &impl serde::Serialize) -> Json {
    Json::parse(&serde_json::to_string(value).unwrap_or_default()).unwrap_or(Json::Null)
}

/// `tune.md` and `tune.json` in the report's folder.
pub fn write(
    args: &ReportArgs,
    entries: &[Entry],
    space: &Space,
    digests: &[String],
    weights: &BTreeMap<String, f64>,
) -> Result<()> {
    let known = rank::known(entries, digests);
    let facts = holdout::read(&args.out)?;
    let split = holdout::split(&facts, weights, args.hold_out);
    let train: BTreeSet<String> = known
        .programs
        .keys()
        .filter(|k| !split.held_out.contains(*k))
        .cloned()
        .collect();
    let held: BTreeSet<String> = known
        .programs
        .keys()
        .filter(|k| split.held_out.contains(*k))
        .cloned()
        .collect();
    let games = record::comparisons(&args.out)?;
    let margin = args.margin_pct / 100.0;
    let mut md = String::new();
    let fidelity = known.fidelity.map_or("none", Fidelity::name);
    let reached = if known.isa.is_empty() { fidelity } else { "l2" };
    writeln!(md, "# Autotuning of the translation strategies\n").unwrap();
    writeln!(
        md,
        "Translator `{}`, translations at {fidelity}, ISAs of {} DXILs{}. {} switches searched, {} points{}.\n",
        &larp_shader::SOURCES[..16],
        known.isa.len(),
        if known.compiler.is_empty() {
            String::new()
        } else {
            format!(" (compiler {:?})", known.compiler)
        },
        space.dims.len(),
        space.points.len(),
        if space.inexact { ", inexact values included: a study only" } else { "" },
    )
    .unwrap();
    writeln!(
        md,
        "No count here is a verdict on performance. L0 and L1 only deduplicate and reject on hard criteria; \
         L2 ranks by Pareto front with a margin of {} %, to choose what the game measures; only L3 times, \
         confirmed in a second campaign, decide.\n",
        args.margin_pct
    )
    .unwrap();
    writeln!(
        md,
        "## Held out\n\n{} of {} programs held out (one group of near-duplicates in {}, by hash, each stratum \
         with some). They choose nothing: the global table ranks on the others.\n\n| stratum | programs | held out |\n|---|---:|---:|",
        held.len(),
        known.programs.len(),
        args.hold_out
    )
    .unwrap();
    for (stratum, [n, out]) in &split.strata {
        writeln!(md, "| {stratum} | {n} | {out} |").unwrap();
    }
    let held_out = |k: &str| held.contains(k);
    let rows = rank::global(space, &known, &train, weights);
    let alike: usize = rows.iter().map(|(points, _)| points.len()).sum();
    writeln!(
        md,
        "\n## Global\n\nThe points as the game would take them, for every program. Points that give every program \
         the same output are one row, the simplest named: {} rows for {alike} points, and {} points give every \
         program base's output. Ranked, on the programs not held out, by the change of the ISA's vector \
         instructions weighted by the card's time where known (a static count, not a verdict); rows without ISAs \
         follow, by how many programs they change (not a ranking).\n\n\
         | point | points alike | changed | infeasible | compiled | vector | better / worse | held out: changed | infeasible | compiled | vector | better / worse |\n\
         |---|---:|---|---:|---:|---:|---|---|---:|---:|---:|---|",
        rows.len(),
        space.points.len() - alike
    )
    .unwrap();
    let mut global = Vec::new();
    for (points, t) in &rows {
        let h = rank::tally(&known, points[0], &held_out, weights);
        let label = space.label(&space.points[points[0]]);
        writeln!(
            md,
            "| {label} | {} | {} | {} |",
            points.len(),
            cell(t).join(" | "),
            cell(&h).join(" | ")
        )
        .unwrap();
        let labels = points
            .iter()
            .map(|&n| Json::from(space.label(&space.points[n]).as_str()));
        global.push(Json::obj([
            ("points", Json::Arr(labels.collect())),
            ("train", tally_json(t)),
            ("held_out", tally_json(&h)),
        ]));
    }
    let mut order: Vec<&String> = known.programs.keys().collect();
    let ms = |k: &str| weights.get(k).copied().unwrap_or(0.0);
    order.sort_by(|a, b| ms(b).total_cmp(&ms(a)).then(a.cmp(b)));
    writeln!(
        md,
        "\n## Programs\n\nThe {} heaviest in the game, else the first by key, of {}. ISA: vector / scalar / VGPRs / \
         scratch bytes. Every program is in `tune.json`.\n",
        args.top.min(order.len()),
        order.len()
    )
    .unwrap();
    let mut programs = BTreeMap::new();
    let mut infeasible: BTreeMap<String, usize> = BTreeMap::new();
    for (n, key) in order.iter().enumerate() {
        let tried = &known.programs[*key];
        let found = rank::candidates(space, tried, &known.isa, margin);
        for c in found.iter().filter(|c| !c.translation.feasible()) {
            *infeasible
                .entry(c.translation.reason.clone().unwrap_or_default())
                .or_default() += c.points.len();
        }
        let game = |c: &Candidate| {
            let label = |n: &usize| space.label(&space.points[*n]);
            c.points
                .iter()
                .find_map(|n| games.get(&(key.to_string(), label(n))))
        };
        if n < args.top {
            let timed = weights
                .get(*key)
                .map_or("untimed".to_owned(), |ms| format!("{ms} ms a frame"));
            let side = if split.held_out.contains(*key) {
                ", held out"
            } else {
                ""
            };
            writeln!(
                md,
                "### {key} ({timed}{side})\n\n| state | point | points alike | ISA | game | reasons |\n|---|---|---:|---|---|---|"
            )
            .unwrap();
            for c in &found {
                writeln!(
                    md,
                    "| {} | {} | {} | {} | {} | {} |",
                    c.state.name(),
                    space.label(&space.points[c.points[0]]),
                    c.points.len(),
                    isa_cell(c.isa.as_ref()),
                    game_cell(game(c)),
                    c.reasons.join("; ")
                )
                .unwrap();
            }
            md.push('\n');
        }
        let candidates = found.iter().map(|c| candidate_json(space, c, game(c)));
        programs.insert(
            key.to_string(),
            Json::obj([
                ("ms", Json::from(weights.get(*key).copied())),
                ("held_out", Json::Bool(split.held_out.contains(*key))),
                ("candidates", Json::Arr(candidates.collect())),
            ]),
        );
    }
    writeln!(
        md,
        "## Infeasible\n\n| reason | points × programs |\n|---|---:|"
    )
    .unwrap();
    for (reason, n) in &infeasible {
        writeln!(md, "| {reason} | {n} |").unwrap();
    }
    let doc = Json::obj([
        ("kind", Json::from("tune")),
        ("translator", Json::from(larp_shader::SOURCES)),
        ("fidelity", Json::from(reached)),
        ("margin_pct", Json::from(args.margin_pct)),
        ("points", Json::from(space.points.len() as u64)),
        (
            "held_out",
            Json::Arr(held.iter().map(|k| Json::from(k.as_str())).collect()),
        ),
        ("global", Json::Arr(global)),
        ("programs", Json::Obj(programs)),
    ]);
    std::fs::write(args.out.join("tune.md"), &md)?;
    std::fs::write(args.out.join("tune.json"), doc.write())?;
    println!("wrote {} and tune.json", args.out.join("tune.md").display());
    Ok(())
}
