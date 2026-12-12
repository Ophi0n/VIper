//! `viper-lab autolab run`: for each package of a captures folder, its variants, the
//! untimed verdict pass, then the variants judged `ok` timed with the base's A/A twin in
//! two processes or more, each with its own seed; the records imported, the winners
//! chosen (`select.rs`), and `program-options.txt`, `autolab.md` and `autolab.json`
//! written with the commands that verify the winners in the game. The changes asked for
//! their cost (`--cost-of`) are timed even where their output differs from the capture,
//! and never win: their B/A is the cost of exactness.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use larp_shader::emit::{HostModel, Options};
use serde_json::Value;
use viper_capture::{Package, Replayed, Verdict};
use viper_record::store::append_new;
use viper_record::{Record, Run};

use super::page;
use super::probe::{GpuStopped, Probe, Replay};
use super::select::{self, Process, Program};
use super::variants;

#[derive(Args)]
pub struct RunArgs {
    /// The folder the packages were written to (`LARP_RECORD_PACKAGES_DIR`), or one
    /// package.
    pub captures: PathBuf,
    /// viper-probe's executable.
    #[arg(long)]
    pub probe: PathBuf,
    #[arg(long)]
    pub out: PathBuf,
    /// `cardtimes.json` of `viper-lab cardtimes` on the run the packages were captured in.
    #[arg(long, value_name = "JSON")]
    pub card_times: Option<PathBuf>,
    /// Timed processes, a seed each.
    #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(2..))]
    pub processes: u32,
    /// The first process's seed; each next one takes the next number.
    #[arg(long, default_value_t = 1)]
    pub seed: u64,
    /// The replay's threshold δ in percent: the A/A twin within it, a winner beyond it.
    #[arg(long, default_value_t = 2.0)]
    pub threshold_pct: f64,
    /// hardware, warp, or an adapter's number.
    #[arg(long, default_value = "hardware")]
    pub adapter: String,
    /// Timing scope: isolated dispatches, or `restored:N` (2–16 dispatch times
    /// averaged per sample with mutable inputs restored before each measurement).
    #[arg(long, default_value = "isolated", value_parser = timing_mode)]
    pub mode: String,
    /// Upper bound on the timed samples recorded in each variant's command list.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1024))]
    pub block_limit: Option<u32>,
    /// Replays in smoke mode: the plumbing alone, no time means anything.
    #[arg(long)]
    pub smoke: bool,
    /// Also the variants that widen every program (`LARP_AMD_WIDEN=all`), made pipelines
    /// of on the card: for a deliberate study only (`--allow-widen-all` of the replay).
    #[arg(long)]
    pub allow_widen_all: bool,
    /// Test only these specified translator changes. Repeat for independent variants.
    #[arg(long = "variant", value_name = "CHANGES", value_parser = change)]
    pub variants: Vec<String>,
    /// A change asked for its cost, such as an exactness fix whose output differs from
    /// the capture (`LARP_FMA_FORM=exact`): timed even then, never a winner, its B/A in
    /// the cost of exactness; again for another.
    #[arg(long = "cost-of", value_name = "CHANGES", value_parser = change)]
    pub cost_of: Vec<String>,
    /// The release package `Run-Bench.ps1` starts, for the commands.
    #[arg(long, default_value = "C:\\larp-dev")]
    pub package: String,
}

/// A `--variant` or `--cost-of` text, each change a setting of the translator.
fn change(text: &str) -> Result<String, String> {
    let text = text.trim();
    Options::from_vars(|_| None, HostModel::default()).changed(text)?;
    Ok(text.to_owned())
}

fn timing_mode(text: &str) -> Result<String, String> {
    if text == "isolated" {
        return Ok(text.to_owned());
    }
    text.strip_prefix("restored:")
        .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse::<u32>().ok())
        .filter(|n| (2..=16).contains(n))
        .map(|n| format!("restored:{n}"))
        .ok_or_else(|| "expected isolated or restored:N with N between 2 and 16".to_owned())
}

impl RunArgs {
    pub fn seeds(&self) -> Vec<u64> {
        (0..u64::from(self.processes))
            .map(|n| self.seed + n)
            .collect()
    }

    pub fn delta(&self) -> f64 {
        self.threshold_pct / 100.0
    }

    pub fn isolated(&self) -> bool {
        self.mode == "isolated"
    }
}

/// What became of one package.
pub struct Done {
    /// The package's folder name.
    pub name: String,
    pub program: String,
    pub variants: usize,
    /// What the report should say beside the outcome.
    pub notes: Vec<String>,
    /// The program judged, or why it was not.
    pub outcome: Result<Program, String>,
}

/// The packages under `dir`: `dir` itself if it is one, else each folder below that is.
fn packages(dir: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    if dir.join(viper_capture::package::MANIFEST).is_file() {
        found.push(dir.to_owned());
        return Ok(());
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.is_dir())
        .collect();
    entries.sort();
    for entry in entries {
        packages(&entry, found)?;
    }
    Ok(())
}

fn lines(path: &Path) -> Result<Vec<String>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_owned)
        .collect())
}

fn read_verdicts(path: &Path) -> Result<Vec<Replayed>> {
    let parse = |(n, line): (usize, String)| {
        Replayed::parse(&line).map_err(|e| anyhow::anyhow!("{}:{}: {e}", path.display(), n + 1))
    };
    lines(path)?.into_iter().enumerate().map(parse).collect()
}

fn read_runs(path: &Path) -> Result<Vec<Run>> {
    let parse = |(n, line): (usize, String)| match Record::parse(&line) {
        Ok(Record::Run(run)) => Ok(*run),
        Ok(_) => Err(anyhow::anyhow!(
            "{}:{}: not a viper.run/1 record",
            path.display(),
            n + 1
        )),
        Err(e) => Err(e.context(format!("{}:{}", path.display(), n + 1))),
    };
    lines(path)?.into_iter().enumerate().map(parse).collect()
}

/// Whether the timed processes replay `v`: judged `ok`, or asked for its cost and judged
/// `output-mismatch` with its differing dwords counted.
fn to_time(v: &Replayed, cost_of: &[String]) -> bool {
    let cost = differs(v) && select::asked_for_cost(v, cost_of);
    v.variant.starts_with("translate:") && (v.verdict == Verdict::Ok || cost)
}

fn differs(v: &Replayed) -> bool {
    v.verdict == Verdict::OutputMismatch && v.differing_dwords.is_some()
}

/// The changes the timed processes replay, as a variants file.
fn timed_file(verdicts: &[Replayed], cost_of: &[String]) -> String {
    let mut text = "# the variants the untimed pass judged ok, and those asked for their cost \
                    whose output differs\n"
        .to_owned();
    let kept = verdicts.iter().filter(|v| to_time(v, cost_of));
    for changes in kept.filter_map(|v| v.settings.as_deref()) {
        text += changes;
        text.push('\n');
    }
    text
}

/// The changes asked for their cost that the variants file does not list already.
fn beside(cost_of: &[String], found: &[variants::Found]) -> Vec<String> {
    let listed = |changes: &str| found.iter().any(|f| f.settings == changes);
    cost_of.iter().filter(|c| !listed(c)).cloned().collect()
}

/// `--card-times` for the probe where the game's times name the program and the package
/// counts its dispatches or draws in the frame; otherwise none, and why in `notes`.
fn calibration<'a>(
    file: Option<&'a Path>,
    cards: Option<&Value>,
    p: &Package,
    notes: &mut Vec<String>,
) -> Option<&'a Path> {
    let (file, doc) = (file?, cards?);
    let program = p.manifest.program.hash.as_str();
    let programs = doc.pointer("/all/programs").and_then(Value::as_object);
    let named = programs.is_some_and(|all| all.keys().any(|k| k.starts_with(program)));
    let counted = p.manifest.calls_in_frame().is_some();
    let why = match (named, counted) {
        (true, true) => return Some(file),
        (false, _) => "no calibration: the game's card times do not name the program",
        (true, false) => "no calibration: the package does not count its dispatches in the frame",
    };
    notes.push(why.to_owned());
    None
}

fn replay(
    args: &RunArgs,
    probe: &dyn Probe,
    p: &Package,
    work: &Path,
    cards: Option<&Value>,
    done: &mut Done,
) -> Result<Program> {
    ensure!(
        !p.manifest.outputs.is_empty(),
        "the capture has no expected outputs to compare; Autolab cannot qualify variants"
    );
    std::fs::create_dir_all(work).with_context(|| format!("creating {}", work.display()))?;
    let listed = work.join("variants.txt");
    let asked = match variants::of_selected(p, args.allow_widen_all, &args.variants) {
        Ok(v) => {
            variants::write(&v, p, work)?;
            done.variants = v.found.len();
            if v.program != done.program {
                done.notes.push(format!(
                    "the package names program {}, the game knows its console program as {}: the latter is written",
                    done.program, v.program
                ));
                done.program = v.program;
            }
            beside(&args.cost_of, &v.found)
        }
        Err(why) => {
            if !args.variants.is_empty() {
                return Err(why);
            }
            std::fs::write(&listed, format!("# no variants: {why:#}\n"))?;
            done.notes.push(format!("no variants: {why:#}"));
            Vec::new()
        }
    };
    let verdicts_path = work.join("verdicts.jsonl");
    let untimed = Replay {
        package: &p.dir,
        adapter: &args.adapter,
        variants: &listed,
        out: &verdicts_path,
        widen_all: args.allow_widen_all,
        translate: &asked,
        differing: false,
    };
    probe.run(&untimed.verdicts(), &work.join("verdicts.log"))?;
    let verdicts = read_verdicts(&verdicts_path)?;
    let base = (verdicts.iter())
        .find(|v| v.variant == select::BASE)
        .context("no verdict for the base")?;
    let why = base.reason.as_deref().unwrap_or("");
    match base.verdict {
        Verdict::Ok => {}
        Verdict::Refused => bail!("the base is refused: {why}"),
        verdict => {
            bail!("the base is {verdict} ({why}): the capture is not faithful for this program")
        }
    }
    let ok_listed = work.join("timed.txt");
    std::fs::write(&ok_listed, timed_file(&verdicts, &args.cost_of))?;
    let differing = (verdicts.iter()).any(|v| differs(v) && to_time(v, &args.cost_of));
    let card_times = if args.isolated() {
        calibration(args.card_times.as_deref(), cards, p, &mut done.notes)
    } else {
        if args.card_times.is_some() {
            done.notes
                .push("no calibration: restored timings group repeated dispatches".to_owned());
        }
        None
    };
    let mut processes = Vec::new();
    for (n, seed) in args.seeds().into_iter().enumerate() {
        let records = work.join(format!("p{}", n + 1));
        std::fs::create_dir_all(&records)?;
        let out = records.join("verdicts.jsonl");
        let timed = Replay {
            package: &p.dir,
            adapter: &args.adapter,
            variants: &ok_listed,
            out: &out,
            widen_all: args.allow_widen_all,
            translate: &[],
            differing,
        };
        let words = timed.timed(
            seed,
            &records,
            &args.mode,
            args.smoke,
            card_times,
            args.block_limit,
        );
        probe.run(&words, &work.join(format!("p{}.log", n + 1)))?;
        let runs = read_runs(&records.join("records.jsonl"))?;
        let imported: Vec<Record> = runs
            .iter()
            .map(|r| Record::Run(Box::new(r.clone())))
            .collect();
        append_new(&args.out.join("runs.jsonl"), &imported)?;
        processes.push(Process { seed, runs });
    }
    Ok(select::judge(
        &verdicts,
        &processes,
        args.delta(),
        &args.cost_of,
    ))
}

fn package(
    args: &RunArgs,
    probe: &dyn Probe,
    dir: &Path,
    cards: Option<&Value>,
) -> (Done, Option<anyhow::Error>) {
    let name = dir.file_name().map_or_else(
        || "package".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    let mut done = Done {
        name: name.clone(),
        program: String::new(),
        variants: 0,
        notes: Vec::new(),
        outcome: Err(String::new()),
    };
    let work = args.out.join("packages").join(&name);
    let judged = Package::open(dir)
        .map_err(anyhow::Error::msg)
        .and_then(|p| {
            done.program = p.manifest.program.hash.clone();
            replay(args, probe, &p, &work, cards, &mut done)
        });
    match judged {
        Err(stop) if stop.is::<GpuStopped>() => {
            done.outcome = Err(format!("{stop:#}"));
            (done, Some(stop))
        }
        outcome => {
            done.outcome = outcome.map_err(|e| format!("{e:#}"));
            (done, None)
        }
    }
}

fn card_times(path: Option<&Path>) -> Result<Option<Value>> {
    let Some(path) = path else { return Ok(None) };
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let doc =
        serde_json::from_str(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    Ok(Some(doc))
}

/// `viper-lab autolab run`, `viper-probe` run by `probe`.
pub fn run(args: &RunArgs, probe: &dyn Probe) -> Result<Vec<Done>> {
    let mut found = Vec::new();
    packages(&args.captures, &mut found)?;
    ensure!(
        !found.is_empty(),
        "no package under {}",
        args.captures.display()
    );
    let cards = card_times(args.card_times.as_deref())?;
    std::fs::create_dir_all(&args.out)
        .with_context(|| format!("creating {}", args.out.display()))?;
    let mut all = Vec::new();
    for dir in &found {
        println!("{}", dir.display());
        let (done, stop) = package(args, probe, dir, cards.as_ref());
        println!("  {}", page::line(&done));
        all.push(done);
        if let Some(stop) = stop {
            return Err(match page::write(args, &all) {
                Ok(()) => stop,
                Err(why) => stop.context(why),
            });
        }
    }
    page::write(args, &all)?;
    Ok(all)
}
