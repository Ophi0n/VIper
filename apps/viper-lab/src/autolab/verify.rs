//! `viper-lab autolab verify`: a `Run-Bench.ps1` A/B series of the winners (both sides
//! with `LARP_CARD_TIMES=1`, side B with `LARP_PROGRAM_OPTIONS`), each run read as
//! `results import bench` reads it, paired by round, and compared for each listed
//! program (its card milliseconds a frame) and for the frame time: improved, regressed,
//! equivalent or inconclusive against the game's δ.
//!
//! A run is refused when pipelines were being made during it, when a B run's log does
//! not show, for every listed program, the line the layer logs when it translates the
//! program under its own options (with the options digest the file's comment gives), or
//! when an A run's log shows such a line at all.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use viper_record::compare::{Settings, compare};
use viper_record::ratio::RESAMPLES;
use viper_record::{Better, Comparison, Run, Status};

use super::{Listed, read_options};
use crate::results::import::{PROGRAM, bench_runs, run_folders};

#[derive(Args)]
pub struct VerifyArgs {
    /// The series: `Run-Bench.ps1`'s `<OutDir>\<Label>`, its `A-<n>` and `B-<n>` runs.
    pub bench: PathBuf,
    /// The `program-options.txt` side B ran with.
    #[arg(long)]
    pub program_options: PathBuf,
    #[arg(long)]
    pub out: PathBuf,
    /// The game's threshold δ in percent.
    #[arg(long, default_value_t = 3.0)]
    pub threshold_pct: f64,
    /// Draws a frame from which a report counts (menus have fewer).
    #[arg(long, default_value_t = 2000)]
    pub min_draws: u32,
    /// Seed of the bootstrap.
    #[arg(long, default_value_t = 1)]
    pub seed: u64,
}

const FRAME: &str = "game.frame_ms";

/// One run of the series and whether it counts.
pub struct Launch {
    pub folder: PathBuf,
    pub side: String,
    pub round: Option<usize>,
    pub runs: Vec<Run>,
    pub refused: Option<String>,
}

/// What `larp-gpu` (`program_options::of`) logs once for each listed program it
/// translates, with `program`, `changes` and `digest`.
pub const TAKEN: &str = "LARP_PROGRAM_OPTIONS: this program is translated under options of its own";

/// The lines of `log` that say the layer translates `program` under its own options.
fn taken<'a>(log: &'a str, program: &str) -> Vec<&'a str> {
    let program = program.to_ascii_lowercase();
    let named = |line: &&str| line.contains(TAKEN) && line.to_ascii_lowercase().contains(&program);
    log.lines().filter(named).collect()
}

/// Why `log` does not show that `l`'s program ran under its options, if it does not.
fn not_taken(log: &str, l: &Listed) -> Option<String> {
    let lines = taken(log, &l.program);
    if lines.is_empty() {
        return Some(format!(
            "its log shows no program-options line for {}",
            l.program
        ));
    }
    let digest = l.digest.as_deref()?;
    let logged = |line: &&str| {
        let field = line
            .split_whitespace()
            .find_map(|w| w.strip_prefix("digest="));
        field.is_some_and(|d| d.eq_ignore_ascii_case(digest))
    };
    (!lines.iter().any(logged)).then(|| {
        format!(
            "its log shows {} under other options than digest {digest}: the game's settings are not the captured ones",
            l.program
        )
    })
}

/// Why a run of `side` does not count, if it does not.
pub fn refusal(side: &str, runs: &[Run], log: &str, listed: &[Listed]) -> Option<String> {
    if let Some(run) = runs.iter().find(|r| r.status != Status::Ok) {
        return Some(
            run.reason
                .clone()
                .unwrap_or_else(|| "a run not ok".to_owned()),
        );
    }
    if side == "B" {
        return listed.iter().find_map(|l| not_taken(log, l));
    }
    (log.contains(TAKEN))
        .then(|| "side A's log shows program options: LARP_PROGRAM_OPTIONS was set".to_owned())
}

fn launch(folder: &Path, min_draws: u32, listed: &[Listed]) -> Result<Launch> {
    let runs = bench_runs(folder, min_draws)?;
    let first = runs.first().context("no run")?;
    let log_path = folder.join("play.log");
    let log =
        std::fs::read(&log_path).with_context(|| format!("reading {}", log_path.display()))?;
    let side = first.variant.name.clone();
    let round = first.plan.as_ref().and_then(|p| p.round);
    let refused = refusal(&side, &runs, &String::from_utf8_lossy(&log), listed);
    Ok(Launch {
        folder: folder.to_owned(),
        side,
        round,
        runs,
        refused,
    })
}

/// The runs of `side` that count, of the bench `id` whose program, if any, is `program`.
fn runs_of<'a>(
    launches: &'a [Launch],
    side: &str,
    id: &str,
    program: Option<&str>,
) -> Vec<&'a Run> {
    let named = |r: &Run| match program {
        None => true,
        Some(p) => (r.bench.params.get("program").and_then(Value::as_str))
            .is_some_and(|name| name.starts_with(&format!("{p}."))),
    };
    (launches.iter())
        .filter(|l| l.side == side && l.refused.is_none())
        .flat_map(|l| l.runs.iter())
        .filter(|r| r.bench.id == id && named(r))
        .collect()
}

/// B against A for the bench `id` (of `program`), or why there is no comparison.
fn compared(
    launches: &[Launch],
    id: &str,
    program: Option<&str>,
    args: &VerifyArgs,
) -> Result<Comparison, String> {
    let a = runs_of(launches, "A", id, program);
    let b = runs_of(launches, "B", id, program);
    let settings = Settings {
        by: "variant".to_owned(),
        threshold_pct: args.threshold_pct,
        better: Better::Lower,
        seed: args.seed,
        resamples: RESAMPLES,
        level: 0.95,
    };
    compare(("A", &a), ("B", &b), &settings).map_err(|e| format!("{e:#}"))
}

/// A value's word as its records write it (`improved`, `paired`).
fn word(value: impl serde::Serialize) -> String {
    let value = serde_json::to_value(value).unwrap_or_default();
    value.as_str().unwrap_or_default().to_owned()
}

/// The verdict of a comparison, `inconclusive` where there is none.
pub fn verdict(c: &Result<Comparison, String>) -> String {
    c.as_ref()
        .map_or_else(|_| "inconclusive".to_owned(), |c| word(c.verdict))
}

fn comparison_json(c: &Result<Comparison, String>) -> Value {
    match c {
        Ok(c) => json!({
            "verdict": word(c.verdict),
            "ratio": { "estimate": c.ratio.estimate, "low": c.ratio.low, "high": c.ratio.high, "method": c.ratio.method },
            "design": word(c.design),
            "runs_a_side": c.reference.runs.len().min(c.candidate.runs.len()),
            "a_median": c.reference.median,
            "b_median": c.candidate.median,
            "reason": c.reason,
        }),
        Err(why) => json!({ "verdict": "inconclusive", "reason": why }),
    }
}

fn comparison_cells(c: &Result<Comparison, String>) -> String {
    match c {
        Ok(c) => format!(
            "{} | {:.4} [{:.4}, {:.4}] | {:.3} | {:.3} | {}, {} runs a side | {}",
            word(c.verdict),
            c.ratio.estimate,
            c.ratio.low,
            c.ratio.high,
            c.reference.median,
            c.candidate.median,
            word(c.design),
            c.reference.runs.len().min(c.candidate.runs.len()),
            c.reason.as_deref().unwrap_or("")
        ),
        Err(why) => format!("inconclusive | - | - | - | - | {why}"),
    }
}

/// What the series came to.
pub struct Verified {
    pub launches: Vec<Launch>,
    pub frame: Result<Comparison, String>,
    /// Each listed program and its comparison.
    pub programs: Vec<(Listed, Result<Comparison, String>)>,
}

pub fn verified(args: &VerifyArgs) -> Result<Verified> {
    let text = std::fs::read_to_string(&args.program_options)
        .with_context(|| format!("reading {}", args.program_options.display()))?;
    let listed = read_options(&text)?;
    ensure!(
        !listed.is_empty(),
        "{} lists no program",
        args.program_options.display()
    );
    let folders = run_folders(&args.bench)?;
    ensure!(
        !folders.is_empty(),
        "no run.json under {}",
        args.bench.display()
    );
    let launches = (folders.iter())
        .map(|f| launch(f, args.min_draws, &listed))
        .collect::<Result<Vec<_>>>()?;
    let compared_program = |l: Listed| {
        let c = compared(&launches, PROGRAM, Some(&l.program), args);
        (l, c)
    };
    Ok(Verified {
        frame: compared(&launches, FRAME, None, args),
        programs: listed.into_iter().map(compared_program).collect(),
        launches,
    })
}

fn summary(args: &VerifyArgs, v: &Verified) -> Value {
    let launches: Vec<Value> = (v.launches.iter())
        .map(|l| {
            json!({
                "folder": l.folder.display().to_string(),
                "side": l.side,
                "round": l.round,
                "counted": l.refused.is_none(),
                "refused": l.refused,
            })
        })
        .collect();
    let programs: Vec<Value> = (v.programs.iter())
        .map(|(l, c)| {
            json!({
                "program": l.program,
                "settings": l.changes,
                "settings_digest": l.digest,
                "card_ms_per_frame": comparison_json(c),
            })
        })
        .collect();
    json!({
        "kind": "autolab.verify",
        "bench": args.bench.display().to_string(),
        "program_options": args.program_options.display().to_string(),
        "threshold_pct": args.threshold_pct,
        "runs": launches,
        "frame_ms": comparison_json(&v.frame),
        "programs": programs,
    })
}

fn markdown(args: &VerifyArgs, v: &Verified) -> String {
    let counted = v.launches.iter().filter(|l| l.refused.is_none()).count();
    let mut page = format!(
        "# autolab verify\n\n{} runs of {}, {counted} counted; δ = {} %. B/A paired by round where both sides have it; \
         measured in the game.\n\n| | verdict | B/A [95 %] | A median | B median | design | reason |\n|---|---|---|---|---|---|---|\n",
        v.launches.len(),
        args.bench.display(),
        args.threshold_pct
    );
    let _ = writeln!(page, "| frame ms | {} |", comparison_cells(&v.frame));
    for (l, c) in &v.programs {
        let _ = writeln!(
            page,
            "| `{}` card ms a frame (`{}`) | {} |",
            l.program,
            l.changes,
            comparison_cells(c)
        );
    }
    let refused: Vec<&Launch> = v.launches.iter().filter(|l| l.refused.is_some()).collect();
    if !refused.is_empty() {
        page.push_str("\n## Refused runs\n\n");
        for l in refused {
            let _ = writeln!(
                page,
                "- {}: {}",
                l.folder.display(),
                l.refused.as_deref().unwrap_or("")
            );
        }
    }
    page
}

/// `viper-lab autolab verify`.
pub fn run(args: &VerifyArgs) -> Result<Verified> {
    let v = verified(args)?;
    std::fs::create_dir_all(&args.out)
        .with_context(|| format!("creating {}", args.out.display()))?;
    let doc = serde_json::to_string_pretty(&summary(args, &v))? + "\n";
    std::fs::write(args.out.join("verify.json"), doc)?;
    std::fs::write(args.out.join("verify.md"), markdown(args, &v))?;
    println!("frame ms: {}", verdict(&v.frame));
    for (l, c) in &v.programs {
        println!("{}: {}", l.program, verdict(c));
    }
    println!("{}", args.out.join("verify.md").display());
    Ok(v)
}
