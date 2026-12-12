//! What `autolab run` writes: `program-options.txt` (the winners, the file
//! `LARP_PROGRAM_OPTIONS` reads), `autolab.md` and `autolab.json` (every program's
//! replay, the A/A twin, each variant by process, the estimated gains, the cost of
//! exactness, the commands that verify the winners in the game).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Value, json};
use viper_record::ratio::Interval;

use super::is_program;
use super::run::{Done, RunArgs};
use super::select::{Judged, Program, Timed};

/// A program's line of `program-options.txt`.
#[derive(Debug, Clone, PartialEq)]
pub struct Chosen {
    pub program: String,
    pub settings: String,
    /// `Options::digest` of its options: what the game logs for the program.
    pub digest: Option<String>,
    /// The highest end of its intervals of B/A over the processes.
    pub worst_high: f64,
    pub gain_ms: Option<f64>,
    pub package: String,
}

/// The winner of each program, the best over its packages; winners of programs not
/// named by a hash cannot be written.
pub fn chosen(all: &[Done]) -> Vec<Chosen> {
    let mut chosen: Vec<Chosen> = Vec::new();
    for done in all {
        let Ok(program) = &done.outcome else { continue };
        let Some(best) = program.best() else { continue };
        let (Some(settings), Some(worst_high)) = (&best.settings, best.worst_high()) else {
            continue;
        };
        let candidate = Chosen {
            program: done.program.clone(),
            settings: settings.clone(),
            digest: best.settings_digest.clone(),
            worst_high,
            gain_ms: program.gain_ms(best),
            package: done.name.clone(),
        };
        match chosen.iter_mut().find(|c| c.program == candidate.program) {
            Some(c) if candidate.worst_high < c.worst_high => *c = candidate,
            Some(_) => {}
            None => chosen.push(candidate),
        }
    }
    chosen.retain(|c| is_program(&c.program));
    chosen
}

/// `program-options.txt`: where it came from, then a program a line.
pub fn options_file(args: &RunArgs, chosen: &[Chosen]) -> String {
    let seeds: Vec<String> = args.seeds().iter().map(u64::to_string).collect();
    let mut text = format!(
        "# LARP_PROGRAM_OPTIONS written by viper-lab autolab run from {captures}.\n\
         # A line: a program's hash and the viper-probe replay --translate changes whose timed\n\
         # replays beat the base in each of {n} processes (seeds {seeds}): every 95 % interval\n\
         # of B/A below 1 - {delta} %, the A/A twin equivalent within {delta} %. Measured by\n\
         # replay on {adapter}, not in the game: verify it there (autolab.md) before keeping it.\n\
         # The digest after a line is that of the program's options, which the game logs.\n",
        captures = args.captures.display(),
        n = args.processes,
        seeds = seeds.join(", "),
        delta = args.threshold_pct,
        adapter = args.adapter,
    );
    for c in chosen {
        let _ = write!(text, "{} {}", c.program, c.settings);
        match &c.digest {
            Some(digest) => _ = writeln!(text, "  # digest {digest}"),
            None => text.push('\n'),
        }
    }
    text
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// The label of the verification's series: named by the options it verifies.
pub fn label(options: &str) -> String {
    format!(
        "autolab-{}",
        &blake3::hash(options.as_bytes()).to_hex()[..8]
    )
}

/// The PowerShell lines, from the repository's root, that verify the winners in the game.
pub fn commands(args: &RunArgs, options: &str) -> String {
    let out = absolute(&args.out);
    let file = out.join("program-options.txt");
    let label = label(options);
    let verify = out.join("verify");
    let warmup = verify.join("warmup");
    let bench = verify.join("bench");
    let seed = args.seed % i32::MAX as u64;
    let b = "@{ LARP_CARD_TIMES = 1; LARP_PROGRAM_OPTIONS = $options }";
    format!(
        "$lab = \".\\target\\release\\viper-lab.exe\"\n\
         $options = \"{file}\"\n\
         # Side B once, discarded: the listed programs translate again under their options\n\
         # and build their pipelines.\n\
         .\\scripts\\bench\\Run-Bench.ps1 -Package \"{package}\" -EnvB {b} -Sides B -Runs 1 -Label {label}-warmup -OutDir \"{warmup}\"\n\
         # Eight rounds, A and B in an order drawn from the seed in each.\n\
         .\\scripts\\bench\\Run-Bench.ps1 -Package \"{package}\" -EnvA @{{ LARP_CARD_TIMES = 1 }} -EnvB {b} -Order random -Seed {seed} -Runs 8 -Label {label} -OutDir \"{bench}\"\n\
         & $lab autolab verify \"{series}\" --program-options $options --out \"{verify}\"\n",
        file = file.display(),
        package = args.package,
        warmup = warmup.display(),
        bench = bench.display(),
        series = bench.join(&label).display(),
        verify = verify.display(),
    )
}

fn ratio_json(r: &Interval) -> Value {
    json!({ "estimate": r.estimate, "low": r.low, "high": r.high, "method": r.method })
}

fn timed_json(t: &Timed, seed: u64) -> Value {
    json!({
        "seed": seed,
        "status": crate::tune::eval::status_name(t.status),
        "ns_per_dispatch": t.ns,
        "ratio": t.ratio.as_ref().map(ratio_json),
        "rounds_paired": t.pairs,
    })
}

fn judged_json(j: &Judged, p: &Program, seeds: &[u64]) -> Value {
    let processes: Vec<Value> = (j.processes.iter().zip(seeds))
        .map(|(t, &seed)| t.as_ref().map_or(Value::Null, |t| timed_json(t, seed)))
        .collect();
    json!({
        "name": j.name,
        "settings": j.settings,
        "settings_digest": j.settings_digest,
        "dxil": j.dxil,
        "verdict": j.verdict.to_string(),
        "differing_dwords": j.differing_dwords,
        "processes": processes,
        "winner": j.winner,
        "why": j.why,
        "estimated_gain_ms_per_frame": p.gain_ms(j),
    })
}

fn program_json(p: &Program, seeds: &[u64], delta: f64) -> Value {
    let aa: Vec<Value> = (p.aa.iter().zip(seeds))
        .map(|(t, &seed)| timed_json(t, seed))
        .collect();
    let calibration: serde_json::Map<String, Value> = (p.calibration.iter())
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    json!({
        "base_ns_per_dispatch": p.base_ns,
        "aa": aa,
        "aa_equivalent": p.aa_equivalent,
        "delta": delta,
        "calibration": calibration,
        "variants": p.variants.iter().map(|j| judged_json(j, p, seeds)).collect::<Vec<_>>(),
        "cost_of_exactness": p.costs.iter().map(|j| judged_json(j, p, seeds)).collect::<Vec<_>>(),
    })
}

pub fn summary(args: &RunArgs, all: &[Done], chosen: &[Chosen], options: &str) -> Value {
    let seeds = args.seeds();
    let packages: Vec<Value> = (all.iter())
        .map(|d| {
            let (status, judged) = match &d.outcome {
                Ok(p) => ("judged", program_json(p, &seeds, args.delta())),
                Err(why) => ("not judged", json!({ "reason": why })),
            };
            json!({
                "package": d.name,
                "program": d.program,
                "variants": d.variants,
                "status": status,
                "notes": d.notes,
                "replay": judged,
            })
        })
        .collect();
    let winners: Vec<Value> = (chosen.iter())
        .map(|c| {
            json!({
                "program": c.program,
                "settings": c.settings,
                "settings_digest": c.digest,
                "worst_high": c.worst_high,
                "estimated_gain_ms_per_frame": c.gain_ms,
                "package": c.package,
            })
        })
        .collect();
    json!({
        "kind": "autolab",
        "captures": args.captures.display().to_string(),
        "adapter": args.adapter,
        "mode": args.mode,
        "block_limit": args.block_limit,
        "timing_scope": timing_scope(args),
        "smoke": args.smoke,
        "processes": args.processes,
        "seeds": seeds,
        "threshold_pct": args.threshold_pct,
        "selected_variants": args.variants,
        "cost_of": args.cost_of,
        "rule": "verdict ok; the A/A twin equivalent within delta in every process; in every process the 95 % interval of B/A, blocks paired by round, below 1 - delta, the record never marked output=differs; a variant asked for with --cost-of never wins, its B/A is in cost_of_exactness",
        "estimates": if args.isolated() {
            "estimated_gain_ms_per_frame = the game's card ms a frame of the program x (1 - the highest B/A estimate of the processes): an estimate until autolab verify measures it"
        } else {
            "no in-game gain is estimated for grouped restored timings"
        },
        "packages": packages,
        "winners": winners,
        "verification": commands(args, options),
    })
}

fn timing_scope(args: &RunArgs) -> &'static str {
    if args.isolated() {
        "One timed dispatch per sample."
    } else {
        "Each sample averages individually timed dispatches. Mutable inputs are restored before each dispatch, outside its timed interval."
    }
}

fn interval(r: Option<&Interval>) -> String {
    r.map_or("-".to_owned(), |r| {
        format!("{:.4} [{:.4}, {:.4}]", r.estimate, r.low, r.high)
    })
}

fn number(n: Option<f64>, digits: usize) -> String {
    n.map_or("-".to_owned(), |n| format!("{n:.digits$}"))
}

/// The columns of a variant in each process, B/A and nanoseconds, and their rule.
fn process_heads(processes: usize) -> (String, String) {
    let heads: Vec<String> = (1..=processes)
        .map(|n| format!("p{n} B/A [95 %] | p{n} ns"))
        .collect();
    (heads.join(" | "), "---|---|".repeat(processes))
}

fn process_cells(j: &Judged) -> String {
    let cells: Vec<String> = (j.processes.iter())
        .map(|t| match t {
            Some(t) => format!("{} | {}", interval(t.ratio.as_ref()), number(t.ns, 1)),
            None => "- | -".to_owned(),
        })
        .collect();
    cells.join(" | ")
}

fn program_page(page: &mut String, p: &Program, seeds: &[u64]) {
    for (k, v) in &p.calibration {
        let _ = writeln!(page, "- {k}: {v:.4}");
    }
    let _ = writeln!(
        page,
        "\n| process | seed | base ns a dispatch | A/A B/A [95 %] | rounds |\n|---|---|---|---|---|"
    );
    for (n, (t, seed)) in p.aa.iter().zip(seeds).enumerate() {
        let _ = writeln!(
            page,
            "| {} | {seed} | {} | {} | {} |",
            n + 1,
            number(p.base_ns.get(n).copied().flatten(), 1),
            interval(t.ratio.as_ref()),
            t.pairs
        );
    }
    let aa = if p.aa_equivalent {
        "equivalent within δ in every process"
    } else {
        "NOT equivalent within δ: no variant of this program is judged"
    };
    let _ = writeln!(page, "\nA/A: {aa}.\n");
    if p.variants.is_empty() {
        page.push_str("No variant.\n\n");
        return;
    }
    let (heads, rule) = process_heads(seeds.len());
    let _ = writeln!(
        page,
        "| settings | verdict | {heads} | estimated gain ms a frame | winner | why |\n|---|---|{rule}---|---|---|"
    );
    for j in &p.variants {
        let _ = writeln!(
            page,
            "| `{}` | {} | {} | {} | {} | {} |",
            j.settings.as_deref().unwrap_or(&j.name),
            j.verdict,
            process_cells(j),
            number(p.gain_ms(j), 3),
            if j.winner { "yes" } else { "no" },
            j.why
        );
    }
    page.push('\n');
}

/// What the changes asked for with `--cost-of` cost against the base, package by package.
fn costs_page(page: &mut String, all: &[Done], seeds: &[u64]) {
    page.push_str(
        "## The cost of exactness\n\n\
         The changes asked for with `--cost-of`, such as an exactness fix whose output differs \
         from the capture's by design. Each is timed in the same rounds as the base and set \
         against it as a candidate is: B/A over the base with its 95 % interval, measured on \
         the card, is what it costs. None is ever a winner; the record of one whose output \
         differs is marked `output=differs`.\n\n",
    );
    let (heads, rule) = process_heads(seeds.len());
    let mut rows = String::new();
    for d in all {
        let Ok(p) = &d.outcome else { continue };
        let aa = if p.aa_equivalent {
            "equivalent"
        } else {
            "NOT equivalent"
        };
        for j in &p.costs {
            let dwords = j.differing_dwords.map_or("-".to_owned(), |n| n.to_string());
            let _ = writeln!(
                rows,
                "| {} | `{}` | {} | {dwords} | {} | {aa} | {} |",
                d.name,
                j.settings.as_deref().unwrap_or(&j.name),
                j.verdict,
                process_cells(j),
                j.why
            );
        }
    }
    if rows.is_empty() {
        page.push_str("Nothing asked for was replayed.\n\n");
        return;
    }
    let _ = writeln!(
        page,
        "| package | settings | verdict | differing dwords | {heads} | A/A | why |\n|---|---|---|---|{rule}---|---|"
    );
    page.push_str(&rows);
    page.push('\n');
}

pub fn markdown(args: &RunArgs, all: &[Done], chosen: &[Chosen], options: &str) -> String {
    let seeds = args.seeds();
    let mut page = format!(
        "# autolab\n\n\
         Replays of {captures} on {adapter}{smoke}, {n} timed processes (seeds {seeds:?}), δ = {delta} %.\n\n\
         Timing mode `{mode}`. {scope} {estimates}\n\n\
         {block_limit}\
         A winner: its verdict is ok, the A/A twin (a second copy of the base timed in the same rounds) \
         is equivalent within δ in every process, and in every process the 95 % interval of B/A \
         (the variant's block over the base's in each round, exp of the mean log-ratio) lies below 1 - δ.\n\n",
        captures = args.captures.display(),
        adapter = args.adapter,
        smoke = if args.smoke {
            " in smoke mode (no time means anything)"
        } else {
            ""
        },
        n = args.processes,
        delta = args.threshold_pct,
        mode = args.mode,
        block_limit = args.block_limit.map_or_else(String::new, |limit| format!(
            "Limit of {limit} timed samples per variant list.\n\n"
        )),
        scope = timing_scope(args),
        estimates = if args.isolated() {
            "B/A and nanoseconds per dispatch measure isolated dispatches. **Estimated** in-game gain uses the program's card milliseconds per frame (`LARP_CARD_TIMES`) times 1 - B/A, until `autolab verify` measures it."
        } else {
            "In-game gain is left unestimated."
        },
    );
    for d in all {
        let _ = writeln!(page, "## {} (program {})\n", d.name, d.program);
        let _ = writeln!(page, "Variants: {}.", d.variants);
        for note in &d.notes {
            let _ = writeln!(page, "Note: {note}.");
        }
        page.push('\n');
        match &d.outcome {
            Ok(p) => program_page(&mut page, p, &seeds),
            Err(why) => {
                let _ = writeln!(page, "Not judged: {why}\n");
            }
        }
    }
    if !args.cost_of.is_empty() {
        costs_page(&mut page, all, &seeds);
    }
    page.push_str("## Program options\n\n");
    if chosen.is_empty() {
        page.push_str(
            "No winner: `program-options.txt` lists no program, nothing to verify in the game.\n",
        );
        return page;
    }
    for c in chosen {
        let estimate = c
            .gain_ms
            .map(|ms| format!(", estimated gain {ms:.3} ms a frame"))
            .unwrap_or_default();
        let _ = writeln!(
            page,
            "- `{} {}`: B/A at most {:.4} in every process{estimate} ({})",
            c.program, c.settings, c.worst_high, c.package
        );
    }
    let _ = write!(
        page,
        "\n## Verification in the game\n\nFrom the repository's root, with the release package of this commit:\n\n```powershell\n{}```\n",
        commands(args, options)
    );
    page
}

/// One line of what became of a package, for the terminal.
pub fn line(d: &Done) -> String {
    match &d.outcome {
        Ok(p) => {
            let winners = p.variants.iter().filter(|j| j.winner).count();
            let aa = if p.aa_equivalent {
                "A/A equivalent"
            } else {
                "A/A NOT equivalent"
            };
            format!(
                "{}: {} variants, {aa}, {winners} winners",
                d.program, d.variants
            )
        }
        Err(why) => format!("{}: not judged: {why}", d.program),
    }
}

/// `program-options.txt`, `autolab.json` and `autolab.md` in `args.out`.
pub fn write(args: &RunArgs, all: &[Done]) -> Result<()> {
    let chosen = chosen(all);
    let options = options_file(args, &chosen);
    std::fs::write(args.out.join("program-options.txt"), &options)?;
    let doc = serde_json::to_string_pretty(&summary(args, all, &chosen, &options))? + "\n";
    std::fs::write(args.out.join("autolab.json"), doc)?;
    std::fs::write(
        args.out.join("autolab.md"),
        markdown(args, all, &chosen, &options),
    )?;
    println!(
        "{} programs in {}",
        chosen.len(),
        args.out.join("program-options.txt").display()
    );
    Ok(())
}
