//! The tuner's records, and nothing else of the tuner reads or writes them: each
//! evaluation a `viper.run/1` of `viper-record`, the keys the tuner finds it by in one
//! more field, `tune`, which other readers of the store ignore (a known schema's unknown
//! fields are ignored); the game's runs and comparisons; the plans' files.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use viper_record::{BenchRef, Comparison, Host, Plan, Provenance, Record, Run, Variant};

use super::eval::{Fidelity, Outcome};

pub const TOOL: &str = "viper-lab tune";

/// The bench of each fidelity; L3's is the one `results import bench` writes.
pub fn bench_id(fidelity: Fidelity) -> &'static str {
    match fidelity {
        Fidelity::L0 => "offline.shader.translate",
        Fidelity::L1 => "offline.shader.dxil",
        Fidelity::L2 => "offline.shader.isa",
        Fidelity::L3 => "game.card.program",
    }
}

/// What the tuner finds a record by.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keys {
    pub key: String,
    pub fidelity: String,
    /// The program (`<hash>.<stage>`), or at L2 the DXIL's hash.
    pub subject: String,
    /// The point's `emit::Options::digest`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dxil: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isa: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub run: Run,
    pub keys: Keys,
}

/// What the records of one tuner run share.
#[derive(Debug, Clone)]
pub struct Common {
    pub host: Host,
    pub toolchain: BTreeMap<String, String>,
}

/// One evaluation to record.
pub struct Made<'a> {
    pub key: String,
    pub fidelity: Fidelity,
    pub subject: &'a str,
    pub label: &'a str,
    pub env: &'a [(String, String)],
    pub options: Option<&'a str>,
    pub toolchain: BTreeMap<String, String>,
    pub conditions: BTreeMap<String, String>,
    pub outcome: &'a Outcome,
}

impl Entry {
    pub fn new(common: &Common, made: Made) -> Entry {
        let subject = match made.fidelity {
            Fidelity::L2 => "dxil",
            _ => "program",
        };
        let mut settings: BTreeMap<String, Value> = made
            .env
            .iter()
            .map(|(k, v)| (k.clone(), Value::from(v.as_str())))
            .collect();
        if let Some(digest) = made.options {
            settings.insert(
                "options".to_owned(),
                Value::from(&digest[..digest.len().min(16)]),
            );
        }
        let mut toolchain = common.toolchain.clone();
        toolchain.extend(made.toolchain);
        let outcome = made.outcome;
        let run = Run {
            run_id: String::new(),
            plan: None,
            bench: BenchRef {
                id: bench_id(made.fidelity).to_owned(),
                version: 1,
                params: BTreeMap::from([(subject.to_owned(), Value::from(made.subject))]),
            },
            variant: Variant {
                name: made.label.to_owned(),
                settings,
            },
            provenance: Provenance {
                tool: TOOL.to_owned(),
                tool_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
                duration_s: Some(outcome.seconds),
                ..Provenance::default()
            },
            host: common.host.clone(),
            toolchain,
            conditions: made
                .conditions
                .into_iter()
                .map(|(k, v)| (k, Value::from(v)))
                .collect(),
            status: outcome.status,
            reason: outcome.reason.clone(),
            unit: "count".to_owned(),
            samples: Vec::new(),
            counters: outcome.counters.clone(),
            summary: None,
        };
        Entry {
            run: run.sealed(),
            keys: Keys {
                key: made.key,
                fidelity: made.fidelity.name().to_owned(),
                subject: made.subject.to_owned(),
                options: made.options.map(str::to_owned),
                dxil: outcome.dxil.clone(),
                isa: outcome.isa.clone(),
                shape: outcome.shape.clone(),
            },
        }
    }

    pub fn fidelity(&self) -> Option<Fidelity> {
        Fidelity::parse(&self.keys.fidelity)
    }

    pub fn outcome(&self) -> Outcome {
        Outcome {
            status: self.run.status,
            reason: self.run.reason.clone(),
            dxil: self.keys.dxil.clone(),
            isa: self.keys.isa.clone(),
            shape: self.keys.shape.clone(),
            counters: self.run.counters.clone(),
            seconds: self.run.provenance.duration_s.unwrap_or(0.0),
        }
    }

    pub fn toolchain(&self, name: &str) -> Option<&str> {
        self.run.toolchain.get(name).map(String::as_str)
    }

    /// One line of JSON, without its end of line.
    pub fn line(&self) -> String {
        let mut value = serde_json::to_value(Record::Run(Box::new(self.run.clone())))
            .expect("a record is always JSON");
        value["tune"] = serde_json::to_value(&self.keys).expect("keys are always JSON");
        value.to_string()
    }

    /// The record of a line; `None` for a line that is no tuner's record.
    pub fn parse(line: &str) -> Option<Result<Entry>> {
        let mut value: Value = serde_json::from_str(line).ok()?;
        let keys = value.as_object_mut()?.remove("tune")?;
        let read = || -> Result<Entry> {
            let keys: Keys = serde_json::from_value(keys).context("the tune field")?;
            match serde_json::from_value::<Record>(value).context("not a viper.run/1")? {
                Record::Run(run) => Ok(Entry { run: *run, keys }),
                _ => anyhow::bail!("not a viper.run/1"),
            }
        };
        Some(read())
    }
}

/// The game's runs `results import bench` wrote, as the tuner keeps them.
pub const GAME: &str = "game.jsonl";
/// The game's comparisons the tuner made of them.
pub const COMPARISONS: &str = "comparisons.jsonl";

/// The game's comparisons by program and candidate point.
pub type Games = HashMap<(String, String), Comparison>;

pub fn read_runs(path: &Path) -> Result<Vec<Run>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(viper_record::store::read(&[path.to_owned()])?.runs)
}

/// The comparisons of `dir`, by program and candidate point.
pub fn comparisons(dir: &Path) -> Result<Games> {
    let path = dir.join(COMPARISONS);
    if !path.exists() {
        return Ok(Games::new());
    }
    let loaded = viper_record::store::read(&[path])?;
    let program = |c: &Comparison| c.bench.params.get("program")?.as_str().map(str::to_owned);
    Ok(loaded
        .comparisons
        .into_iter()
        .filter_map(|c| Some(((program(&c)?, c.candidate.label.clone()), c)))
        .collect())
}

/// A plan file, as `results plan` writes one.
pub fn write_plan(path: &Path, plan: &Plan) -> Result<()> {
    let record = Record::Plan(Box::new(plan.clone()));
    std::fs::write(path, serde_json::to_string_pretty(&record)? + "\n")?;
    Ok(())
}

pub fn read_plan(path: &Path) -> Result<Plan> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    match Record::parse(&text)? {
        Record::Plan(plan) => Ok(*plan),
        _ => anyhow::bail!("{} is not a viper.plan/1", path.display()),
    }
}
