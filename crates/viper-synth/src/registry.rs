//! The rule registry: JSON Lines, schema `viper.rule/1`, one record a line, appended only
//! (a record that changes is written again; the last line of an id wins, the old ones stay
//! readable). And the cache of verification results, keyed by rule id, model and the
//! version of the semantics, so that a change of the semantics invalidates it.
//!
//! A record is what a generator of translator rules needs (the family to switch on, the
//! source and target in the text of `expr.rs`, the precondition, the models it is proved
//! under) and what a reader needs to trust it (assumptions, every verdict with solver and
//! time, the counterexamples met, the search that made it).

use std::collections::HashMap;
use std::io::Write as _;
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::cost::Cost;
use crate::enumerate::Grammar;
use crate::expr::{Var, parse, vars};
use crate::synth::{Check, Outcome, Problem, Settings};
use crate::ty::Ty;

pub const SCHEMA: &str = "viper.rule/1";

/// The version of the semantics: a digest of the files that state it.
pub fn semantics() -> &'static str {
    static V: OnceLock<String> = OnceLock::new();
    V.get_or_init(|| {
        let mut h = blake3::Hasher::new();
        for text in [
            include_str!("op.rs"),
            include_str!("eval.rs"),
            include_str!("encode.rs"),
            include_str!("verify.rs"),
            include_str!("smt.rs"),
        ] {
            h.update(text.as_bytes());
        }
        h.finalize().to_hex()[..12].to_string()
    })
}

/// `text` over `vars` with the variables renamed `v0`, `v1`... in declaration order.
fn normal(vars_text: &str, text: &str) -> String {
    let v = vars(vars_text);
    let renamed: Vec<Var> = v
        .iter()
        .enumerate()
        .map(|(k, x)| Var::new(&format!("v{k}"), x.ty))
        .collect();
    parse(text, &v)
        .map(|e| e.show(&renamed))
        .unwrap_or_else(|_| text.to_string())
}

/// The id of a rule: a digest of its normal source, target, precondition and types.
pub fn rule_id(vars_text: &str, source: &str, target: &str, pre: Option<&str>) -> String {
    let types: Vec<&str> = vars(vars_text).iter().map(|v| v.ty.name()).collect();
    let key = format!(
        "{}\n{}\n{}\n{}",
        types.join(" "),
        normal(vars_text, source),
        normal(vars_text, target),
        pre.map(|p| normal(vars_text, p)).unwrap_or_default()
    );
    format!("r-{}", &blake3::hash(key.as_bytes()).to_hex()[..16])
}

/// `id` within the models a problem states: the console's MODE and the host environments a
/// rule is proved under are part of what it says.
fn scoped(id: &str, p: &Problem) -> String {
    let envs: Vec<String> = p.target_envs.iter().map(|e| e.name()).collect();
    let key = format!("{id}\n{}\n{}", p.spec_env.name(), envs.join("; "));
    format!("r-{}", &blake3::hash(key.as_bytes()).to_hex()[..16])
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assumptions {
    pub console: Vec<String>,
    pub spec_env: String,
    pub target_envs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Met {
    pub candidate: String,
    pub values: Vec<(String, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provenance {
    pub engine: String,
    pub semantics: String,
    pub date: String,
    pub settings: Settings,
    pub grammar: Grammar,
    pub max_size: usize,
    pub complete_size: usize,
    pub timed_out: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub schema: String,
    pub id: String,
    /// `rule` (a form found), `baseline` (the translator's form, verified), `negative`
    /// (nothing cheaper found within the stated bound).
    pub kind: String,
    pub family: String,
    pub problem: String,
    pub name: String,
    /// `proved` (under every target environment), `refuted`, `unknown`, `vacuous`,
    /// `negative`.
    pub status: String,
    pub vars: Vec<Var>,
    pub result: Ty,
    pub source: String,
    pub target: Option<String>,
    pub pre: Option<String>,
    pub domain: String,
    pub assumptions: Assumptions,
    pub solver: String,
    pub verification: Vec<Check>,
    pub counterexamples: Vec<Met>,
    pub cost: Option<Cost>,
    pub note: String,
    pub provenance: Provenance,
}

impl Rule {
    /// What makes two records of an id the same, timings and dates aside.
    fn substance(&self) -> String {
        let verdicts: Vec<String> = self
            .verification
            .iter()
            .map(|c| format!("{}={}", c.model, c.verdict))
            .collect();
        format!(
            "{}|{}|{}|{}|{}",
            self.kind,
            self.status,
            verdicts.join(","),
            self.note,
            self.provenance.semantics
        )
    }
}

/// Today's date (UTC), `YYYY-MM-DD`.
pub fn today() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

/// The records an outcome makes: each form found, each baseline, and a negative result
/// where nothing beat the baseline.
pub fn records(p: &Problem, o: &Outcome, s: &Settings, solver: &str) -> Vec<Rule> {
    let v = p.vars();
    let result = p.spec().ty(&v);
    let provenance = Provenance {
        engine: format!("viper-synth {}", env!("CARGO_PKG_VERSION")),
        semantics: semantics().to_string(),
        date: today(),
        settings: *s,
        grammar: p.grammar.clone(),
        max_size: p.max_size,
        complete_size: o.stats.complete_size,
        timed_out: o.stats.timed_out,
    };
    let assumptions = Assumptions {
        console: p.assumptions.clone(),
        spec_env: p.spec_env.name(),
        target_envs: p.target_envs.iter().map(|e| e.name()).collect(),
    };
    let domain = match &p.pre {
        Some(pre) => format!("inputs where {pre} holds"),
        None => "every input".into(),
    };
    let met: Vec<Met> = o
        .refuted
        .iter()
        .map(|(c, values)| Met {
            candidate: c.clone(),
            values: values.clone(),
        })
        .collect();
    let record = |kind: &str,
                  name: String,
                  status: String,
                  target: Option<String>,
                  checks: Vec<Check>,
                  cost: Option<Cost>,
                  note: String| Rule {
        schema: SCHEMA.into(),
        id: match &target {
            Some(t) => rule_id(&p.vars, &p.spec, t, p.pre.as_deref()),
            None => rule_id(
                &p.vars,
                &p.spec,
                &format!("negative {} {}", p.max_size, p.grammar.ops.join(",")),
                p.pre.as_deref(),
            ),
        },
        kind: kind.into(),
        family: p.family.clone(),
        problem: p.id.clone(),
        name,
        status,
        vars: v.clone(),
        result,
        source: p.spec.clone(),
        target,
        pre: p.pre.clone(),
        domain: domain.clone(),
        assumptions: assumptions.clone(),
        solver: solver.into(),
        verification: checks,
        counterexamples: if kind == "rule" || kind == "negative" {
            met.clone()
        } else {
            Vec::new()
        },
        cost,
        note,
        provenance: provenance.clone(),
    };
    if o.precondition == "vacuous" || o.precondition.starts_with("unknown") {
        let note = format!("the precondition is {}: no rule", o.precondition);
        let mut r = record(
            "negative",
            format!("{}: precondition", p.title),
            o.precondition.clone(),
            None,
            Vec::new(),
            None,
            note,
        );
        r.id = scoped(&r.id, p);
        return vec![r];
    }
    let n = p.target_envs.len();
    let status = |checks: &[Check]| -> String {
        let targets = &checks[..n.min(checks.len())];
        if targets.len() == n && targets.iter().all(Check::proved) {
            return "proved".into();
        }
        targets
            .iter()
            .find(|c| !c.proved())
            .map_or("unknown".into(), |c| c.verdict.clone())
    };
    let mut out: Vec<Rule> = Vec::new();
    let translator = |expr: &str| {
        o.baselines
            .iter()
            .find(|(_, b)| b.expr == expr)
            .map(|(name, _)| name.clone())
    };
    for (i, f) in o.found.iter().enumerate() {
        let note = translator(&f.expr).map_or(String::new(), |name| {
            format!("found again: the translator's form `{name}`")
        });
        out.push(record(
            "rule",
            format!("{} #{}", p.title, i + 1),
            status(&f.checks),
            Some(f.expr.clone()),
            f.checks.clone(),
            Some(f.cost),
            note,
        ));
    }
    for (name, b) in o
        .baselines
        .iter()
        .filter(|(_, b)| !o.found.iter().any(|f| f.expr == b.expr))
    {
        out.push(record(
            "baseline",
            format!("{}: {name}", p.title),
            status(&b.checks),
            Some(b.expr.clone()),
            b.checks.clone(),
            Some(b.cost),
            format!("the translator's form `{name}`"),
        ));
    }
    for (i, c) in o.conditional.iter().enumerate() {
        let mut r = record(
            "rule",
            format!("{} under a precondition #{}", p.title, i + 1),
            status(&c.checks),
            Some(c.target.clone()),
            c.checks.clone(),
            parse(&c.target, &v).ok().map(|e| crate::cost::cost(&e, &v)),
            format!(
                "precondition inferred from the fact vocabulary, the weakest found ({} questions)",
                c.tried
            ),
        );
        r.id = rule_id(&p.vars, &p.spec, &c.target, Some(&c.pre));
        r.domain = format!("inputs where {} holds", c.pre);
        r.pre = Some(c.pre.clone());
        out.push(r);
    }
    for target in &o.unsaved {
        let mut r = record(
            "negative",
            format!("{}: no precondition for {target}", p.title),
            "negative".into(),
            None,
            Vec::new(),
            None,
            format!(
                "`{target}` is wrong in general and no precondition of the fact vocabulary was proved for it (refuted, or z3 undecided)"
            ),
        );
        r.id = rule_id(
            &p.vars,
            &p.spec,
            &format!("unsaved {target}"),
            p.pre.as_deref(),
        );
        out.push(r);
    }
    if matches!(o.verdict.as_str(), "none" | "equal") {
        let reach = if o.stats.timed_out || o.stats.bank_full {
            "within the budget"
        } else {
            "exhaustively"
        };
        let note = format!(
            "nothing with a cheaper estimated ISA than the baseline found {reach} up to size {} ({} candidates, {} ms)",
            o.stats.complete_size, o.stats.candidates, o.stats.elapsed_ms
        );
        out.push(record(
            "negative",
            format!("{}: nothing cheaper", p.title),
            "negative".into(),
            None,
            Vec::new(),
            None,
            note,
        ));
    }
    for r in &mut out {
        r.id = scoped(&r.id, p);
    }
    out
}

/// The registry file: every record, then the last one of each id.
pub fn load(path: &Path) -> Result<Vec<Rule>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).with_context(|| format!("a record of {}", path.display())))
        .collect()
}

pub fn latest(all: &[Rule]) -> Vec<Rule> {
    let mut by_id: HashMap<&str, &Rule> = HashMap::new();
    let mut order: Vec<&str> = Vec::new();
    for r in all {
        if by_id.insert(&r.id, r).is_none() {
            order.push(&r.id);
        }
    }
    order.into_iter().map(|id| by_id[id].clone()).collect()
}

/// Appends the records that are new or changed; how many.
pub fn append(path: &Path, records: &[Rule]) -> Result<usize> {
    let known = latest(&load(path)?);
    let same: HashMap<&str, String> = known
        .iter()
        .map(|r| (r.id.as_str(), r.substance()))
        .collect();
    let fresh: Vec<&Rule> = records
        .iter()
        .filter(|r| same.get(r.id.as_str()) != Some(&r.substance()))
        .collect();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    for r in &fresh {
        writeln!(file, "{}", serde_json::to_string(r)?)?;
    }
    Ok(fresh.len())
}

/// The cache of verifications, keeping only the entries of this semantics.
pub fn load_cache(path: &Path) -> Result<HashMap<String, Check>> {
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let all: HashMap<String, Check> = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    Ok(all
        .into_iter()
        .filter(|(k, _)| k.ends_with(semantics()))
        .collect())
}

pub fn save_cache(path: &Path, cache: &HashMap<String, Check>) -> Result<()> {
    let sorted: std::collections::BTreeMap<&String, &Check> = cache.iter().collect();
    std::fs::write(path, serde_json::to_string_pretty(&sorted)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_ignore_variable_names_and_follow_the_rule() {
        let a = rule_id("x:i32", "(and x (sub x 1:i32))", "x", None);
        assert_eq!(a, rule_id("y:i32", "(and y (sub y 1:i32))", "y", None));
        assert_ne!(
            a,
            rule_id(
                "x:i32",
                "(and x (sub x 1:i32))",
                "x",
                Some("(icmp.ult x 3:i32)")
            )
        );
        assert_ne!(a, rule_id("x:i16", "(and x (sub x 1:i16))", "x", None));
        assert!(a.starts_with("r-") && a.len() == 18);
    }

    #[test]
    fn the_date_is_a_calendar_date() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.as_str() >= "2026-01-01", "{d}");
    }
}
