//! `viper-lab results`: the laboratory's records (`viper-record`). Other
//! tools' outputs imported as `viper.run/1` records, comparisons, histories
//! with their change points, reports, a dashboard, and experiment plans.

mod compare;
mod dashboard;
mod history;
pub(crate) mod import;
pub(crate) mod plan;
mod report;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context as _, Result};
use clap::{Args, Subcommand};
use viper_record::store::{Loaded, read};
use viper_record::{Better, Run, Status};

#[derive(Subcommand)]
pub enum Command {
    /// Turn another tool's output into `viper.run/1` records, appended to a
    /// store (a `.jsonl` file).
    Import {
        #[command(subcommand)]
        source: import::Source,
    },
    /// Two sets of runs, by variant or by commit, for each bench instance
    /// and environment: B/A with its interval, a test, a verdict.
    Compare {
        /// Stores: `.jsonl` files or folders of them.
        #[arg(required = true)]
        stores: Vec<PathBuf>,
        /// What tells the sets apart.
        #[arg(long, value_enum, default_value_t = compare::By::Variant)]
        by: compare::By,
        /// The reference (A): a variant's name, or a commit or its prefix.
        #[arg(long)]
        reference: String,
        /// The candidate (B).
        #[arg(long)]
        candidate: String,
        /// The practical threshold δ in percent (default: the bench's
        /// definition, else 2).
        #[arg(long)]
        threshold_pct: Option<f64>,
        /// Seed of the bootstrap, recorded in each comparison.
        #[arg(long, default_value_t = 1)]
        seed: u64,
        #[arg(long, default_value_t = viper_record::ratio::RESAMPLES)]
        resamples: usize,
        /// A store to append the `viper.comparison/1` records to.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// The series of each bench instance, variant and environment, and
    /// their change points (E-Divisive means).
    History {
        #[arg(required = true)]
        stores: Vec<PathBuf>,
        #[command(flatten)]
        detect: Detect,
        /// Folder to write `history.md` and `history.json` in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// The most expensive components (the card's time by program and by
    /// work), with opportunities weighted by that cost.
    Report {
        #[arg(required = true)]
        stores: Vec<PathBuf>,
        /// Bench ids whose instances are components, once each.
        #[arg(long = "bench", default_values_t = ["game.card.program".to_owned(), "game.card.zone".to_owned()])]
        benches: Vec<String>,
        /// A `report.json` of `viper-lab report`: its host/console factors
        /// give estimated savings.
        #[arg(long, value_name = "JSON")]
        factors: Option<PathBuf>,
        /// Components listed in each group.
        #[arg(long, default_value_t = 30)]
        top: usize,
        /// Folder to write `report.md`, `report.json` and `report.csv` in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// One HTML file of trend charts, without scripts or anything fetched.
    Dashboard {
        #[arg(required = true)]
        stores: Vec<PathBuf>,
        #[command(flatten)]
        detect: Detect,
        #[arg(long, default_value = "dashboard.html")]
        out: PathBuf,
    },
    /// Experiment plans: make one from a spec, follow it.
    Plan(plan::PlanArgs),
}

/// The change-point detection's settings.
#[derive(Args, Clone)]
pub struct Detect {
    /// Seed of the permutations, recorded with the change points.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// A change point is kept at this permutation p-value or below.
    #[arg(long, default_value_t = 0.05)]
    significance: f64,
    #[arg(long, default_value_t = 199)]
    permutations: usize,
    /// The fewest points on each side of a change.
    #[arg(long, default_value_t = 3)]
    min_size: usize,
}

impl Detect {
    fn config(&self) -> viper_record::changepoint::EDivisive {
        viper_record::changepoint::EDivisive {
            significance: self.significance,
            permutations: self.permutations,
            min_size: self.min_size,
            seed: self.seed,
        }
    }
}

pub fn run(command: Command) -> Result<()> {
    match command {
        Command::Import { source } => import::run(source),
        Command::Compare {
            stores,
            by,
            reference,
            candidate,
            threshold_pct,
            seed,
            resamples,
            out,
        } => {
            let loaded = load(&stores)?;
            let ask = compare::Ask {
                by,
                reference,
                candidate,
                threshold_pct,
                seed,
                resamples,
            };
            compare::run(&loaded, &ask, out.as_deref())
        }
        Command::History {
            stores,
            detect,
            out,
        } => history::run(&load(&stores)?, &detect.config(), out.as_deref()),
        Command::Report {
            stores,
            benches,
            factors,
            top,
            out,
        } => report::run(
            &load(&stores)?,
            &benches,
            factors.as_deref(),
            top,
            out.as_deref(),
        ),
        Command::Dashboard {
            stores,
            detect,
            out,
        } => dashboard::run(&load(&stores)?, &detect.config(), &out),
        Command::Plan(args) => plan::run(args),
    }
}

/// The stores' records; the lines that are none are said, not dropped.
fn load(stores: &[PathBuf]) -> Result<Loaded> {
    let loaded = read(stores)?;
    for problem in &loaded.problems {
        eprintln!("not read: {problem}");
    }
    if loaded.duplicates > 0 {
        eprintln!("{} records read twice, counted once", loaded.duplicates);
    }
    Ok(loaded)
}

/// `key=value` pairs, the values as text.
fn pairs(items: &[String]) -> Result<BTreeMap<String, String>> {
    items
        .iter()
        .map(|item| {
            let (key, value) = item
                .split_once('=')
                .with_context(|| format!("{item:?} is not KEY=VALUE"))?;
            Ok((key.to_owned(), value.to_owned()))
        })
        .collect()
}

/// The runs that count: status ok.
fn ok_runs(loaded: &Loaded) -> impl Iterator<Item = &Run> {
    loaded.runs.iter().filter(|run| run.status == Status::Ok)
}

/// Whether lower is better for a run's bench, by its definition if the
/// stores hold one.
fn better(loaded: &Loaded, run: &Run) -> Better {
    loaded
        .bench(&run.bench.id, run.bench.version)
        .map_or(Better::Lower, |bench| bench.metric.better)
}

/// A short name of an environment: its fingerprint's first eight digits,
/// and the GPU or the CPU when known.
fn environment(run: &Run) -> String {
    let fingerprint = run.fingerprint();
    let machine = run.host.gpu.as_ref().or(run.host.cpu.as_ref());
    match machine {
        Some(machine) => format!("{} ({machine})", &fingerprint[..8]),
        None => fingerprint[..8].to_owned(),
    }
}

/// A number with a few significant digits, for tables.
fn number(value: f64) -> String {
    match value.abs() {
        0.0 => "0".to_owned(),
        v if v >= 100.0 => format!("{value:.1}"),
        v if v >= 1.0 => format!("{value:.3}"),
        _ => format!("{value:.4}"),
    }
}
