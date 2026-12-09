//! The records of `docs/viper/lab/architecture.md`, "Formats (schéma 1)":
//! JSON, one object a line, a `schema` field that a reader checks before
//! anything else. A schema it does not know is refused, never guessed;
//! fields it does not know inside a known schema are ignored, so that a
//! field can be added without a new schema.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::host::{Host, fingerprint};
use crate::rank::Test;
use crate::ratio::{Better, Interval, Verdict};
use crate::stats;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "schema")]
pub enum Record {
    #[serde(rename = "viper.bench/1")]
    Bench(Bench),
    #[serde(rename = "viper.run/1")]
    Run(Box<Run>),
    #[serde(rename = "viper.comparison/1")]
    Comparison(Box<Comparison>),
    #[serde(rename = "viper.plan/1")]
    Plan(Box<Plan>),
    #[serde(rename = "viper.task/1")]
    Task(TaskDone),
}

impl Record {
    pub fn parse(text: &str) -> Result<Record> {
        serde_json::from_str(text).context("not a record of a known schema")
    }

    /// One line of JSON, without its end of line.
    pub fn line(&self) -> String {
        serde_json::to_string(self).expect("a record is always JSON")
    }
}

/// The first 16 hexadecimal digits of the BLAKE3 hash of `text`.
pub fn digest(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..16].to_owned()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Cpu,
    Gpu,
    Offline,
    Game,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Latency,
    Throughput,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metric {
    pub name: String,
    pub unit: String,
    pub better: Better,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Protocol {
    pub warmup_s: f64,
    pub processes: u32,
    pub samples_per_process: u32,
    pub order: String,
}

fn one() -> f64 {
    1.0
}

fn two_pct() -> f64 {
    2.0
}

/// `viper.bench/1`: what a benchmark measures. `version` changes whenever
/// the measured work does; two versions are never merged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bench {
    pub id: String,
    pub version: u32,
    #[serde(default)]
    pub description: String,
    pub kind: Kind,
    pub metric: Metric,
    #[serde(default = "one")]
    pub ops_per_iteration: f64,
    #[serde(default)]
    pub params: BTreeMap<String, Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<Protocol>,
    /// The practical threshold δ, in percent.
    #[serde(default = "two_pct")]
    pub threshold_pct: f64,
    /// Below this, a result is suspect.
    #[serde(default)]
    pub floor: Option<f64>,
    #[serde(default)]
    pub asm_hash: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BenchRef {
    pub id: String,
    pub version: u32,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
}

impl BenchRef {
    /// `id@version` and the parameters, `key=value` in key order: the name
    /// of a bench instance.
    pub fn instance(&self) -> String {
        let mut name = format!("{}@{}", self.id, self.version);
        for (key, value) in &self.params {
            let value = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            name.push_str(&format!(" {key}={value}"));
        }
        name
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Variant {
    pub name: String,
    #[serde(default)]
    pub settings: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanRef {
    pub id: String,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub position: Option<usize>,
    #[serde(default)]
    pub round: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    #[serde(default)]
    pub commit: Option<String>,
    #[serde(default)]
    pub dirty: Option<bool>,
    /// A hash of the binary that ran.
    #[serde(default)]
    pub binary: Option<String>,
    pub tool: String,
    #[serde(default)]
    pub tool_version: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    /// UTC, RFC 3339.
    #[serde(default)]
    pub started: Option<String>,
    #[serde(default)]
    pub duration_s: Option<f64>,
    /// The file a record was imported from and its hash.
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Failed,
    Refused,
    Skipped,
    Timeout,
    Invalidated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub n: usize,
    pub median: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mad: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p5: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p95: Option<f64>,
    /// By ranks, for more than five samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ci95_median: Option<[f64; 2]>,
    /// Lag-1 autocorrelation, for three samples or more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lag1: Option<f64>,
}

impl Summary {
    pub fn of(samples: &[f64]) -> Option<Summary> {
        if samples.is_empty() {
            return None;
        }
        let finite = |v: f64| v.is_finite().then_some(v);
        Some(Summary {
            n: samples.len(),
            median: stats::median(samples),
            min: samples.iter().copied().reduce(f64::min),
            mean: Some(stats::mean(samples)),
            mad: Some(stats::mad(samples)),
            p5: Some(stats::quantile(samples, 0.05)),
            p95: Some(stats::quantile(samples, 0.95)),
            ci95_median: stats::median_ci(samples, 0.95),
            lag1: (samples.len() >= 3)
                .then(|| stats::autocorrelation(samples, 1))
                .and_then(finite),
        })
    }
}

/// `viper.run/1`: one bench instance, one variant, one process (or one
/// launch of the game).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<PlanRef>,
    pub bench: BenchRef,
    pub variant: Variant,
    pub provenance: Provenance,
    pub host: Host,
    #[serde(default)]
    pub toolchain: BTreeMap<String, String>,
    #[serde(default)]
    pub conditions: BTreeMap<String, Value>,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub unit: String,
    #[serde(default)]
    pub samples: Vec<f64>,
    #[serde(default)]
    pub counters: BTreeMap<String, f64>,
    #[serde(default)]
    pub summary: Option<Summary>,
}

impl Run {
    /// The run with its `run_id`: the digest of everything else.
    pub fn sealed(mut self) -> Run {
        self.run_id.clear();
        self.run_id = digest(&Record::Run(Box::new(self.clone())).line());
        self
    }

    pub fn fingerprint(&self) -> String {
        fingerprint(&self.host, &self.toolchain, &self.conditions)
    }

    /// What stands for the run in a comparison or a history: its median.
    pub fn location(&self) -> Option<f64> {
        self.summary
            .as_ref()
            .map(|s| s.median)
            .or_else(|| (!self.samples.is_empty()).then(|| stats::median(&self.samples)))
    }

    /// Its samples, or its median alone when only a summary was kept.
    pub fn values(&self) -> Vec<f64> {
        if self.samples.is_empty() {
            return self.location().into_iter().collect();
        }
        self.samples.clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Design {
    Paired,
    Unpaired,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Side {
    pub label: String,
    pub runs: Vec<String>,
    pub median: f64,
}

/// `viper.comparison/1`: a reference and a candidate of one bench instance
/// in one environment, B/A with its interval, the test and the verdict
/// against the practical threshold δ.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub comparison_id: String,
    pub bench: BenchRef,
    pub fingerprint: String,
    pub unit: String,
    pub better: Better,
    /// `variant` or `commit`.
    pub by: String,
    pub reference: Side,
    pub candidate: Side,
    pub design: Design,
    pub ratio: Interval,
    pub test: Test,
    /// Hodges-Lehmann, candidate minus reference, in `unit`.
    #[serde(default)]
    pub shift: Option<f64>,
    pub threshold_pct: f64,
    pub verdict: Verdict,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub seed: u64,
}

impl Comparison {
    pub fn sealed(mut self) -> Comparison {
        self.comparison_id.clear();
        self.comparison_id = digest(&Record::Comparison(Box::new(self.clone())).line());
        self
    }
}

/// One task of a plan: a bench instance and a variant, in a round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub position: usize,
    pub round: usize,
    pub bench: BenchRef,
    pub variant: String,
}

/// `viper.plan/1`: an experiment, its tasks in the order to run them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub id: String,
    pub seed: u64,
    pub kind: Kind,
    pub rounds: usize,
    pub instances: Vec<BenchRef>,
    pub variants: Vec<Variant>,
    pub tasks: Vec<Task>,
}

/// `viper.task/1`: a line of a plan's journal, written when a task ends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskDone {
    pub plan: String,
    pub position: usize,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
