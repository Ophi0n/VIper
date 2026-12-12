//! `viper-lab tune`: the autotuning loop of the translation strategies. A search
//! space of the translator's switches (`space.rs`), evaluated by fidelity (`eval.rs`:
//! L0 translation, L1 DXIL statistics, L2 RGA's ISA, L3 the card's time in the game),
//! searched by strategies (`search.rs`), recorded in an append-only journal of
//! `viper.run/1` records (`journal.rs`, `record.rs`), ranked (`rank.rs`), measured in
//! the game by plan (`plan.rs`), and the strategies compared offline (`replay.rs`).

mod budget;
pub(crate) mod eval;
mod holdout;
mod journal;
mod page;
mod plan;
mod rank;
mod record;
mod replay;
mod search;
pub(crate) mod space;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use larp_shader::emit;
use viper_record::Host;

use crate::cardtimes;
use crate::dump::{self, Program};
use crate::translate::Variant;
use budget::Limits;
use eval::{Blob, Compiler, Fidelity, Outcome};
use journal::Journal;
use record::{Common, Entry, Made};
use search::{Search, Strategy};
use space::Space;

#[derive(Subcommand)]
pub enum Command {
    /// The search space: each switch, its domain and why, the dependencies, the points.
    Space {
        #[command(flatten)]
        space: SpaceArgs,
    },
    /// Search each program of a dump: L0 or L1 in this process, then with `--fidelity
    /// l2` each distinct DXIL through RGA. Resumes from the journal of `--out`.
    Run(Box<RunArgs>),
    /// The ranked candidates of each program and the global table: tune.md, tune.json.
    Report(ReportArgs),
    /// The measurement plan for the owner's PC: what to time in the game, by priority.
    Plan(Box<plan::PlanArgs>),
    /// The game's runs of the plans (a store of `results import bench`) into
    /// comparisons.
    Import(plan::ImportArgs),
    /// Each strategy against the journal's complete table, as if it searched.
    Replay(replay::ReplayArgs),
}

#[derive(Args, Clone)]
pub struct SpaceArgs {
    /// Also the inexact values (a study apart: never a default).
    #[arg(long)]
    inexact: bool,
}

#[derive(Args)]
pub struct RunArgs {
    /// The dump: `<hash>.<stage>.cdxil` files, or folders of them.
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// The tuner's folder: journal, programs, report.
    #[arg(long)]
    out: PathBuf,
    #[arg(long, value_enum, default_value = "l1")]
    fidelity: Fidelity,
    #[arg(long, value_enum, default_value = "exhaustive")]
    strategy: Strategy,
    /// Exhaustive: every point, the switches found inert alone too.
    #[arg(long)]
    full: bool,
    #[command(flatten)]
    space: SpaceArgs,
    /// New evaluations at most (those found in the journal are free).
    #[arg(long)]
    max_evals: Option<usize>,
    /// Wall time at most, in seconds.
    #[arg(long)]
    max_seconds: Option<f64>,
    /// Points at most for each program.
    #[arg(long)]
    per_program: Option<usize>,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Threads (default: every logical core).
    #[arg(long)]
    jobs: Option<usize>,
    /// `play.log` files of runs with `LARP_CARD_TIMES=1`: the hottest programs first.
    #[arg(long = "card-times", value_name = "LOG")]
    card_times: Vec<PathBuf>,
    #[command(flatten)]
    rga: RgaArgs,
}

#[derive(Args)]
pub struct RgaArgs {
    /// L2: RGA's executable (default: `RGA` of the environment).
    #[arg(long)]
    rga: Option<PathBuf>,
    #[arg(long, default_value = "gfx1031")]
    asic: String,
    /// L2: the installed driver's `amdxc64.dll`.
    #[arg(long, value_name = "DLL")]
    amdxc: Option<PathBuf>,
    /// L2: one more argument for RGA, once each (`--rga-arg=--all-model`).
    #[arg(long = "rga-arg", value_name = "ARG", allow_hyphen_values = true)]
    rga_args: Vec<String>,
    /// L2: a folder of `<hash>.<stage>.rootsig`.
    #[arg(long, value_name = "DIR")]
    rootsigs: Option<PathBuf>,
    /// L2: the root signature of a program without its own.
    #[arg(long, value_name = "FILE")]
    rs_bin: Option<PathBuf>,
    /// L2: distinct DXILs compiled at most, the hottest programs' first.
    #[arg(long)]
    max_compiles: Option<usize>,
}

#[derive(Args)]
pub struct ReportArgs {
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    space: SpaceArgs,
    #[arg(long = "card-times", value_name = "LOG")]
    card_times: Vec<PathBuf>,
    /// The margin δ of the Pareto front, in percent.
    #[arg(long, default_value_t = 2.0)]
    margin_pct: f64,
    /// One group of programs in this many is held out.
    #[arg(long, default_value_t = 5)]
    hold_out: u64,
    /// Programs the page details, the heaviest in the game first.
    #[arg(long, default_value_t = 50)]
    top: usize,
}

/// The card's milliseconds a frame by program, the mean over `logs`.
fn weights(logs: &[PathBuf]) -> Result<BTreeMap<String, f64>> {
    let mut sums: BTreeMap<String, f64> = BTreeMap::new();
    for log in logs {
        let bytes = std::fs::read(log).with_context(|| format!("reading {}", log.display()))?;
        for (program, ms) in cardtimes::parse(&String::from_utf8_lossy(&bytes)) {
            *sums.entry(program).or_default() += ms / logs.len() as f64;
        }
    }
    Ok(sums)
}

fn shell(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// The space of `args` for the host model of the shell, its points' options and their
/// digests.
fn space_of(args: &SpaceArgs) -> (Space, Vec<Variant>, Vec<String>) {
    let space = Space::new(args.inexact, space::host_is_amd(&shell));
    let variants = space.variants(&shell);
    let digests = variants.iter().map(|v| v.options.digest()).collect();
    (space, variants, digests)
}

fn assumed(v: &Variant, fidelity: Fidelity) -> String {
    match fidelity {
        Fidelity::L0 => "-".to_owned(),
        _ => format!(
            "uniform_readonly_loads={}",
            u8::from(v.assumed.uniform_readonly_loads)
        ),
    }
}

/// What every evaluation of one search shares.
struct Evaluator<'a> {
    space: &'a Space,
    variants: &'a [Variant],
    digests: &'a [String],
    journal: &'a Journal,
    common: &'a Common,
    limits: &'a Limits,
    fidelity: Fidelity,
}

impl Evaluator<'_> {
    /// `point` of `p`: from the journal, else translated and recorded.
    fn evaluate(&self, p: &Program, rules: &str, point: usize) -> Option<Outcome> {
        let v = &self.variants[point];
        let assumed = assumed(v, self.fidelity);
        let key =
            journal::translation_key(self.fidelity, &p.key, &self.digests[point], rules, &assumed);
        if let Some(found) = self.journal.get(&key) {
            return Some(found.outcome());
        }
        if !self.limits.take() {
            return None;
        }
        let (outcome, _) = eval::translate(p, v, self.fidelity);
        let made = Made {
            key,
            fidelity: self.fidelity,
            subject: &p.key,
            label: v.name.as_deref().unwrap_or("base"),
            env: &self.space.env(&self.space.points[point]),
            options: Some(&self.digests[point]),
            toolchain: BTreeMap::from([("rules".to_owned(), rules.to_owned())]),
            conditions: BTreeMap::from([("assumptions".to_owned(), assumed)]),
            outcome: &outcome,
        };
        if let Err(e) = self.journal.append(Entry::new(self.common, made)) {
            eprintln!("{}: {e:#}", p.key);
        }
        Some(outcome)
    }
}

fn rules(p: &Program) -> String {
    blake3::Hash::from_bytes(emit::rules_for(&p.container)).to_hex()[..16].to_owned()
}

/// The programs, the heaviest in the game first, then by key.
fn hottest_first<'a>(programs: &'a [Program], weights: &BTreeMap<String, f64>) -> Vec<&'a Program> {
    let mut order: Vec<&Program> = programs.iter().collect();
    let ms = |p: &Program| weights.get(&p.key).copied().unwrap_or(0.0);
    order.sort_by(|a, b| ms(b).total_cmp(&ms(a)).then(a.key.cmp(&b.key)));
    order
}

fn run(args: RunArgs) -> Result<()> {
    let programs = dump::programs(&args.paths)?;
    let (space, variants, digests) = space_of(&args.space);
    let journal = Journal::open(&args.out)?;
    if let Some(said) = journal.said() {
        eprintln!("{said}");
    }
    let weights = weights(&args.card_times)?;
    holdout::write(
        &args.out,
        programs
            .iter()
            .map(|p| (p.key.clone(), holdout::facts(p)))
            .collect(),
    )?;
    let common = Common {
        host: Host::detect(),
        toolchain: journal::translator(),
    };
    let limits = Limits::new(args.max_evals, args.max_seconds);
    let fidelity = args.fidelity.min(Fidelity::L1);
    let shared = Evaluator {
        space: &space,
        variants: &variants,
        digests: &digests,
        journal: &journal,
        common: &common,
        limits: &limits,
        fidelity,
    };
    let started = Instant::now();
    let order = hottest_first(&programs, &weights);
    let trails = crate::each(&order, args.jobs.unwrap_or_else(crate::cores), |p| {
        let rules = rules(p);
        let search = Search {
            space: &space,
            fidelity,
            budget: args.per_program.unwrap_or(usize::MAX),
            prune: !args.full,
            seed: args.seed ^ holdout::hash_of(&p.key),
        };
        search.run(args.strategy, &mut |point| {
            shared.evaluate(p, &rules, point)
        })
    });
    let seconds = started.elapsed().as_secs_f64();
    println!(
        "{}",
        page::run_summary(&space, &trails, limits.used(), seconds, fidelity)
    );
    if let Some(limit) = limits.reached() {
        println!("stopped by the limit on {limit}: run again to go on");
    }
    if args.fidelity == Fidelity::L2 {
        compile(
            &args, &order, &journal, &common, &space, &variants, &digests,
        )?;
    }
    let report = ReportArgs {
        out: args.out.clone(),
        space: args.space.clone(),
        card_times: args.card_times.clone(),
        margin_pct: 2.0,
        hold_out: 5,
        top: 50,
    };
    page::write(&report, &journal.entries(), &space, &digests, &weights)
}

/// L2: each distinct feasible DXIL of the programs (the hottest first) not compiled by
/// this compiler yet, translated again from its simplest point and through RGA.
fn compile(
    args: &RunArgs,
    order: &[&Program],
    journal: &Journal,
    common: &Common,
    space: &Space,
    variants: &[Variant],
    digests: &[String],
) -> Result<()> {
    let compiler = Compiler {
        tool: crate::rga::Tool {
            rga: args.rga.rga.as_deref(),
            asic: &args.rga.asic,
            amdxc: args.rga.amdxc.as_deref(),
            extra: &args.rga.rga_args,
        },
        rootsigs: args.rga.rootsigs.as_deref(),
        rs_bin: args.rga.rs_bin.as_deref(),
        jobs: args.jobs.unwrap_or(1),
    };
    let toolchain = compiler.toolchain()?;
    let known = rank::known(&journal.entries(), digests);
    let mut queued = BTreeSet::new();
    let mut queue: Vec<(&Program, usize, String)> = Vec::new();
    for &p in order {
        let Some(tried) = known.programs.get(&p.key) else {
            continue;
        };
        for c in rank::candidates(space, tried, &known.isa, 0.0) {
            let Some(dxil) = c.translation.dxil.clone() else {
                continue;
            };
            let key = journal::compile_key(&dxil, &toolchain);
            if journal.get(&key).is_none() && queued.insert(dxil.clone()) {
                queue.push((p, c.points[0], dxil));
            }
        }
    }
    queue.truncate(args.rga.max_compiles.unwrap_or(usize::MAX));
    let mut compiled = 0;
    for batch in queue.chunks(64) {
        let blobs: Vec<Blob> = batch
            .iter()
            .map(|(p, point, dxil)| {
                let (_, bytes) = eval::translate(p, &variants[*point], Fidelity::L0);
                Blob {
                    dxil: dxil.clone(),
                    stage: p.key.rsplit('.').next().unwrap_or_default().to_owned(),
                    program: p.key.clone(),
                    bytes,
                }
            })
            .collect();
        let outcomes = compiler.compile(&args.out.join("l2"), &blobs)?;
        for ((p, point, dxil), (blob, mut outcome)) in batch.iter().zip(blobs.iter().zip(outcomes))
        {
            if eval::hash32(&blob.bytes) != *dxil {
                outcome = Outcome::failed(
                    viper_record::Status::Failed,
                    "translated again, another DXIL: the translation is not deterministic"
                        .to_owned(),
                    outcome.seconds,
                );
            }
            let made = Made {
                key: journal::compile_key(dxil, &toolchain),
                fidelity: Fidelity::L2,
                subject: dxil,
                label: &space.label(&space.points[*point]),
                env: &space.env(&space.points[*point]),
                options: Some(&digests[*point]),
                toolchain: toolchain.clone(),
                conditions: BTreeMap::from([("program".to_owned(), p.key.clone())]),
                outcome: &outcome,
            };
            journal.append(Entry::new(common, made))?;
            compiled += 1;
        }
    }
    println!(
        "L2: {compiled} distinct DXILs compiled, {} in the queue",
        queue.len()
    );
    Ok(())
}

fn report(args: &ReportArgs) -> Result<()> {
    let (space, _, digests) = space_of(&args.space);
    let journal = Journal::open(&args.out)?;
    if let Some(said) = journal.said() {
        eprintln!("{said}");
    }
    page::write(
        args,
        &journal.entries(),
        &space,
        &digests,
        &weights(&args.card_times)?,
    )
}

pub fn run_command(command: Command) -> Result<()> {
    match command {
        Command::Space { space } => {
            let (space, _, digests) = space_of(&space);
            print!("{}", page::space(&space, &digests));
            Ok(())
        }
        Command::Run(args) => run(*args),
        Command::Report(args) => report(&args),
        Command::Plan(args) => plan::plan(&args),
        Command::Import(args) => plan::import(&args),
        Command::Replay(args) => replay::run(&args),
    }
}
