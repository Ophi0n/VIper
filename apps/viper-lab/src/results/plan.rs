//! `results plan`: a plan made from a small spec (`viper.plan/1`, its
//! tasks in the order to run them, the seed that drew the order), and its
//! journal (`viper.task/1` lines beside it) that says what is done, so an
//! interrupted campaign goes on where it stopped. The in-game bench
//! follows the same file: a game plan has six paired rounds at least, the
//! order drawn inside each round, the whole run as the unit.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, bail};
use clap::{Args, Subcommand};
use viper_record::plan::Spec;
use viper_record::store::{append, read};
use viper_record::{Plan, Record, Status, TaskDone};

#[derive(Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct PlanArgs {
    #[command(subcommand)]
    command: Option<PlanCommand>,
    /// A spec (JSON): id, kind (cpu, gpu, offline, game), rounds,
    /// instances ({id, version, params}), variants ({name, settings}),
    /// and a seed or none.
    spec: Option<PathBuf>,
    /// The plan to write.
    #[arg(long, default_value = "plan.json")]
    out: PathBuf,
    /// The seed when the spec has none (default: drawn from the clock; the
    /// plan records it either way).
    #[arg(long)]
    seed: Option<u64>,
}

#[derive(Subcommand)]
enum PlanCommand {
    /// What is done and what remains, by the plan's journal.
    Status {
        plan: PathBuf,
        /// The journal (default: `<plan>.journal.jsonl` beside the plan).
        #[arg(long)]
        journal: Option<PathBuf>,
    },
    /// Write the end of a task in the journal.
    Mark {
        plan: PathBuf,
        position: usize,
        /// ok, failed, refused, skipped, timeout or invalidated; only ok
        /// and skipped tasks are not run again.
        #[arg(long, default_value = "ok")]
        status: String,
        #[arg(long)]
        run_id: Option<String>,
        #[arg(long)]
        reason: Option<String>,
        #[arg(long)]
        journal: Option<PathBuf>,
    },
}

fn journal_of(plan: &Path, journal: Option<PathBuf>) -> PathBuf {
    journal.unwrap_or_else(|| plan.with_extension("journal.jsonl"))
}

pub(super) fn read_plan(path: &Path) -> Result<Plan> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    match Record::parse(&text)? {
        Record::Plan(plan) => Ok(*plan),
        _ => bail!("{} is not a viper.plan/1", path.display()),
    }
}

fn read_journal(path: &Path) -> Result<Vec<TaskDone>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let loaded = read(&[path.to_owned()])?;
    for problem in &loaded.problems {
        eprintln!("not read: {problem}");
    }
    Ok(loaded.journal)
}

/// Now, UTC, RFC 3339 to the second (Hinnant's days-to-civil).
pub(crate) fn now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = ((seconds / 86_400) as i64, seconds % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

pub(super) fn status_page(plan: &Plan, journal: &[TaskDone]) -> String {
    let remaining = plan.remaining(journal);
    let mut md = format!(
        "Plan {} ({:?}, seed {}): {} rounds, {} of {} tasks done, {} remaining.\n",
        plan.id,
        plan.kind,
        plan.seed,
        plan.rounds,
        plan.tasks.len() - remaining.len(),
        plan.tasks.len(),
        remaining.len()
    );
    let Some(next) = remaining.first() else {
        md.push_str("Every task is done.\n");
        return md;
    };
    let settings = plan
        .variants
        .iter()
        .find(|v| v.name == next.variant)
        .map(|v| serde_json::to_string(&v.settings).unwrap_or_default())
        .unwrap_or_default();
    writeln!(
        md,
        "Next: task {}, round {}: {} under {} {settings}\n\n| task | round | bench instance | variant |\n|---:|---:|---|---|",
        next.position,
        next.round,
        next.bench.instance(),
        next.variant
    )
    .unwrap();
    for task in remaining {
        writeln!(
            md,
            "| {} | {} | {} | {} |",
            task.position,
            task.round,
            task.bench.instance(),
            task.variant
        )
        .unwrap();
    }
    md
}

fn make(spec_path: &Path, out: &Path, seed: Option<u64>) -> Result<()> {
    let text = std::fs::read_to_string(spec_path)
        .with_context(|| format!("reading {}", spec_path.display()))?;
    let spec: Spec = serde_json::from_str(&text)
        .with_context(|| format!("{} is not a plan spec", spec_path.display()))?;
    let clock = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
    };
    let seed = spec.seed.or(seed).unwrap_or_else(clock);
    let plan = spec.plan(seed)?;
    if out.exists() {
        bail!("{} exists: a plan is not overwritten", out.display());
    }
    let record = Record::Plan(Box::new(plan.clone()));
    std::fs::write(out, serde_json::to_string_pretty(&record)? + "\n")?;
    println!(
        "wrote {} ({} tasks, seed {seed})",
        out.display(),
        plan.tasks.len()
    );
    print!("{}", status_page(&plan, &[]));
    Ok(())
}

pub fn run(args: PlanArgs) -> Result<()> {
    match args.command {
        None => {
            let spec = args.spec.context("a spec, or `status` or `mark`")?;
            make(&spec, &args.out, args.seed)
        }
        Some(PlanCommand::Status { plan, journal }) => {
            let journal = read_journal(&journal_of(&plan, journal))?;
            print!("{}", status_page(&read_plan(&plan)?, &journal));
            Ok(())
        }
        Some(PlanCommand::Mark {
            plan: path,
            position,
            status,
            run_id,
            reason,
            journal,
        }) => {
            let plan = read_plan(&path)?;
            if !plan.tasks.iter().any(|t| t.position == position) {
                bail!("plan {} has no task {position}", plan.id);
            }
            let status: Status = serde_json::from_value(status.clone().into())
                .with_context(|| format!("no status {status:?}"))?;
            let entry = TaskDone {
                plan: plan.id.clone(),
                position,
                status,
                run_id,
                at: Some(now()),
                reason,
            };
            let journal = journal_of(&path, journal);
            append(&journal, &[Record::Task(entry)])?;
            print!("{}", status_page(&plan, &read_journal(&journal)?));
            Ok(())
        }
    }
}
