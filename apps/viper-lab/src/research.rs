//! `viper-lab research`: the autonomous research loop, deterministic and without any AI
//! agent in it. It finds what to work on from what the laboratory knows (`find.rs`), ranks
//! it by expected value per second learned from its own journal (`schedule.rs`), runs the
//! laboratory's tools within a budget of wall time and solver calls (`engine.rs`,
//! `execute.rs`), keeps every outcome in an append-only journal whose results stand only
//! while their inputs are unchanged (`journal.rs`, `inputs.rs`), hands the hardware work to
//! Codex as plans (`codex.rs`), and reports (`report.rs`). `docs/viper/nuit/boucle-recherche.md`.

mod codex;
mod engine;
mod execute;
mod facts;
mod find;
mod inputs;
mod item;
mod journal;
mod report;
mod schedule;
mod session;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Subcommand};

#[derive(Subcommand)]
pub enum Command {
    /// One session: find, rank, run within the budget, hand Codex its plan, report in
    /// `<state>/<session>/`.
    Run(RunArgs),
    /// The items and their ranking, nothing run, the journal untouched: a report in
    /// `<work>/sessions/<session>/`.
    Next(RunArgs),
    /// What the journal has learned: by kind, the outcomes, the probability of paying and
    /// the cost per unit; the items a stopped session left running.
    Status {
        #[arg(long, default_value = "docs/viper/nuit/research")]
        state: PathBuf,
    },
}

#[derive(Args)]
pub struct RunArgs {
    /// The repository's root.
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// The journal and the session reports.
    #[arg(long, default_value = "docs/viper/nuit/research")]
    state: PathBuf,
    /// Campaign folders, logs and the catalogue.
    #[arg(long, default_value = "target/research")]
    work: PathBuf,
    /// Wall time of the session.
    #[arg(long, default_value_t = 20.0)]
    minutes: f64,
    /// Solver calls of the session.
    #[arg(long, default_value_t = 4000)]
    solver_calls: u64,
    /// z3 processes at once, four at most.
    #[arg(long, default_value_t = 4)]
    z3: usize,
    /// Actions at once.
    #[arg(long, default_value_t = 3)]
    jobs: usize,
    /// Write verified artefacts where the tools keep them: registry records, verdicts,
    /// counterexample programs.
    #[arg(long)]
    install: bool,
    /// A census of the title's opcodes (default: the committed one).
    #[arg(long, value_name = "OPCODES_JSON")]
    usage: Option<PathBuf>,
    /// Card times by program, to weight by the card's time (`verify catalog --cost`).
    #[arg(long, value_name = "CARDTIMES_JSON", requires = "usage")]
    cost: Option<PathBuf>,
    /// Autolab's results (`autolab.json`): what was measured on the card.
    #[arg(long, value_name = "AUTOLAB_JSON")]
    autolab: Option<PathBuf>,
    /// The card and driver a measurement is for.
    #[arg(long, default_value = "RX 6700 XT (gfx1031)")]
    hardware: String,
}

impl RunArgs {
    /// The settings, every path absolute: the tools run in other folders (`cargo test` in
    /// the package's).
    fn settings(self, dry_run: bool) -> Result<session::Settings> {
        let absolute = |p: PathBuf| std::path::absolute(p);
        Ok(session::Settings {
            root: absolute(self.root)?,
            state: absolute(self.state)?,
            work: absolute(self.work)?,
            minutes: self.minutes,
            solver_calls: self.solver_calls,
            z3: self.z3.clamp(1, 4),
            jobs: self.jobs,
            install: self.install,
            usage: self.usage.map(absolute).transpose()?,
            cost: self.cost.map(absolute).transpose()?,
            autolab: self.autolab.map(absolute).transpose()?,
            hardware: self.hardware,
            dry_run,
        })
    }
}

pub fn run_command(command: Command) -> Result<()> {
    match command {
        Command::Run(args) => announce(&session::session(&args.settings(false)?)?),
        Command::Next(args) => announce(&session::session(&args.settings(true)?)?),
        Command::Status { state } => status(&state),
    }
}

fn announce(w: &session::Written) -> Result<()> {
    let r = &w.report;
    let found: usize = r.ran.iter().map(|x| x.found.len()).sum();
    println!(
        "session {}: {} actions run, {found} facts, {} next, {} for Codex; {}",
        r.session,
        r.ran.len(),
        r.next.len(),
        r.codex.len(),
        w.dir.join("report.md").display()
    );
    Ok(())
}

fn status(state: &std::path::Path) -> Result<()> {
    let j = journal::Journal::open(state)?;
    let learned = schedule::Learned::from(j.outcomes());
    println!(
        "{:<20} {:>6} {:>6} {:>7} {:>10} {:>10}",
        "kind", "tried", "paid", "p", "s/unit", "calls/unit"
    );
    for k in item::Kind::ALL
        .iter()
        .filter(|k| k.info().runner == item::Runner::Loop)
    {
        let s = learned.kinds.get(k).copied().unwrap_or_default();
        println!(
            "{:<20} {:>6} {:>6} {:>7.3} {:>10.0} {:>10.0}",
            k.name(),
            s.tried,
            s.paid,
            learned.p_kind(*k),
            learned.seconds(*k),
            learned.calls(*k)
        );
    }
    let open = j.interrupted();
    if !open.is_empty() {
        println!(
            "interrupted, run first next session: {}",
            open.into_iter().collect::<Vec<_>>().join(", ")
        );
    }
    if j.unread > 0 {
        println!("{} lines of the journal are not viper.research/1", j.unread);
    }
    Ok(())
}
