//! Translation-validation verdicts by instruction form, `viper.tv/1`: written by the SMT
//! tests (`vir/smt_*.rs`) into a file the catalogue reads, or, without one, derived here
//! from what `vir/smt_tests.rs` asserts today.
//!
//! A file is a JSON array of records, an object `{"schema": "viper.tv/1", "verdicts":
//! [...]}`, or one record a line. A record:
//!
//! - `schema`: `"viper.tv/1"`;
//! - `opcode`: the decoder's name (`"v_mac_legacy_f32"`), or the opcode number in
//!   `encoding`;
//! - `encoding`: the decoder's encoding class (`"VOP2"`, `"VOP3"`, `"SOP2"`...);
//! - `form`: the catalogue's form (`"VOP2"`, `"VOP3"`, `"VOP3B"`, `"VOP2_SDWA"`...);
//! - `verdict`: `proved`, `refuted`, `unknown`, `out_of_domain` or `host_freedom` (refuted
//!   only through a choice the host is free to make);
//! - `assumptions`: strings, each a condition the verdict holds under (MODE, the host
//!   profile, the reference taken);
//! - `counterexample` (optional): any JSON value, inputs and both sides' results;
//! - `source`: the test that decided it, `path::test`;
//! - `mode`, `profile` (optional): the names the tests give them;
//! - `settings` (optional): the translator's switches the form was translated with
//!   (`LARP_FMA_FORM=exact`); a record with settings is a variant's, kept apart from the
//!   verdict of the default translation ([`verdict`], [`variants`]).

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::forms::{Form, FormDef};
use super::sources::{self, SMT_TESTS};

pub const SCHEMA: &str = "viper.tv/1";
pub const VERDICTS: [&str; 5] = [
    "proved",
    "refuted",
    "unknown",
    "out_of_domain",
    "host_freedom",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub schema: String,
    pub opcode: Value,
    pub encoding: String,
    pub form: String,
    pub verdict: String,
    #[serde(default)]
    pub assumptions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterexample: Option<Value>,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<String>,
}

impl Record {
    /// Whether the record is of form `f`, whose name the decoder gives as `decoded`.
    pub fn of(&self, f: &FormDef, decoded: Option<&str>) -> bool {
        if self.form != f.form.id() {
            return false;
        }
        match &self.opcode {
            Value::String(name) => *name == f.name() || Some(name.as_str()) == decoded,
            Value::Number(n) => {
                n.as_u64() == Some(f.opcode.into())
                    && self
                        .encoding
                        .eq_ignore_ascii_case(&format!("{:?}", f.form.encoding()))
            }
            _ => false,
        }
    }
}

/// The verdicts committed beside the catalogue, `docs/viper/nuit/tv/verdicts.json`.
pub const COMMITTED: &str = "docs/viper/nuit/tv/verdicts.json";

/// The records of the committed verdicts ([`COMMITTED`]).
pub fn committed() -> Result<Vec<Record>> {
    parse(
        include_str!("../../../../docs/viper/nuit/tv/verdicts.json"),
        Path::new(COMMITTED),
    )
}

/// The records of the file at `path`.
pub fn read(path: &Path) -> Result<Vec<Record>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    parse(&text, path)
}

fn parse(text: &str, path: &Path) -> Result<Vec<Record>> {
    let records: Vec<Record> = match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(all)) => all
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<_, _>>()?,
        Ok(doc @ Value::Object(_)) if doc.get("verdicts").is_some() => {
            serde_json::from_value(doc["verdicts"].clone())?
        }
        Ok(one @ Value::Object(_)) => vec![serde_json::from_value(one)?],
        _ => text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(serde_json::from_str)
            .collect::<Result<_, _>>()?,
    };
    for r in &records {
        if r.schema != SCHEMA {
            bail!(
                "{}: a record of schema {} where {SCHEMA} is read",
                path.display(),
                r.schema
            );
        }
        if !VERDICTS.contains(&r.verdict.as_str()) {
            bail!(
                "{}: verdict `{}` is none of {VERDICTS:?}",
                path.display(),
                r.verdict
            );
        }
    }
    Ok(records)
}

const TEST: &str = "crates/larp-shader/vir/smt_tests.rs::every_lane_entry_is_validated";

/// Readings other than the table's that `vir/smt_tests.rs` refutes the lowering against:
/// the decoder's opcode, the case its assertion names (looked for, so that a test gone is
/// no evidence), what is refuted.
const OTHER_READINGS: [(&str, &str, &str); 1] = [(
    "v_mac_legacy_f32",
    "mac_legacy_case(true)",
    "reference: RDNA 2 (GFX10.3) reads the opcode as the fused v_fmac_legacy_f32 (the specification, LLVM, ACO); the lowering's formula (smt_fp.rs mac_legacy_case, written from lower.rs, the same for every encoding of the opcode) rounds the product first",
)];

/// What `vir/smt_tests.rs` asserts of the form `f` the decoder names `decoded`.
pub fn derived(f: &FormDef, decoded: &str) -> Vec<Record> {
    let mut all: Vec<Record> = lane_entry(f, decoded).into_iter().collect();
    all.extend(other_reading(f, decoded));
    all
}

fn other_reading(f: &FormDef, decoded: &str) -> Option<Record> {
    let &(_, case, what) = OTHER_READINGS.iter().find(|r| r.0 == decoded)?;
    let line = SMT_TESTS
        .text
        .lines()
        .position(|l| l.contains(case) && l.contains("Refuted"))?;
    Some(Record {
        schema: SCHEMA.to_owned(),
        opcode: Value::String(decoded.to_owned()),
        encoding: format!("{:?}", f.form.encoding()).to_uppercase(),
        form: f.form.id().to_owned(),
        verdict: "refuted".to_owned(),
        assumptions: vec![
            what.to_owned(),
            "MODE and host profile: each pair the test decides".to_owned(),
        ],
        counterexample: None,
        source: format!("crates/larp-shader/vir/smt_tests.rs:{} ({case})", line + 1),
        mode: None,
        profile: None,
        settings: None,
    })
}

/// What `every_lane_entry_is_validated` asserts: every entry of `vir/table.rs` built by
/// `lane`, written as `name v8, v1, v2, v3` (`vir/enc.rs`: a VOP2 or VOP1 opcode in its
/// own encoding, a VOP3-only one in VOP3), is proved under denormals kept, but the ones
/// its `REFUTED` lists (refuted through the host's freedom only) and its `REFUSED` (not
/// translated alone).
fn lane_entry(f: &FormDef, decoded: &str) -> Option<Record> {
    let own = match f.form {
        Form::Vop1 | Form::Vop2 => true,
        Form::Vop3 => f.opcode >= 0x140 && !(0x180..0x200).contains(&f.opcode),
        _ => false,
    };
    if !own || !sources::table_entry(decoded)?.lane {
        return None;
    }
    if !SMT_TESTS.text.contains("const REFUTED") {
        return None;
    }
    let listed = |name| {
        sources::const_names(&SMT_TESTS, name)
            .iter()
            .any(|n| n == decoded)
    };
    let (verdict, why) = if listed("REFUTED") {
        (
            "host_freedom",
            Some(
                "refuted through the host's freedom only: FMad fused or not, a float out of an integer's range converted as the host likes",
            ),
        )
    } else if listed("REFUSED") {
        (
            "out_of_domain",
            Some("not translated alone: it reads VCC, which nothing before it writes"),
        )
    } else {
        ("proved", None)
    };
    let mut assumptions = vec![
        "MODE: round to nearest even, denormals kept (Mode::SPEC)".to_owned(),
        "host: D3D, denormals preserved (Profile::d3d(Denormals::Preserve))".to_owned(),
        format!("reference: the entry of vir/table.rs for {decoded}"),
    ];
    assumptions.extend(why.map(str::to_owned));
    Some(Record {
        schema: SCHEMA.to_owned(),
        opcode: Value::String(decoded.to_owned()),
        encoding: format!("{:?}", f.form.encoding()).to_uppercase(),
        form: f.form.id().to_owned(),
        verdict: verdict.to_owned(),
        assumptions,
        counterexample: None,
        source: TEST.to_owned(),
        mode: Some("KEPT".to_owned()),
        profile: None,
        settings: None,
    })
}

/// One verdict of the default translation's records: a refutation wins, then a refutation
/// through the host's freedom, then proofs only; otherwise unknown or out of domain.
pub fn verdict(records: &[&Record]) -> Option<String> {
    let default: Vec<&Record> = records.iter().copied().filter(|r| r.settings.is_none()).collect();
    combined(&default)
}

/// [`verdict`] of each variant's records, by its settings.
pub fn variants(records: &[&Record]) -> std::collections::BTreeMap<String, String> {
    let mut by: std::collections::BTreeMap<String, Vec<&Record>> = std::collections::BTreeMap::new();
    for r in records {
        if let Some(s) = &r.settings {
            by.entry(s.clone()).or_default().push(r);
        }
    }
    by.into_iter().filter_map(|(s, rs)| combined(&rs).map(|v| (s, v))).collect()
}

fn combined(records: &[&Record]) -> Option<String> {
    let has = |v: &str| records.iter().any(|r| r.verdict == v);
    let order = ["refuted", "host_freedom", "unknown", "out_of_domain"];
    let first = order.iter().find(|v| has(v)).map(|v| (*v).to_owned());
    first.or_else(|| has("proved").then(|| "proved".to_owned()))
}
