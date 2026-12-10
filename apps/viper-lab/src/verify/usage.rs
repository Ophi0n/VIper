//! The title's use of each form, from `viper-lab console --opcodes` (`opcodes.json`):
//! occurrences by encoding class and opcode, each program counted once. A row's `sdwa`,
//! `dpp16` and `dpp8` (where the census gives them) are the occurrences in those
//! extensions, the rest the plain encoding's. With `--per-program` the census also gives
//! each program's counts; with a `cardtimes.json` beside, a form's cost is the card time
//! of each program shared out by its instructions.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::forms::{Extension, FormDef};

#[derive(Debug, Clone, Deserialize)]
pub struct Row {
    pub class: String,
    pub opcode: u32,
    pub count: u64,
    #[serde(default)]
    pub sdwa: u64,
    #[serde(default)]
    pub dpp16: u64,
    #[serde(default)]
    pub dpp8: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProgramCounts {
    pub instructions: u64,
    /// `[class, opcode, count]`.
    pub opcodes: Vec<(String, u32, u64)>,
}

#[derive(Debug, Clone, Deserialize)]
struct Doc {
    kind: String,
    /// Where the counts come from, when they were taken from elsewhere.
    #[serde(default)]
    source: Option<String>,
    instructions: u64,
    #[serde(default)]
    programs: Option<u64>,
    opcodes: Vec<Row>,
    #[serde(default)]
    per_program: Option<BTreeMap<String, ProgramCounts>>,
}

#[derive(Debug, Clone)]
pub struct Usage {
    pub file: String,
    pub source: Option<String>,
    pub instructions: u64,
    pub programs: Option<u64>,
    pub rows: Vec<Row>,
    /// Milliseconds of card time by (class, opcode), and their sum over every program.
    pub cost: Option<(HashMap<(String, u32), f64>, f64)>,
}

pub fn read(path: &Path, cardtimes: Option<&Path>) -> Result<Usage> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let doc: Doc = serde_json::from_str(&text)
        .with_context(|| format!("{} is no opcodes.json", path.display()))?;
    if doc.kind != "opcodes" {
        bail!("{} is of kind {}, not opcodes", path.display(), doc.kind);
    }
    let cost = match cardtimes {
        None => None,
        Some(times) => {
            let per = doc.per_program.as_ref().with_context(|| {
                format!(
                    "{} has no per-program counts: run `viper-lab console --opcodes --per-program`",
                    path.display()
                )
            })?;
            Some(cost(per, &read_times(times)?))
        }
    };
    Ok(Usage {
        file: path.display().to_string(),
        source: doc.source,
        instructions: doc.instructions,
        programs: doc.programs,
        rows: doc.opcodes,
        cost,
    })
}

/// Each program's median card time in a `viper-lab cardtimes` JSON, by key.
fn read_times(path: &Path) -> Result<HashMap<String, f64>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&text)?;
    let programs = doc["all"]["programs"]
        .as_object()
        .with_context(|| format!("{} has no all.programs", path.display()))?;
    Ok(programs
        .iter()
        .filter_map(|(k, v)| Some((k.clone(), v["median"].as_f64()?)))
        .collect())
}

fn cost(
    per: &BTreeMap<String, ProgramCounts>,
    times: &HashMap<String, f64>,
) -> (HashMap<(String, u32), f64>, f64) {
    let mut by = HashMap::new();
    let mut total = 0.0;
    for (key, p) in per {
        let Some(&ms) = times.get(key) else { continue };
        total += ms;
        for (class, opcode, n) in &p.opcodes {
            *by.entry((class.clone(), *opcode)).or_insert(0.0) +=
                ms * *n as f64 / p.instructions.max(1) as f64;
        }
    }
    (by, total)
}

pub fn class(f: &FormDef) -> String {
    format!("{:?}", f.form.encoding()).to_uppercase()
}

impl Usage {
    fn row(&self, f: &FormDef) -> Option<&Row> {
        let class = class(f);
        self.rows
            .iter()
            .find(|r| r.class == class && r.opcode == f.opcode)
    }

    /// The occurrences of `f`: its row's, less those of the extensions for a plain form.
    pub fn count(&self, f: &FormDef) -> u64 {
        let Some(r) = self.row(f) else { return 0 };
        match f.form.extension() {
            Some(Extension::Sdwa) => r.sdwa,
            Some(Extension::Dpp16) => r.dpp16,
            Some(Extension::Dpp8) => r.dpp8,
            None => r.count.saturating_sub(r.sdwa + r.dpp16 + r.dpp8),
        }
    }

    pub fn share(&self, f: &FormDef) -> f64 {
        100.0 * self.count(f) as f64 / self.instructions.max(1) as f64
    }

    /// `f`'s share of the card time, in percent, where the census and the times allow.
    pub fn cost_share(&self, f: &FormDef) -> Option<f64> {
        let (by, total) = self.cost.as_ref()?;
        let ms = by.get(&(class(f), f.opcode)).copied().unwrap_or(0.0);
        let part = match self.row(f) {
            Some(r) if r.count > 0 => self.count(f) as f64 / r.count as f64,
            _ => 1.0,
        };
        Some(100.0 * ms * part / total.max(f64::MIN_POSITIVE))
    }

    /// Whether the census distinguishes the SDWA and DPP forms.
    pub fn has_extensions(&self) -> bool {
        self.rows.iter().any(|r| r.sdwa + r.dpp16 + r.dpp8 > 0)
    }
}
