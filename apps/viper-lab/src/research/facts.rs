//! What the laboratory already knows, read from where its tools keep it: the catalogue
//! (`viper.isa/1`), the translation-validation verdicts (`viper.tv/1`), the synthesis
//! registry (`viper.rule/1`) and its selection, the synthesis problems, the disagreement
//! register, the fuzzer's known areas and properties (read as text, as `verify` reads the
//! test-only layers), the translator's levers, and Autolab's results when given.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct Form {
    pub id: String,
    pub levels: Vec<String>,
    pub smt: Option<String>,
    /// A `vir/table.rs` entry gives its semantics: an independent spec.
    pub table: bool,
    /// Share of the title's static instructions, 0 to 1.
    pub share: f64,
    /// Share of the card's time, 0 to 1, where the census came with card times.
    pub cost_share: Option<f64>,
}

impl Form {
    pub fn holds(&self, level: &str) -> bool {
        self.levels.iter().any(|l| l == level)
    }

    /// What it weighs: its share of the card's time where measured, else of the
    /// instructions.
    pub fn weight(&self) -> f64 {
        self.cost_share.unwrap_or(self.share)
    }

    pub fn opcode(&self) -> &str {
        self.id.split('/').next().unwrap_or(&self.id)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Verdict {
    pub opcode: String,
    pub form: String,
    pub verdict: String,
    pub class: Option<String>,
    /// Of a variant of the translation (a switch set), not the default.
    pub variant: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Problem {
    pub id: String,
    pub family: String,
    /// The console instruction the problem's spec is, when its title names one alone.
    pub opcode: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Question {
    pub id: String,
    pub question: String,
    pub open: bool,
    pub way: String,
    pub protocol: String,
    pub device: String,
    /// The findings it bears on (`N2`, `C2`, `T3`...), as its text names them; the roots of
    /// its sources (`R1`...) left out.
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Area {
    pub text: String,
    pub tag: String,
}

#[derive(Debug, Clone, Default)]
pub struct Property {
    pub name: String,
    pub opcode: String,
}

#[derive(Debug, Clone, Default)]
pub struct Exported {
    pub rule: String,
    pub family: String,
    pub opcodes: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub forms: Vec<Form>,
    pub verdicts: Vec<Verdict>,
    /// The last record of each id of the registry.
    pub rules: Vec<Value>,
    pub problems: Vec<Problem>,
    pub exported: Vec<Exported>,
    pub register: Vec<Question>,
    pub areas: Vec<Area>,
    pub properties: Vec<Property>,
    /// Exact values of the translator's levers other than their defaults: `NAME=VALUE`.
    pub levers: Vec<String>,
    /// Settings Autolab has measured, `NAME=VALUE`.
    pub measured: Vec<String>,
    /// Settings Autolab elected for a program at least.
    pub winners: Vec<String>,
}

impl Facts {
    /// The share of the title an opcode has, over its forms.
    pub fn opcode_weight(&self, opcode: &str) -> f64 {
        self.forms
            .iter()
            .filter(|f| f.opcode() == opcode)
            .map(Form::weight)
            .sum()
    }
}

fn read_json(path: &Path) -> Result<Value> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// The forms of a `catalogue.json` (`viper-lab verify catalog`).
pub fn catalogue(path: &Path) -> Result<Vec<Form>> {
    let doc = read_json(path)?;
    let forms = doc["forms"].as_array().cloned().unwrap_or_default();
    Ok(forms.iter().map(form).collect())
}

fn form(r: &Value) -> Form {
    let usage = &r["usage"];
    Form {
        id: text(&r["id"]),
        levels: r["levels"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|l| text(&l["level"]))
            .collect(),
        smt: r["layers"]["smt"]["verdict"].as_str().map(str::to_owned),
        table: r["layers"]["vir_table"].is_object(),
        share: usage["share_pct"].as_f64().unwrap_or(0.0) / 100.0,
        cost_share: usage["cost_share_pct"].as_f64().map(|p| p / 100.0),
    }
}

/// The records of a `viper.tv/1` file, of the default translation and of variants.
pub fn verdicts(path: &Path) -> Result<Vec<Verdict>> {
    let doc = read_json(path)?;
    let records = doc["verdicts"].as_array().cloned().unwrap_or_default();
    Ok(records
        .iter()
        .map(|r| Verdict {
            opcode: text(&r["opcode"]),
            form: text(&r["form"]),
            verdict: text(&r["verdict"]),
            class: r["class"].as_str().map(str::to_owned),
            variant: !r["settings"].is_null(),
        })
        .collect())
}

/// The last record of each id of a registry, in first-seen order.
pub fn registry(path: &Path) -> Result<Vec<Value>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut order: Vec<String> = Vec::new();
    let mut last: BTreeMap<String, Value> = BTreeMap::new();
    for line in text.lines() {
        let Ok(r) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let id = text_of(&r, "id");
        if !last.contains_key(&id) {
            order.push(id.clone());
        }
        last.insert(id, r);
    }
    Ok(order
        .into_iter()
        .filter_map(|id| last.remove(&id))
        .collect())
}

pub fn text_of(r: &Value, field: &str) -> String {
    text(&r[field])
}

/// The opcode a problem's title names first, when it is one instruction (not a sequence).
pub fn problem_opcode(title: &str, family: &str) -> Option<String> {
    if family == "sequence" {
        return None;
    }
    let first = title.split([',', ':', ' ']).next()?;
    (first.starts_with("v_") || first.starts_with("s_")).then(|| first.to_owned())
}

pub fn problems() -> Vec<Problem> {
    viper_synth::problems::set("all")
        .into_iter()
        .map(|p| Problem {
            opcode: problem_opcode(&p.title, &p.family),
            id: p.id,
            family: p.family,
        })
        .collect()
}

pub fn exported() -> Vec<Exported> {
    larp_shader::emit::SYNTH_RULES
        .iter()
        .map(|r| Exported {
            rule: r.id.to_owned(),
            family: r.family.to_owned(),
            opcodes: r.opcodes.iter().map(|o| (*o).to_owned()).collect(),
        })
        .collect()
}

/// The finding tags a text names: a capital letter and a digit standing alone (`N2`, `C4`).
pub fn tags(text: &str) -> Vec<String> {
    let mut found: Vec<String> = text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| {
            let b = w.as_bytes();
            b.len() == 2 && b[0].is_ascii_uppercase() && b[1].is_ascii_digit()
        })
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    found
}

/// `key = "value"` of a TOML table (`""` for the top level), the first one.
fn toml_value(text: &str, table: &str, key: &str) -> String {
    let mut current = "";
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            current = line.trim_matches(|c| c == '[' || c == ']');
            continue;
        }
        if current != table {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            return v.trim().trim_matches('"').replace("\\\"", "\"");
        }
    }
    String::new()
}

/// The questions of the disagreement register (`docs/viper/nuit/desaccords/*.toml`), the
/// roots file aside.
pub fn register(dir: &Path) -> Result<Vec<Question>> {
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml"))
        .collect();
    paths.sort();
    let mut out = Vec::new();
    for path in paths {
        let text = std::fs::read_to_string(&path)?;
        let id = toml_value(&text, "", "id");
        let question = toml_value(&text, "", "question");
        if question.is_empty() {
            continue;
        }
        let mut named = tags(&format!("{id} {text}"));
        named.retain(|t| !t.starts_with('R'));
        out.push(Question {
            tags: named,
            open: toml_value(&text, "", "etat") == "ouverte",
            way: toml_value(&text, "test_materiel", "voie"),
            protocol: toml_value(&text, "test_materiel", "protocole"),
            device: toml_value(&text, "test_materiel", "appareil"),
            id,
            question,
        });
    }
    Ok(out)
}

/// The known areas of the fuzzer's judge that name a finding (`const X: &str = "... (O1)"`).
pub fn areas(fuzz_rs: &str) -> Vec<Area> {
    fuzz_rs
        .lines()
        .filter(|l| l.starts_with("const ") && l.contains(": &str = \""))
        .filter_map(|l| {
            let text = l.split_once("= \"")?.1.trim_end_matches("\";").to_owned();
            let inner = text.rsplit_once('(')?.1.strip_suffix(')')?;
            let tag = tags(inner).into_iter().next().filter(|t| t == inner)?;
            Some(Area { text, tag })
        })
        .collect()
}

fn quoted_after(chunk: &str, marker: &str) -> Option<String> {
    let rest = chunk.split_once(marker)?.1;
    Some(rest.split_once('"')?.0.to_owned())
}

/// The properties `difftest/properties.rs` sends to the solver.
pub fn properties(properties_rs: &str) -> Vec<Property> {
    properties_rs
        .split("Property {")
        .skip(1)
        .filter_map(|chunk| {
            Some(Property {
                name: quoted_after(chunk, "name: \"")?,
                opcode: quoted_after(chunk, "form: form(\"")?,
            })
        })
        .collect()
}

/// `NAME=VALUE` for every exact value of a lever but its default.
pub fn levers() -> Vec<String> {
    use crate::tune::space::{Role, SWITCHES};
    SWITCHES
        .iter()
        .filter(|s| s.role == Role::Lever)
        .flat_map(|s| {
            s.values
                .iter()
                .skip(1)
                .filter(|v| v.exact)
                .map(move |v| format!("{}={}", s.name, v.text))
        })
        .collect()
}

fn settings(v: &Value) -> Vec<String> {
    v["settings"]
        .as_str()
        .unwrap_or_default()
        .split([' ', ','])
        .filter(|s| s.contains('='))
        .map(str::to_owned)
        .collect()
}

fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v.dedup();
    v
}

/// The settings of every variant an `autolab.json` judged, and of its winners, `NAME=VALUE`.
pub fn measured(autolab_json: &Path) -> Result<(Vec<String>, Vec<String>)> {
    let doc = read_json(autolab_json)?;
    let judged = doc["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|p| {
            p["replay"]["variants"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .flat_map(|v| settings(&v))
        .collect();
    let winners = doc["winners"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(settings)
        .collect();
    Ok((sorted(judged), sorted(winners)))
}
