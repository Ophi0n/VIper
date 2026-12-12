//! L3, the card's time in the game: a measurement request and the import of its
//! results. The scarce unit is the game pass, which times every program of the scene
//! at once: a comparison is two sides (environments) run in alternation, each side a
//! point of the space for the whole game, or for one list of programs where the switch
//! takes one (`LARP_AMD_WIDEN`, crossed: each half of the programs the other's
//! control). Each side is worth the sum over the programs it changes of their time ×
//! predicted gain × chance of detection; programs too light to show alone count as
//! groups (stage and candidate) on the sum of their times, and only where the
//! candidate is no worse than base in any ISA count. The comparisons go out as
//! `viper.plan/1` files with the commands for `Run-Bench.ps1`; their runs come back by
//! `results import bench` and become `viper.comparison/1` here.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;
use clap::Args;
use serde_json::Value;
use viper_record::compare::{Settings, compare};
use viper_record::plan::{GAME_ROUNDS, Spec};
use viper_record::ratio::{Better, RESAMPLES, Verdict};
use viper_record::rng::SplitMix64;
use viper_record::stats::{mean, std_dev};
use viper_record::{BenchRef, Comparison, Kind, Plan, Record, Run, Status, TaskDone, Variant};

use super::budget::{detectability, priority};
use super::eval::Outcome;
use super::journal::Journal;
use super::rank::{self, Candidate, State};
use super::record::{COMPARISONS, GAME, comparisons, read_plan, read_runs, write_plan};
use super::space::Space;
use super::{SpaceArgs, holdout, space_of, weights};

pub const PROGRAM: &str = "game.card.program";
const PLANS: &str = "plans";

#[derive(Args)]
pub struct PlanArgs {
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    space: SpaceArgs,
    /// `play.log` files of runs with `LARP_CARD_TIMES=1`: the programs' time.
    #[arg(long = "card-times", value_name = "LOG", required = true)]
    card_times: Vec<PathBuf>,
    /// Comparisons (runs of `Run-Bench.ps1`) at most.
    #[arg(long, default_value_t = 4)]
    comparisons: usize,
    /// Paired rounds of each comparison.
    #[arg(long, default_value_t = GAME_ROUNDS)]
    rounds: usize,
    /// Seconds of the world each pass.
    #[arg(long, default_value_t = 180)]
    seconds: u32,
    /// At most one candidate in this many of a program's goes to the game.
    #[arg(long, default_value_t = 3)]
    eta: usize,
    #[arg(long, default_value_t = 2.0)]
    margin_pct: f64,
    /// The share of comparisons drawn at random among the sides worth something.
    #[arg(long, default_value_t = 0.1)]
    explore: f64,
    /// A program's spread from pass to pass when no run of it says.
    #[arg(long, default_value_t = 0.05)]
    cv: f64,
    #[arg(long, default_value_t = 0.005)]
    floor_ms: f64,
    /// The gain assumed of a candidate without an ISA.
    #[arg(long, default_value_t = 0.02)]
    prior_gain: f64,
    /// A program's candidate measured this many times without an effect is left.
    #[arg(long, default_value_t = 2)]
    dead_after: usize,
    #[arg(long, default_value_t = 5)]
    hold_out: u64,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// The release package `Run-Bench.ps1` starts, for the commands.
    #[arg(long, default_value = "C:\\larp-dev")]
    package: String,
}

#[derive(Args)]
pub struct ImportArgs {
    #[arg(long)]
    out: PathBuf,
    /// Stores of `results import bench` holding the plans' runs.
    #[arg(required = true)]
    stores: Vec<PathBuf>,
    /// δ of the verdicts, in percent.
    #[arg(long, default_value_t = 3.0)]
    threshold_pct: f64,
    #[arg(long, default_value_t = 1)]
    seed: u64,
}

/// A program a side is for.
#[derive(Debug, Clone)]
struct Target {
    program: String,
    ms: f64,
    gain: f64,
    detect: f64,
    held_out: bool,
    /// The side its candidate is on: `B`, or `A` in a crossed comparison.
    side: &'static str,
    label: String,
    reasons: Vec<String>,
    /// Its ISA is no worse than base's in any count: it may join a group.
    no_worse: bool,
}

impl Target {
    fn priority(&self) -> f64 {
        priority(self.ms, self.gain, self.detect)
    }
}

#[derive(Debug, Clone)]
struct Side {
    label: String,
    env: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
struct Proposal {
    a: Side,
    b: Side,
    targets: Vec<Target>,
    /// Groups of light programs, by stage and candidate: programs, ms, gain, detect.
    groups: Vec<(String, usize, f64, f64, f64)>,
    why: &'static str,
}

impl Proposal {
    /// Its worth, by the programs not held out: those of a group by the group's sum.
    fn value(&self) -> f64 {
        let grouped = |t: &Target| t.detect < 0.5 && t.no_worse;
        let alone: f64 = self
            .targets
            .iter()
            .filter(|t| !t.held_out && !grouped(t))
            .map(Target::priority)
            .sum();
        let grouped: f64 = self
            .groups
            .iter()
            .map(|(_, _, ms, g, d)| priority(*ms, *g, *d))
            .sum();
        alone + grouped
    }

    fn id(&self) -> String {
        let text = format!(
            "{}|{:?}|{:?}|{}",
            viper_capture::shader::sources(),
            self.a.env,
            self.b.env,
            self.why
        );
        format!("tune-{}", &blake3::hash(text.as_bytes()).to_hex()[..12])
    }
}

/// The gain predicted of `candidate` over `base` from their ISAs: the vector
/// instructions saved, a quarter of the scalar ones, half of the waves added. A prior,
/// to be set again from the game's pairs.
fn gain(base: &Outcome, candidate: &Outcome) -> f64 {
    let n = |o: &Outcome, name: &str| o.counter(name).unwrap_or(0.0);
    let saved = |name: &str| (1.0 - n(candidate, name) / n(base, name).max(1.0)).max(0.0);
    let waves = n(candidate, "waves_per_simd").max(1.0);
    let more_waves = (0.5 * (1.0 - n(base, "waves_per_simd") / waves)).max(0.0);
    saved("vector").max(0.25 * saved("scalar")).max(more_waves)
}

/// Each program's spread from pass to pass, from the runs of its reference sides.
fn spreads(runs: &[Run]) -> BTreeMap<String, f64> {
    let mut medians: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for run in runs
        .iter()
        .filter(|r| r.bench.id == PROGRAM && r.variant.name == "A")
    {
        let program = run.bench.params.get("program").and_then(Value::as_str);
        if let (Some(program), Some(at)) = (program, run.location()) {
            medians.entry(program.to_owned()).or_default().push(at);
        }
    }
    medians
        .into_iter()
        .filter(|(_, m)| m.len() >= 2)
        .map(|(k, m)| (k, std_dev(&m) / mean(&m)))
        .collect()
}

/// The candidates of a program that go to the game, the last rung of the halving:
/// promoted at L2 (else, with no ISA at all, the distinct DXILs on a prior gain), one
/// per ISA, the first one in `eta` of them.
pub(super) fn promoted(found: &[Candidate], eta: usize) -> Vec<&Candidate> {
    let compiled = found
        .iter()
        .any(|c| c.state.promoted() || c.state == State::Dominated);
    let wanted = |c: &&Candidate| c.state.promoted() || (!compiled && c.state == State::Awaiting);
    let mut isas = BTreeSet::new();
    let mut kept: Vec<&Candidate> = found
        .iter()
        .filter(wanted)
        .filter(|c| c.isa.as_ref().is_none_or(|i| isas.insert(i.isa.clone())))
        .collect();
    kept.truncate(kept.len().div_ceil(eta.max(1)));
    kept
}

fn env_text(env: &[(String, String)]) -> String {
    let set: Vec<String> = env.iter().map(|(k, v)| format!("{k} = '{v}'")).collect();
    set.join("; ")
}

fn with_card_times(env: &[(String, String)]) -> Vec<(String, String)> {
    let mut all = vec![("LARP_CARD_TIMES".to_owned(), "1".to_owned())];
    all.extend(env.iter().cloned());
    all
}

/// The hashes of `LARP_AMD_WIDEN`'s default list.
fn default_widen(variants: &[crate::translate::Variant]) -> BTreeSet<String> {
    variants[0]
        .options
        .settings()
        .into_iter()
        .find(|(k, _)| *k == "LARP_AMD_WIDEN")
        .map(|(_, v)| {
            v.split(',')
                .filter(|h| *h != "none")
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn plan(args: &PlanArgs) -> Result<()> {
    let (space, variants, digests) = space_of(&args.space);
    let journal = Journal::open(&args.out)?;
    let known = rank::known(&journal.entries(), &digests);
    let weights = weights(&args.card_times)?;
    let split = holdout::split(&holdout::read(&args.out)?, &weights, args.hold_out);
    let games = comparisons(&args.out)?;
    let game_runs = read_runs(&args.out.join(GAME))?;
    let spread = spreads(&game_runs);
    let label = |n: usize| space.label(&space.points[n]);
    let mut by_point: BTreeMap<usize, Vec<Target>> = BTreeMap::new();
    let mut skipped: Vec<(String, String)> = Vec::new();
    let untimed = known
        .programs
        .keys()
        .filter(|k| !weights.contains_key(*k))
        .count();
    if untimed > 0 {
        let why = "no time in the logs: they take what a global side decides";
        skipped.push((format!("{untimed} programs"), why.to_owned()));
    }
    for (key, tried) in &known.programs {
        let Some(&ms) = weights.get(key) else {
            continue;
        };
        let found = rank::candidates(&space, tried, &known.isa, args.margin_pct / 100.0);
        let base_isa = tried
            .get(&0)
            .and_then(|o| known.isa.get(o.dxil.as_deref()?));
        for c in promoted(&found, args.eta) {
            let labels: Vec<String> = c.points.iter().map(|&n| label(n)).collect();
            let measured: Vec<&Comparison> = labels
                .iter()
                .filter_map(|l| games.get(&(key.clone(), l.clone())))
                .collect();
            let effects = measured
                .iter()
                .filter(|g| matches!(g.verdict, Verdict::Improved | Verdict::Regressed))
                .count();
            if measured.len() >= args.dead_after && effects == 0 {
                skipped.push((
                    key.clone(),
                    format!(
                        "{}: measured {} times without an effect",
                        labels[0],
                        measured.len()
                    ),
                ));
                continue;
            }
            let (g, reason, no_worse) = match (base_isa, c.isa.as_ref()) {
                (Some(b), Some(i)) => (
                    gain(b, i),
                    "gain predicted from the ISA (a prior)",
                    rank::no_worse(i, b),
                ),
                _ => (
                    args.prior_gain,
                    "no ISA: exploratory, on the prior gain",
                    false,
                ),
            };
            let cv = spread.get(key).copied().unwrap_or(args.cv);
            let target = Target {
                program: key.clone(),
                ms,
                gain: g,
                detect: detectability(ms, g, cv, args.floor_ms, args.rounds),
                held_out: split.held_out.contains(key),
                side: "B",
                label: labels[0].clone(),
                reasons: [vec![reason.to_owned()], c.reasons.clone()].concat(),
                no_worse,
            };
            for &n in &c.points {
                by_point.entry(n).or_default().push(target.clone());
            }
        }
    }
    let mut proposals: Vec<Proposal> = by_point
        .iter()
        .map(|(&n, targets)| Proposal {
            a: Side {
                label: "base".to_owned(),
                env: Vec::new(),
            },
            b: Side {
                label: label(n),
                env: space.env(&space.points[n]),
            },
            groups: groups(targets, args),
            targets: targets.clone(),
            why: "the most worth",
        })
        .collect();
    proposals.extend(crossed(&space, &variants, &by_point));
    proposals.retain(|p| !p.targets.is_empty());
    proposals.sort_by(|a, b| {
        b.value()
            .total_cmp(&a.value())
            .then(a.b.label.cmp(&b.b.label))
    });
    let chosen = choose(proposals, args);
    write(args, &chosen, &skipped)
}

/// The light programs of a side (unlikely to show alone), by stage, each candidate no
/// worse than base in any ISA count: what measuring each group's sum is worth.
fn groups(targets: &[Target], args: &PlanArgs) -> Vec<(String, usize, f64, f64, f64)> {
    let mut found: BTreeMap<String, (usize, f64, f64, f64)> = BTreeMap::new();
    for t in targets
        .iter()
        .filter(|t| t.detect < 0.5 && !t.held_out && t.no_worse)
    {
        let stage = t.program.rsplit('.').next().unwrap_or_default();
        let row = found.entry(stage.to_owned()).or_default();
        let sd = args.cv.max(args.floor_ms / t.ms) * t.ms;
        *row = (
            row.0 + 1,
            row.1 + t.ms,
            row.2 + t.ms * t.gain,
            row.3 + sd * sd,
        );
    }
    found
        .into_iter()
        .filter(|(_, (n, ..))| *n >= 2)
        .map(|(stage, (n, ms, saved, var))| {
            let g = saved / ms;
            let cv = var.sqrt() / ms;
            (
                stage,
                n,
                ms,
                g,
                detectability(ms, g, cv, args.floor_ms, args.rounds),
            )
        })
        .collect()
}

/// The per-program candidates the game takes by list (every switch they move takes
/// one), crossed: the programs in priority order dealt to A and B in turn, each side
/// the default list with its programs' own choice.
fn crossed(
    space: &Space,
    variants: &[crate::translate::Variant],
    by_point: &BTreeMap<usize, Vec<Target>>,
) -> Option<Proposal> {
    let mut targets: Vec<(Target, String)> = by_point
        .iter()
        .filter(|(n, _)| **n != 0 && space.per_program(&space.points[**n]))
        .flat_map(|(n, ts)| {
            ts.iter().map(|t| {
                (
                    t.clone(),
                    space.value(&space.points[*n], "LARP_AMD_WIDEN").to_owned(),
                )
            })
        })
        .collect();
    targets.sort_by(|a, b| {
        b.0.priority()
            .total_cmp(&a.0.priority())
            .then(a.0.program.cmp(&b.0.program))
    });
    let mut seen = BTreeSet::new();
    targets.retain(|(t, _)| seen.insert(t.program.clone()));
    if targets.len() < 2 {
        return None;
    }
    let default = default_widen(variants);
    let mut lists = [default.clone(), default];
    for (n, (t, value)) in targets.iter_mut().enumerate() {
        let hash = t.program.split('.').next().unwrap_or_default().to_owned();
        match value.as_str() {
            "off" => lists[n % 2].remove(&hash),
            _ => lists[n % 2].insert(hash),
        };
        t.side = if n % 2 == 0 { "A" } else { "B" };
    }
    let side = |name: &str, list: &BTreeSet<String>| Side {
        label: format!("{name}: LARP_AMD_WIDEN by program"),
        env: vec![(
            "LARP_AMD_WIDEN".to_owned(),
            if list.is_empty() {
                "off".to_owned()
            } else {
                list.iter().cloned().collect::<Vec<_>>().join(",")
            },
        )],
    };
    Some(Proposal {
        a: side("A", &lists[0]),
        b: side("B", &lists[1]),
        targets: targets.into_iter().map(|(t, _)| t).collect(),
        groups: Vec::new(),
        why: "per program, crossed",
    })
}

/// The comparisons to run: the most worth first, a share drawn at random among the
/// others worth something.
fn choose(mut proposals: Vec<Proposal>, args: &PlanArgs) -> Vec<Proposal> {
    let explore = ((args.comparisons as f64) * args.explore).round() as usize;
    let exploit = args.comparisons.saturating_sub(explore);
    let rest = proposals.split_off(exploit.min(proposals.len()));
    let mut open: Vec<Proposal> = rest.into_iter().filter(|p| p.value() > 0.0).collect();
    let mut rng = SplitMix64::new(args.seed);
    for _ in 0..explore.min(open.len()) {
        let mut drawn = open.swap_remove(rng.below(open.len()));
        drawn.why = "drawn to explore";
        proposals.push(drawn);
    }
    proposals
}

/// The plans, `plan.json` and `plan.md`.
fn write(args: &PlanArgs, chosen: &[Proposal], skipped: &[(String, String)]) -> Result<()> {
    let dir = args.out.join(PLANS);
    std::fs::create_dir_all(&dir)?;
    let mut md = format!(
        "# Measurement plan\n\n{} comparisons of {} paired rounds, {} s of the world a pass. Each side's \
         variables are set for the whole game; `LARP_CARD_TIMES=1` on both. Priority = ms × predicted gain × \
         detectability; the gains are priors from static counts, not results.\n\n\
         On the owner's PC, from the repository (PowerShell):\n\n```powershell\n\
         $lab = \".\\target\\release\\viper-lab.exe\"\n$tune = \"{}\"\n$pkg = \"{}\"\n",
        chosen.len(),
        args.rounds,
        args.seconds,
        args.out.display(),
        args.package
    );
    let mut doc = Vec::new();
    for p in chosen {
        let id = p.id();
        let side = |s: &Side| Variant {
            name: String::new(),
            settings: BTreeMap::from([
                ("point".to_owned(), Value::from(s.label.as_str())),
                ("package".to_owned(), Value::from(args.package.as_str())),
                (
                    "env".to_owned(),
                    Value::Object(
                        with_card_times(&s.env)
                            .into_iter()
                            .map(|(k, v)| (k, Value::from(v)))
                            .collect(),
                    ),
                ),
            ]),
        };
        let spec = Spec {
            id: id.clone(),
            seed: Some(args.seed),
            kind: Kind::Game,
            rounds: args.rounds,
            instances: vec![BenchRef {
                id: PROGRAM.to_owned(),
                version: 1,
                params: BTreeMap::new(),
            }],
            variants: vec![
                Variant {
                    name: "A".to_owned(),
                    ..side(&p.a)
                },
                Variant {
                    name: "B".to_owned(),
                    ..side(&p.b)
                },
            ],
        };
        let path = dir.join(format!("{id}.json"));
        if !path.exists() {
            write_plan(&path, &spec.plan(args.seed)?)?;
        }
        writeln!(
            md,
            "# {id}: {} against {} ({}, worth {:.4})\n.\\scripts\\bench\\Run-Bench.ps1 -Package $pkg -EnvA @{{ {} }} \
             -EnvB @{{ {} }} -Runs {} -Seconds {} -Label {id} -OutDir $tune\\bench",
            p.b.label,
            p.a.label,
            p.why,
            p.value(),
            env_text(&with_card_times(&p.a.env)),
            env_text(&with_card_times(&p.b.env)),
            args.rounds,
            args.seconds
        )
        .unwrap();
        doc.push(proposal_json(&id, p));
    }
    md.push_str(
        "& $lab results import bench $tune\\bench --out $tune\\game.jsonl --condition cache=warm\n\
         & $lab tune import --out $tune $tune\\game.jsonl\n```\n\n## Targets\n\n\
         | comparison | program | side | candidate | ms | gain | detect | priority | held out |\n|---|---|---|---|---:|---:|---:|---:|---|\n",
    );
    for p in chosen {
        for t in &p.targets {
            writeln!(
                md,
                "| {} | {} | {} | {} | {} | {:.3} | {:.2} | {:.5} | {} |",
                p.id(),
                t.program,
                t.side,
                t.label,
                t.ms,
                t.gain,
                t.detect,
                t.priority(),
                if t.held_out { "yes" } else { "" }
            )
            .unwrap();
        }
        for (key, n, ms, g, d) in &p.groups {
            writeln!(
                md,
                "| {} | group {key} ({n} programs) | B | | {ms:.3} | {g:.3} | {d:.2} | {:.5} | |",
                p.id(),
                priority(*ms, *g, *d)
            )
            .unwrap();
        }
    }
    md.push_str("\n## Left out\n\n");
    for (program, why) in skipped {
        writeln!(md, "- {program}: {why}").unwrap();
    }
    let skipped_json = skipped
        .iter()
        .map(|(k, w)| serde_json::json!({"program": k, "why": w}));
    let doc = serde_json::json!({
        "kind": "tune-plan",
        "rounds": args.rounds,
        "seconds": args.seconds,
        "comparisons": doc,
        "left_out": skipped_json.collect::<Vec<_>>(),
    });
    std::fs::write(
        args.out.join("plan.json"),
        serde_json::to_string_pretty(&doc)? + "\n",
    )?;
    std::fs::write(args.out.join("plan.md"), &md)?;
    println!(
        "wrote {} comparisons: {} and plan.json, plans in {}",
        chosen.len(),
        args.out.join("plan.md").display(),
        dir.display()
    );
    Ok(())
}

fn proposal_json(id: &str, p: &Proposal) -> Value {
    let targets: Vec<Value> = p
        .targets
        .iter()
        .map(|t| {
            serde_json::json!({
                "program": t.program, "side": t.side, "candidate": t.label, "ms": t.ms, "gain": t.gain,
                "detect": t.detect, "priority": t.priority(), "held_out": t.held_out, "reasons": t.reasons,
            })
        })
        .collect();
    let groups: Vec<Value> = p
        .groups
        .iter()
        .map(|(k, n, ms, g, d)| serde_json::json!({"group": k, "programs": n, "ms": ms, "gain": g, "detect": d}))
        .collect();
    serde_json::json!({
        "id": id, "why": p.why, "value": p.value(),
        "a": {"point": p.a.label, "env": with_card_times(&p.a.env)},
        "b": {"point": p.b.label, "env": with_card_times(&p.b.env)},
        "targets": targets, "groups": groups,
    })
}

fn plans(dir: &Path) -> Result<Vec<(PathBuf, Plan)>> {
    let dir = dir.join(PLANS);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|f| Ok((f.clone(), read_plan(&f)?)))
        .collect()
}

fn point_of(plan: &Plan, side: &str) -> String {
    let variant = plan.variants.iter().find(|v| v.name == side);
    variant
        .and_then(|v| v.settings.get("point")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| side.to_owned())
}

/// The runs of the plans in `stores` into `game.jsonl`, their comparisons into
/// `comparisons.jsonl`, and the tasks they did into each plan's journal.
pub fn import(args: &ImportArgs) -> Result<()> {
    let plans = plans(&args.out)?;
    anyhow::ensure!(
        !plans.is_empty(),
        "no plan in {}: run tune plan first",
        args.out.join(PLANS).display()
    );
    let loaded = viper_record::store::read(&args.stores)?;
    for problem in &loaded.problems {
        eprintln!("not read: {problem}");
    }
    let ids: BTreeSet<&str> = plans.iter().map(|(_, p)| p.id.as_str()).collect();
    let mine: Vec<Run> = loaded
        .runs
        .into_iter()
        .filter(|r| {
            r.bench.id == PROGRAM && r.plan.as_ref().is_some_and(|p| ids.contains(p.id.as_str()))
        })
        .collect();
    let new_runs = viper_record::store::append_new(
        &args.out.join(GAME),
        &mine
            .iter()
            .cloned()
            .map(|r| Record::Run(Box::new(r)))
            .collect::<Vec<_>>(),
    )?;
    let settings = Settings {
        by: "variant".to_owned(),
        threshold_pct: args.threshold_pct,
        better: Better::Lower,
        seed: args.seed,
        resamples: RESAMPLES,
        level: 0.95,
    };
    let mut made = Vec::new();
    for (path, plan) in &plans {
        let ofplan: Vec<&Run> = mine
            .iter()
            .filter(|r| r.plan.as_ref().is_some_and(|p| p.id == plan.id))
            .collect();
        let targets = targets_of(&args.out, &plan.id)?;
        let mut cells: BTreeMap<(String, String), [Vec<&Run>; 2]> = BTreeMap::new();
        for run in ofplan.iter().filter(|r| r.status == Status::Ok) {
            let Some(program) = run.bench.params.get("program").and_then(Value::as_str) else {
                continue;
            };
            let side = usize::from(run.variant.name == "B");
            cells
                .entry((program.to_owned(), run.fingerprint()))
                .or_default()[side]
                .push(run);
        }
        for ((program, _), [a, b]) in &cells {
            let on_a = targets.get(program).is_some_and(|s| s == "A");
            let (reference, candidate) = if on_a {
                (("B", b), ("A", a))
            } else {
                (("A", a), ("B", b))
            };
            if reference.1.is_empty() || candidate.1.is_empty() {
                continue;
            }
            let label = |side: &str| match (side, targets.get(program)) {
                (s, Some(on)) if s == on => {
                    target_label(&args.out, &plan.id, program).unwrap_or_else(|| point_of(plan, s))
                }
                (s, Some(_)) => format!("{}: base for this program", point_of(plan, s)),
                (s, None) => point_of(plan, s),
            };
            let found = compare(
                (&label(reference.0), reference.1),
                (&label(candidate.0), candidate.1),
                &settings,
            );
            if let Ok(c) = found {
                made.push(Record::Comparison(Box::new(c.sealed())));
            }
        }
        mark(path, plan, &ofplan)?;
    }
    let new = viper_record::store::append_new(&args.out.join(COMPARISONS), &made)?;
    println!(
        "{} runs of {} plans ({new_runs} new in {GAME}), {} comparisons ({new} new in {COMPARISONS})",
        mine.len(),
        plans.len(),
        made.len()
    );
    Ok(())
}

/// The side each target program's candidate is on in plan `id`, from `plan.json`.
fn targets_of(dir: &Path, id: &str) -> Result<BTreeMap<String, String>> {
    let comparison = plan_entry(dir, id)?;
    let targets = comparison
        .as_ref()
        .and_then(|c| c["targets"].as_array().cloned())
        .unwrap_or_default();
    Ok(targets
        .iter()
        .filter_map(|t| {
            Some((
                t["program"].as_str()?.to_owned(),
                t["side"].as_str()?.to_owned(),
            ))
        })
        .collect())
}

fn target_label(dir: &Path, id: &str, program: &str) -> Option<String> {
    let comparison = plan_entry(dir, id).ok()??;
    let targets = comparison["targets"].as_array()?;
    let target = targets
        .iter()
        .find(|t| t["program"].as_str() == Some(program))?;
    target["candidate"].as_str().map(str::to_owned)
}

fn plan_entry(dir: &Path, id: &str) -> Result<Option<Value>> {
    let path = dir.join("plan.json");
    if !path.exists() {
        return Ok(None);
    }
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&path)?)?;
    let found = doc["comparisons"]
        .as_array()
        .and_then(|all| all.iter().find(|c| c["id"].as_str() == Some(id)).cloned());
    Ok(found)
}

/// A `viper.task/1` line in the plan's journal for each task a run did, once.
fn mark(path: &Path, plan: &Plan, runs: &[&Run]) -> Result<()> {
    let journal = path.with_extension("journal.jsonl");
    let done: BTreeSet<usize> = if journal.exists() {
        viper_record::store::read(std::slice::from_ref(&journal))?
            .journal
            .iter()
            .map(|t| t.position)
            .collect()
    } else {
        BTreeSet::new()
    };
    let lines: Vec<Record> = plan
        .tasks
        .iter()
        .filter(|t| !done.contains(&t.position))
        .filter_map(|task| {
            let run = runs.iter().find(|r| {
                r.variant.name == task.variant
                    && r.plan.as_ref().and_then(|p| p.round) == Some(task.round)
            })?;
            Some(Record::Task(TaskDone {
                plan: plan.id.clone(),
                position: task.position,
                status: run.status,
                run_id: None,
                at: run.provenance.started.clone(),
                reason: run.reason.clone(),
            }))
        })
        .collect();
    viper_record::store::append(&journal, &lines)
}
