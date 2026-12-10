//! Other tools' outputs as `viper.run/1` records.
//!
//! Criterion: each `new/benchmark.json` and the `new/sample.json` beside
//! it, one run of `cpu.<group>` (parameters `function` and `value`), its
//! samples the time of each sample divided by its iterations, in ns.
//!
//! The bench scripts (`scripts/bench`): each run folder holding `run.json`
//! and `play.log`, read as `viper-lab cardtimes` reads a log. A run for
//! each number of the five-second reports kept, and for each program and
//! each work of the card's times; the side (A, B) is the variant, the label
//! the plan and the run number its round, so the sides pair by round. A
//! run during which pipelines were still being made is refused.
//!
//! `viper-lab cardtimes`' `cardtimes.json`: each log a run, its numbers as
//! the file keeps them, summaries without samples.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail, ensure};
use clap::{Args, Subcommand};
use serde_json::Value;
use viper_record::schema::{Metric, digest};
use viper_record::store::append_new;
use viper_record::{
    Bench, BenchRef, Better, Host, Kind, PlanRef, Provenance, Record, Run, Status, Summary, Variant,
};

use super::pairs;
use crate::cardtimes::{BETWEEN, FRAME, Samples, scan};

#[derive(Subcommand)]
pub enum Source {
    /// Criterion's results: `target/criterion`, or any folder above `new/`.
    Criterion {
        dir: PathBuf,
        /// The variant's name.
        #[arg(long, default_value = "base")]
        variant: String,
        #[command(flatten)]
        context: Context,
    },
    /// The run folders of `Run-Bench.ps1` (`<A|B>-<n>` with `run.json` and
    /// `play.log`), or a folder above them. The side is the variant.
    Bench {
        dir: PathBuf,
        /// Draws a frame from which a report counts (menus have fewer).
        #[arg(long, default_value_t = 2000)]
        min_draws: u32,
        /// Pipelines being made during the reports kept above which the run
        /// is refused.
        #[arg(long, default_value_t = 0)]
        max_being_made: u64,
        #[command(flatten)]
        context: Context,
    },
    /// `cardtimes.json` of `viper-lab cardtimes`: each log a run.
    Cardtimes {
        file: PathBuf,
        #[arg(long, default_value = "base")]
        variant: String,
        #[command(flatten)]
        context: Context,
    },
}

#[derive(Args)]
pub struct Context {
    /// The store (a `.jsonl` file) to append the records to; records it
    /// holds already are not written again.
    #[arg(long)]
    out: PathBuf,
    /// The commit of the binary that ran.
    #[arg(long)]
    commit: Option<String>,
    /// The binary was built from a tree with changes.
    #[arg(long)]
    dirty: bool,
    /// The bench version: raise it whenever the measured work changes.
    #[arg(long, default_value_t = 1)]
    bench_version: u32,
    /// A field of the host, `KEY=VALUE`, once each: os, os_build, arch,
    /// cpu, cores, threads, memory_bytes, gpu, driver.
    #[arg(long = "host", value_name = "KEY=VALUE")]
    host: Vec<String>,
    /// Do not detect this machine: the results were made on another one.
    #[arg(long)]
    no_host_detect: bool,
    /// A tool and its version, `KEY=VALUE` (rustc, dxc, rga, amdxc).
    #[arg(long = "toolchain", value_name = "KEY=VALUE")]
    toolchain: Vec<String>,
    /// A condition of the measurement, `KEY=VALUE`: cache=warm|cold,
    /// pipelines=settled|backlog, power, clocks, settings split histories.
    #[arg(long = "condition", value_name = "KEY=VALUE")]
    conditions: Vec<String>,
    /// A parameter of every bench instance, `KEY=VALUE` (a scene, a route).
    #[arg(long = "param", value_name = "KEY=VALUE")]
    params: Vec<String>,
}

/// What every record of one import shares.
struct Template {
    host: Host,
    toolchain: BTreeMap<String, String>,
    conditions: BTreeMap<String, Value>,
    params: BTreeMap<String, Value>,
    commit: Option<String>,
    dirty: bool,
    version: u32,
}

impl Context {
    fn template(&self) -> Result<Template> {
        let mut host = if self.no_host_detect {
            Host::default()
        } else {
            Host::detect()
        };
        for (key, value) in pairs(&self.host)? {
            host.set(&key, &value)?;
        }
        let values = |items: &[String]| -> Result<BTreeMap<String, Value>> {
            Ok(pairs(items)?
                .into_iter()
                .map(|(k, v)| (k, Value::from(v)))
                .collect())
        };
        Ok(Template {
            host,
            toolchain: pairs(&self.toolchain)?,
            conditions: values(&self.conditions)?,
            params: values(&self.params)?,
            commit: self.commit.clone(),
            dirty: self.dirty,
            version: self.bench_version,
        })
    }
}

impl Template {
    /// A run of no bench yet, made by `tool` from `source`.
    fn base(&self, tool: &str, source: String) -> Run {
        Run {
            run_id: String::new(),
            plan: None,
            bench: BenchRef {
                id: String::new(),
                version: self.version,
                params: self.params.clone(),
            },
            variant: Variant {
                name: "base".to_owned(),
                settings: BTreeMap::new(),
            },
            provenance: Provenance {
                commit: self.commit.clone(),
                dirty: self.commit.as_ref().map(|_| self.dirty),
                tool: tool.to_owned(),
                source: Some(source),
                ..Provenance::default()
            },
            host: self.host.clone(),
            toolchain: self.toolchain.clone(),
            conditions: self.conditions.clone(),
            status: Status::Ok,
            reason: None,
            unit: String::new(),
            samples: Vec::new(),
            counters: BTreeMap::new(),
            summary: None,
        }
    }
}

/// The run of `bench` from `base`: its summary, refused when pipelines
/// were being made, sealed.
fn finish(base: &Run, bench: &str, unit: &str, samples: Vec<f64>) -> Record {
    let mut run = base.clone();
    run.bench.id = bench.to_owned();
    run.unit = unit.to_owned();
    run.summary = run.summary.or_else(|| Summary::of(&samples));
    run.samples = samples;
    if run.conditions.get("pipelines") == Some(&Value::from("backlog")) && run.status == Status::Ok
    {
        run.status = Status::Refused;
        run.reason = Some("pipelines were being made during the measurement".to_owned());
    }
    Record::Run(Box::new(run.sealed()))
}

/// A file's place under the import's root and its digest.
fn source(root: &Path, file: &Path, text: &str) -> String {
    let place = file.strip_prefix(root).unwrap_or(file);
    format!("{} blake3:{}", place.display(), digest(text))
}

fn read_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

fn parse(path: &Path, text: &str) -> Result<Value> {
    serde_json::from_str(text).with_context(|| format!("{} is not JSON", path.display()))
}

/// The folders under `dir` (and `dir` itself) that hold `file`, in path order.
fn folders_with(dir: &Path, file: &str, found: &mut Vec<PathBuf>) -> Result<()> {
    if dir.join(file).is_file() {
        found.push(dir.to_owned());
    }
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.is_dir())
        .collect();
    entries.sort();
    for entry in entries {
        folders_with(&entry, file, found)?;
    }
    Ok(())
}

fn criterion(dir: &Path, variant: &str, template: &Template) -> Result<Vec<Record>> {
    let mut found = Vec::new();
    folders_with(dir, "sample.json", &mut found)?;
    found.retain(|folder| folder.ends_with("new") && folder.join("benchmark.json").is_file());
    ensure!(
        !found.is_empty(),
        "no new/benchmark.json and new/sample.json under {}",
        dir.display()
    );
    found
        .iter()
        .map(|folder| criterion_run(dir, folder, variant, template))
        .collect()
}

fn numbers(value: &Value) -> Option<Vec<f64>> {
    value.as_array()?.iter().map(Value::as_f64).collect()
}

fn criterion_run(root: &Path, new: &Path, variant: &str, template: &Template) -> Result<Record> {
    let (benchmark_path, sample_path) = (new.join("benchmark.json"), new.join("sample.json"));
    let benchmark = parse(&benchmark_path, &read_text(&benchmark_path)?)?;
    let text = read_text(&sample_path)?;
    let sample = parse(&sample_path, &text)?;
    let (Some(iters), Some(times)) = (numbers(&sample["iters"]), numbers(&sample["times"])) else {
        bail!("{}: no iters and times", sample_path.display());
    };
    ensure!(
        !iters.is_empty() && iters.len() == times.len() && iters.iter().all(|i| *i > 0.0),
        "{}: iters and times do not match",
        sample_path.display()
    );
    let group = benchmark["group_id"]
        .as_str()
        .with_context(|| format!("{}: no group_id", benchmark_path.display()))?;
    let mut base = template.base("criterion", source(root, &sample_path, &text));
    base.variant.name = variant.to_owned();
    for (field, param) in [("function_id", "function"), ("value_str", "value")] {
        if let Some(value) = benchmark[field].as_str() {
            base.bench
                .params
                .insert(param.to_owned(), Value::from(value));
        }
    }
    base.counters
        .insert("iterations".to_owned(), iters.iter().sum());
    if let Some(throughput) = benchmark["throughput"].as_object() {
        for (kind, amount) in throughput {
            let name = format!("throughput_{}", kind.to_lowercase());
            base.counters.extend(amount.as_f64().map(|n| (name, n)));
        }
    }
    let samples = times.iter().zip(&iters).map(|(t, i)| t / i).collect();
    Ok(finish(&base, &format!("cpu.{group}"), "ns", samples))
}

/// The numbers `cardtimes` reads in a report, as bench ids: its name, the
/// id, the unit and which way is better.
pub(super) const GAME: [(&str, &str, &str, Better); 12] = [
    ("fps", "game.fps", "fps", Better::Higher),
    ("ms/frame", "game.frame_ms", "ms", Better::Lower),
    ("ms preparing", "game.preparing_ms", "ms", Better::Lower),
    ("copies ms", "game.copies_ms", "ms", Better::Lower),
    ("copies MB", "game.copies_mb", "MB", Better::Lower),
    ("draws/frame", "game.draws", "draws", Better::Lower),
    (
        "present median ms",
        "game.present_median_ms",
        "ms",
        Better::Lower,
    ),
    ("present p95 ms", "game.present_p95_ms", "ms", Better::Lower),
    ("present p99 ms", "game.present_p99_ms", "ms", Better::Lower),
    (
        "present longest ms",
        "game.present_longest_ms",
        "ms",
        Better::Lower,
    ),
    (
        "card graphics queue ms",
        "game.card.graphics_ms",
        "ms",
        Better::Lower,
    ),
    (
        "card compute queue ms",
        "game.card.compute_ms",
        "ms",
        Better::Lower,
    ),
];
pub const PROGRAM: &str = "game.card.program";
pub const ZONE: &str = "game.card.zone";
/// The time between a queue's lists: idle, outside the queues' sums, its
/// parts nested in the whole; no component of the frame's work.
pub const GAP: &str = "game.card.between_lists";
/// In-game numbers are noisy: δ of 3 % (`recherche-mesure.md`, 8.5).
const GAME_THRESHOLD_PCT: f64 = 3.0;

/// The definitions of the game's bench ids.
fn game_benches(version: u32) -> Vec<Record> {
    let program = (
        "the card's time a frame of a program",
        PROGRAM,
        "ms",
        Better::Lower,
    );
    let zone = (
        "the card's time a frame of the layer's own work",
        ZONE,
        "ms",
        Better::Lower,
    );
    let gap = (
        "the time a frame between a queue's lists",
        GAP,
        "ms",
        Better::Lower,
    );
    GAME.iter()
        .chain([&program, &zone, &gap])
        .map(|(name, id, unit, better)| {
            Record::Bench(Bench {
                id: (*id).to_owned(),
                version,
                description: format!("{name}, a five-second report of play.log"),
                kind: Kind::Game,
                metric: Metric {
                    name: (*name).to_owned(),
                    unit: (*unit).to_owned(),
                    better: *better,
                    mode: None,
                },
                ops_per_iteration: 1.0,
                params: BTreeMap::new(),
                protocol: None,
                threshold_pct: GAME_THRESHOLD_PCT,
                floor: None,
                asm_hash: None,
            })
        })
        .collect()
}

/// Numbers by name: their samples, or the summary a file kept of them.
type Rows = Vec<(String, Vec<f64>, Option<Summary>)>;

/// The game's runs of one launch, keyed by program and by work where they
/// are the card's.
fn game_runs(base: &Run, metrics: Rows, programs: Rows, zones: Rows) -> Vec<Record> {
    let mut records = Vec::new();
    for (name, samples, summary) in metrics {
        let Some((_, id, unit, _)) = GAME.iter().find(|(known, ..)| *known == name) else {
            continue;
        };
        let mut run = base.clone();
        run.summary = summary;
        records.push(finish(&run, id, unit, samples));
    }
    for (bench, key, rows) in [(PROGRAM, "program", programs), (ZONE, "zone", zones)] {
        for (name, samples, summary) in rows {
            let bench = if name.starts_with(BETWEEN) {
                GAP
            } else {
                bench
            };
            let mut run = base.clone();
            run.bench.params.insert(key.to_owned(), Value::from(name));
            run.summary = summary;
            records.push(finish(&run, bench, "ms", samples));
        }
    }
    records
}

/// `host.rs`: the pipelines being made, on the frame line.
const MADE: &str = "without a host pipeline ({} being made)";

/// The pipelines being made at each report kept.
fn being_made(log: &str, min_draws: u32) -> Vec<f64> {
    log.lines()
        .filter(|line| scan(line, FRAME).is_some_and(|frame| frame[8] >= f64::from(min_draws)))
        .filter_map(|line| Some(scan(line, MADE)?[0]))
        .collect()
}

fn bench(
    dir: &Path,
    min_draws: u32,
    max_being_made: u64,
    template: &Template,
) -> Result<Vec<Record>> {
    let mut found = Vec::new();
    folders_with(dir, "run.json", &mut found)?;
    ensure!(!found.is_empty(), "no run.json under {}", dir.display());
    let mut records = game_benches(template.version);
    for folder in &found {
        records.extend(bench_run(dir, folder, min_draws, max_being_made, template)?);
    }
    Ok(records)
}

fn bench_run(
    root: &Path,
    folder: &Path,
    min_draws: u32,
    max_being_made: u64,
    template: &Template,
) -> Result<Vec<Record>> {
    let (meta_path, log_path) = (folder.join("run.json"), folder.join("play.log"));
    let meta = parse(&meta_path, &read_text(&meta_path)?)?;
    let log = read_text(&log_path)?;
    let side = meta["side"]
        .as_str()
        .with_context(|| format!("{}: no side", meta_path.display()))?;
    let mut base = template.base("Run-Bench.ps1", source(root, &log_path, &log));
    base.variant = Variant {
        name: side.to_owned(),
        settings: BTreeMap::from([
            ("env".to_owned(), meta["env"].clone()),
            ("package".to_owned(), meta["package"].clone()),
        ]),
    };
    base.plan = Some(PlanRef {
        id: meta["label"].as_str().unwrap_or("bench").to_owned(),
        seed: meta["seed"].as_u64(),
        position: meta["position"].as_u64().map(|n| n as usize),
        round: meta["run"].as_u64().map(|n| n as usize),
    });
    base.provenance.binary = meta["larpSha256"].as_str().map(str::to_owned);
    base.provenance.started = meta["started"].as_str().map(str::to_owned);
    base.provenance.duration_s = meta["seconds"].as_f64();
    let made = being_made(&log, min_draws);
    let most = made.iter().copied().fold(0.0, f64::max);
    let settled = if most > max_being_made as f64 {
        "backlog"
    } else {
        "settled"
    };
    base.conditions
        .entry("pipelines".to_owned())
        .or_insert(Value::from(settled));
    base.conditions
        .insert("pipelines_being_made_max".to_owned(), Value::from(most));
    base.conditions
        .insert("min_draws".to_owned(), Value::from(min_draws));
    let samples = Samples::read(&log, min_draws.into());
    if samples.kept == 0 {
        let mut failed = base.clone();
        failed.status = Status::Failed;
        failed.reason = Some(format!("no report with {min_draws} draws a frame or more"));
        return Ok(vec![finish(&failed, "game.frame_ms", "ms", Vec::new())]);
    }
    let rows = |map: BTreeMap<String, Vec<f64>>| -> Rows {
        map.into_iter().map(|(k, v)| (k, v, None)).collect()
    };
    let metrics = samples
        .metrics
        .iter()
        .map(|(name, values)| ((*name).to_owned(), values.clone()))
        .collect();
    Ok(game_runs(
        &base,
        rows(metrics),
        rows(samples.programs),
        rows(samples.zones),
    ))
}

/// The run folders of `Run-Bench.ps1` under `dir` (and `dir` itself), in path order.
pub(crate) fn run_folders(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    folders_with(dir, "run.json", &mut found)?;
    Ok(found)
}

/// The runs of one run folder as `results import bench` makes them, without host,
/// toolchain or condition: refused when pipelines were being made.
pub(crate) fn bench_runs(folder: &Path, min_draws: u32) -> Result<Vec<Run>> {
    let template = Template {
        host: Host::default(),
        toolchain: BTreeMap::new(),
        conditions: BTreeMap::new(),
        params: BTreeMap::new(),
        commit: None,
        dirty: false,
        version: 1,
    };
    let records = bench_run(folder, folder, min_draws, 0, &template)?;
    let runs = records.into_iter().filter_map(|r| match r {
        Record::Run(run) => Some(*run),
        _ => None,
    });
    Ok(runs.collect())
}

/// A `cardtimes.json` summary: samples, median, mean, p5, p95.
fn imported_summary(stats: &Value) -> Option<Summary> {
    let n = stats["samples"].as_u64()? as usize;
    (n > 0)
        .then(|| Summary {
            n,
            median: stats["median"].as_f64().unwrap_or(f64::NAN),
            min: None,
            mean: stats["mean"].as_f64(),
            mad: None,
            p5: stats["p5"].as_f64(),
            p95: stats["p95"].as_f64(),
            ci95_median: None,
            lag1: None,
        })
        .filter(|s| s.median.is_finite())
}

fn cardtimes(file: &Path, variant: &str, template: &Template) -> Result<Vec<Record>> {
    let text = read_text(file)?;
    let doc = parse(file, &text)?;
    ensure!(
        doc["kind"] == "cardtimes",
        "{} is not a cardtimes.json",
        file.display()
    );
    let logs = doc["logs"].as_array().context("no logs")?;
    let root = file.parent().unwrap_or(Path::new(""));
    let mut records = game_benches(template.version);
    for (n, log) in logs.iter().enumerate() {
        let mut base = template.base(
            "viper-lab cardtimes",
            format!("{} log {}", source(root, file, &text), n + 1),
        );
        base.variant.name = variant.to_owned();
        if let Some(min_draws) = doc["min_draws"].as_u64() {
            base.conditions
                .insert("min_draws".to_owned(), Value::from(min_draws));
        }
        let rows = |key: &str| -> Rows {
            log[key]
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(name, stats)| {
                    Some((name.clone(), Vec::new(), Some(imported_summary(stats)?)))
                })
                .collect()
        };
        records.extend(game_runs(
            &base,
            rows("metrics"),
            rows("programs"),
            rows("zones"),
        ));
    }
    Ok(records)
}

impl Source {
    fn context(&self) -> &Context {
        match self {
            Source::Criterion { context, .. }
            | Source::Bench { context, .. }
            | Source::Cardtimes { context, .. } => context,
        }
    }
}

/// The records of an import, bench definitions first.
pub(super) fn records(source: &Source) -> Result<Vec<Record>> {
    let template = source.context().template()?;
    match source {
        Source::Criterion { dir, variant, .. } => criterion(dir, variant, &template),
        Source::Bench {
            dir,
            min_draws,
            max_being_made,
            ..
        } => bench(dir, *min_draws, *max_being_made, &template),
        Source::Cardtimes { file, variant, .. } => cardtimes(file, variant, &template),
    }
}

pub fn run(source: Source) -> Result<()> {
    let records = records(&source)?;
    let runs: Vec<&Run> = records
        .iter()
        .filter_map(|r| match r {
            Record::Run(run) => Some(run.as_ref()),
            _ => None,
        })
        .collect();
    let refused = runs.iter().filter(|r| r.status != Status::Ok).count();
    let out = &source.context().out;
    let new = append_new(out, &records)?;
    println!(
        "{} runs ({refused} not ok), {new} records new in {}",
        runs.len(),
        out.display()
    );
    Ok(())
}
