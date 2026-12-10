//! The opportunity finder: typed work items from what the laboratory knows (`facts.rs`), by
//! fixed rules, no guess. A form without an independent spec is never given one: it becomes
//! a "needs a spec" item for a person. A refutation the verdicts class as a question of the
//! specification or of MODE is not the translator's to fix: it goes to the register and its
//! probes, not to synthesis.

use std::collections::{BTreeMap, BTreeSet};

use super::facts::{Facts, Form, text_of};
use super::item::{Action, Item, Kind};

/// The first seed of the fuzzer's `spec` generator, and the seeds its documented campaigns
/// judged from it: the loop explores beyond.
pub const SPEC_FIRST: u64 = 0x3_0000_0000;
pub const SPEC_DONE: u64 = 20_000;
pub const GATE_SEEDS: u64 = 4000;
pub const EXPLORE_SEEDS: u64 = 4000;
/// A share of the title from which a form is hot.
pub const HOT: f64 = 0.001;
pub const PER_PROBLEM_S: u64 = 120;
pub const SMT_MS: u64 = 10_000;
/// The weight of an item whose reach in the title is not known.
pub const UNKNOWN_REACH: f64 = 0.01;

/// The encodings of arithmetic and logic, where a cheaper exact form may be synthesised.
const ALU: [&str; 5] = ["VOP", "SOP1", "SOP2", "SOPC", "SOPK"];

const REFUTED: &str = "refute_par_contre_exemple";
const UNVERIFIED: &str = "implemente_non_verifie";
const UNDETERMINED: &str = "indetermine";

fn synth(problems: Vec<String>, per_problem_s: u64, smt_ms: u64) -> Action {
    Action::Synth {
        problems,
        per_problem_s,
        smt_ms,
    }
}

fn codex(step: &str) -> Action {
    Action::Codex {
        step: step.to_owned(),
    }
}

fn encoding(form: &Form) -> String {
    form.id.split('/').nth(1).unwrap_or_default().to_owned()
}

/// The classes the verdicts of the default translation give a form.
fn classes<'a>(facts: &'a Facts, form: &Form) -> Vec<&'a str> {
    let (opcode, enc) = (form.opcode(), encoding(form));
    facts
        .verdicts
        .iter()
        .filter(|v| !v.variant && v.opcode == opcode && v.form == enc)
        .filter_map(|v| v.class.as_deref())
        .collect()
}

fn question_named(facts: &Facts, tag: &str) -> bool {
    facts
        .register
        .iter()
        .any(|q| q.tags.iter().any(|t| t == tag))
}

fn problems_of(facts: &Facts, opcode: &str) -> Vec<String> {
    facts
        .problems
        .iter()
        .filter(|p| p.opcode.as_deref() == Some(opcode))
        .map(|p| p.id.clone())
        .collect()
}

/// A refuted form: synthesis where a problem states its spec, a person where none does, the
/// register where the refutation is a question of the spec or of MODE.
fn refuted(facts: &Facts) -> Vec<Item> {
    let mut out = Vec::new();
    for form in facts.forms.iter().filter(|f| f.holds(REFUTED)) {
        let classes = classes(facts, form);
        let questions: Vec<&str> = classes
            .iter()
            .copied()
            .filter(|c| c.contains("spec question") || c.contains("MODE question"))
            .collect();
        if !questions.is_empty() {
            let findings = questions.iter().flat_map(|c| super::facts::tags(c));
            for tag in findings.filter(|t| !t.starts_with('P')) {
                if !question_named(facts, &tag) {
                    out.push(
                        Item::new(
                            Kind::NeedsQuestion,
                            "verdict",
                            &tag,
                            form.weight(),
                            Action::Human,
                        )
                        .because(format!(
                            "{} refuted as {tag}, which no register question names",
                            form.id
                        )),
                    );
                }
            }
            continue;
        }
        let opcode = form.opcode();
        let problems = problems_of(facts, opcode);
        let why = format!(
            "{} refuted by a counterexample ({})",
            form.id,
            classes.join("; ")
        );
        if !form.table {
            out.push(
                Item::new(
                    Kind::NeedsSpec,
                    &encoding(form),
                    &form.id,
                    form.weight(),
                    Action::Human,
                )
                .because(why),
            );
        } else if problems.is_empty() {
            out.push(
                Item::new(
                    Kind::NeedsProblem,
                    &encoding(form),
                    opcode,
                    form.weight(),
                    Action::Human,
                )
                .because(why),
            );
        } else {
            let family = family_of(facts, &problems[0]);
            out.push(
                Item::new(
                    Kind::SynthExact,
                    &family,
                    opcode,
                    form.weight(),
                    synth(problems, PER_PROBLEM_S, SMT_MS),
                )
                .because(why),
            );
        }
    }
    out
}

fn family_of(facts: &Facts, problem: &str) -> String {
    facts
        .problems
        .iter()
        .find(|p| p.id == problem)
        .map_or("synth".to_owned(), |p| p.family.clone())
}

/// Hot forms with a synthesis problem whose last search ran out of time (search further)
/// or left a verification unknown (decide it with more time); hot forms with a spec and no
/// problem (a person writes one).
fn hot(facts: &Facts) -> Vec<Item> {
    let mut by_problem: BTreeMap<String, Vec<&serde_json::Value>> = BTreeMap::new();
    for r in &facts.rules {
        by_problem.entry(text_of(r, "problem")).or_default().push(r);
    }
    let mut out = Vec::new();
    for p in &facts.problems {
        let Some(opcode) = &p.opcode else { continue };
        let weight = facts.opcode_weight(opcode);
        let records = by_problem.get(&p.id).map_or(&[][..], Vec::as_slice);
        if weight < HOT || records.is_empty() {
            continue;
        }
        if records
            .iter()
            .any(|r| r["provenance"]["timed_out"].as_bool() == Some(true))
        {
            out.push(
                Item::new(
                    Kind::SynthCheaper,
                    &p.family,
                    &p.id,
                    weight,
                    synth(vec![p.id.clone()], 2 * PER_PROBLEM_S, SMT_MS),
                )
                .because(format!(
                    "{opcode} is {:.3} % of the title; the last search of {} ran out of time",
                    100.0 * weight,
                    p.id
                )),
            );
        }
        if records.iter().any(|r| text_of(r, "status") == "unknown") {
            out.push(
                Item::new(
                    Kind::SynthDecide,
                    &p.family,
                    &p.id,
                    weight,
                    synth(vec![p.id.clone()], PER_PROBLEM_S, 4 * SMT_MS),
                )
                .because(format!(
                    "z3 left a verification of {} unknown at {} ms",
                    p.id, SMT_MS
                )),
            );
        }
    }
    let covered: BTreeSet<&str> = facts
        .problems
        .iter()
        .filter_map(|p| p.opcode.as_deref())
        .collect();
    let mut opcodes: BTreeMap<&str, f64> = BTreeMap::new();
    let alu = |f: &&Form| ALU.iter().any(|e| encoding(f).starts_with(e));
    for f in facts
        .forms
        .iter()
        .filter(alu)
        .filter(|f| f.table && !covered.contains(f.opcode()))
    {
        *opcodes.entry(f.opcode()).or_default() += f.weight();
    }
    for (opcode, weight) in opcodes.into_iter().filter(|(_, w)| *w >= 5.0 * HOT) {
        out.push(
            Item::new(Kind::NeedsProblem, "hot", opcode, weight, Action::Human).because(format!(
                "{opcode} is {:.3} % of the title and no synthesis problem states it",
                100.0 * weight
            )),
        );
    }
    out
}

/// Forms the title uses that nothing verifies: without a spec, a person writes one; with
/// one and no verdict, the validation is run over them.
fn unverified(facts: &Facts) -> Vec<Item> {
    let mut out = Vec::new();
    for form in facts.forms.iter().filter(|f| f.weight() > 0.0) {
        let unsure = form.holds(UNVERIFIED) || form.holds(UNDETERMINED);
        if !form.table && unsure {
            out.push(
                Item::new(
                    Kind::NeedsSpec,
                    &encoding(form),
                    &form.id,
                    form.weight(),
                    Action::Human,
                )
                .because(format!(
                    "{} is used and no vir table entry states it",
                    form.id
                )),
            );
            continue;
        }
        let modified = form.id.contains("SDWA") || form.id.contains("DPP");
        if form.table && form.smt.is_none() && !modified {
            out.push(
                Item::new(
                    Kind::TvExtend,
                    &encoding(form),
                    &form.id,
                    form.weight(),
                    Action::TvSweep,
                )
                .because(format!(
                    "{} has a vir table entry and no SMT verdict",
                    form.id
                )),
            );
        }
    }
    out
}

/// Each host freedom the default translation is exact only up to: what the card chooses is
/// a probe for Codex.
fn freedoms(facts: &Facts) -> Vec<Item> {
    let mut weight: BTreeMap<String, f64> = BTreeMap::new();
    for form in facts
        .forms
        .iter()
        .filter(|f| f.smt.as_deref() == Some("host_freedom"))
    {
        for class in classes(facts, form)
            .into_iter()
            .filter(|c| c.starts_with("allowed host freedom"))
        {
            *weight.entry(class.to_owned()).or_default() += form.weight();
        }
    }
    weight
        .into_iter()
        .map(|(class, w)| {
            Item::new(Kind::Probe, "host-freedom", &class, w, codex("probe")).because(
                "forms exact only up to this freedom of the host: what the card does settles it",
            )
        })
        .collect()
}

/// The open questions of the register, each a probe for Codex, weighted by the forms whose
/// verdicts name one of its findings.
fn questions(facts: &Facts) -> Vec<Item> {
    let mut out = Vec::new();
    for q in facts.register.iter().filter(|q| q.open) {
        let weight: f64 = facts
            .forms
            .iter()
            .filter(|f| {
                classes(facts, f)
                    .iter()
                    .any(|c| super::facts::tags(c).iter().any(|t| q.tags.contains(t)))
            })
            .map(Form::weight)
            .sum();
        let mut item = Item::new(
            Kind::Probe,
            &q.way,
            &q.id,
            weight.max(UNKNOWN_REACH),
            codex("probe"),
        )
        .because(format!("open question: {}", q.question))
        .because(format!("protocol on {}: {}", q.device, q.protocol));
        if q.way.contains("HIP") {
            item = item.because("its way is HIP: waits for the owner's decision to install it");
        }
        out.push(item);
    }
    for area in facts
        .areas
        .iter()
        .filter(|a| !question_named(facts, &a.tag))
    {
        out.push(
            Item::new(
                Kind::NeedsQuestion,
                "fuzzer",
                &area.tag,
                UNKNOWN_REACH,
                Action::Human,
            )
            .because(format!(
                "the fuzzer's known area \"{}\" has no question in the register",
                area.text
            )),
        );
    }
    out
}

fn proved_rule(r: &serde_json::Value) -> bool {
    text_of(r, "kind") == "rule" && text_of(r, "status") == "proved" && r["pre"].is_null()
}

/// The exported rules: proved again after a change, measured by Autolab, their sites
/// counted; and the proved rules of a console instruction's problem none of whose rules is
/// exported, for a person (the benchmarks are not the translator's).
fn rules(facts: &Facts) -> Vec<Item> {
    let mut out = Vec::new();
    let reach = |opcodes: &[String]| opcodes.iter().map(|o| facts.opcode_weight(o)).sum::<f64>();
    let all: Vec<String> = facts
        .exported
        .iter()
        .flat_map(|e| e.opcodes.clone())
        .collect();
    if !facts.exported.is_empty() {
        out.push(
            Item::new(
                Kind::RulesRecheck,
                "synth-rules",
                "exported",
                reach(&all),
                Action::RuleProofs,
            )
            .because(format!(
                "{} rules in the translator behind LARP_SYNTH_RULES",
                facts.exported.len()
            )),
        );
        out.push(
            Item::new(
                Kind::Applies,
                "synth-rules",
                "exported",
                reach(&all),
                codex("applies"),
            )
            .because("no site of the rules counted in the title's dump"),
        );
    }
    let mut families: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for e in &facts.exported {
        families
            .entry(&e.family)
            .or_default()
            .extend(e.opcodes.clone());
    }
    for (family, opcodes) in families {
        let setting = format!("LARP_SYNTH_RULES={family}");
        if facts.measured.contains(&setting)
            || facts.measured.iter().any(|m| m == "LARP_SYNTH_RULES=all")
        {
            continue;
        }
        out.push(
            Item::new(
                Kind::Measure,
                "synth-rules",
                &setting,
                reach(&opcodes),
                codex("autolab"),
            )
            .because(format!("family {family} never measured on the card")),
        );
    }
    let exported: BTreeSet<&str> = facts.exported.iter().map(|e| e.rule.as_str()).collect();
    let mut by_problem: BTreeMap<String, Vec<&serde_json::Value>> = BTreeMap::new();
    for r in facts.rules.iter().filter(|r| proved_rule(r)) {
        by_problem.entry(text_of(r, "problem")).or_default().push(r);
    }
    for (problem, records) in by_problem {
        if records
            .iter()
            .any(|r| exported.contains(text_of(r, "id").as_str()))
        {
            continue;
        }
        let opcode = facts
            .problems
            .iter()
            .find(|p| p.id == problem)
            .and_then(|p| p.opcode.clone());
        let Some(opcode) = opcode else { continue };
        let weight = facts.opcode_weight(&opcode);
        out.push(
            Item::new(
                Kind::ProposeExport,
                &text_of(records[0], "family"),
                &problem,
                weight,
                Action::Human,
            )
            .because(format!("{} proved rules, none exported", records.len())),
        );
    }
    out
}

/// Every result that holds for one translator and one table, validated again: under the
/// same inputs the journal's outcome stands and nothing runs.
fn rechecks(facts: &Facts) -> Vec<Item> {
    let checked: f64 = facts
        .forms
        .iter()
        .filter(|f| f.smt.is_some())
        .map(Form::weight)
        .sum();
    let mut out = vec![
        Item::new(
            Kind::TvRecheck,
            "tv",
            "every-form",
            checked,
            Action::TvSweep,
        )
        .because("the verdicts hold for the translator and the table they were proved under"),
    ];
    if !facts.properties.is_empty() {
        let opcodes: BTreeSet<&str> = facts.properties.iter().map(|p| p.opcode.as_str()).collect();
        let names: Vec<&str> = facts.properties.iter().map(|p| p.name.as_str()).collect();
        let weight = opcodes.iter().map(|o| facts.opcode_weight(o)).sum::<f64>();
        out.push(
            Item::new(
                Kind::PropertiesRecheck,
                "fuzzer",
                "properties",
                weight.max(UNKNOWN_REACH),
                Action::Properties,
            )
            .because(format!(
                "{} properties of the fuzzer's findings ({})",
                facts.properties.len(),
                super::facts::tags(&names.join(" ")).join(", ")
            )),
        );
    }
    out
}

fn gate(setting: &str, weight: f64) -> Item {
    let switch = setting.split('=').next().unwrap_or(setting);
    Item::new(
        Kind::FuzzGate,
        switch,
        setting,
        weight,
        Action::Fuzz {
            start: SPEC_FIRST,
            seeds: GATE_SEEDS,
            gate: Some(setting.to_owned()),
        },
    )
}

fn lever_reach(facts: &Facts, setting: &str) -> f64 {
    let Some(family) = setting.strip_prefix("LARP_SYNTH_RULES=") else {
        return UNKNOWN_REACH;
    };
    let opcodes: Vec<&String> = facts
        .exported
        .iter()
        .filter(|e| family == "all" || e.family == family)
        .flat_map(|e| &e.opcodes)
        .collect();
    opcodes
        .iter()
        .map(|o| facts.opcode_weight(o))
        .sum::<f64>()
        .max(UNKNOWN_REACH)
}

/// A gate for each exact value of a lever.
pub fn gates(facts: &Facts) -> Vec<Item> {
    facts
        .levers
        .iter()
        .map(|s| {
            gate(s, lever_reach(facts, s))
                .because("an exact lever, gated by the fuzzer under these inputs or never")
        })
        .collect()
}

/// A gate for each pair of accepted settings of two switches: their interaction.
pub fn pairs(facts: &Facts, accepted: &[String]) -> Vec<Item> {
    let switch = |s: &str| s.split('=').next().unwrap_or(s).to_owned();
    let mut out = Vec::new();
    for (i, a) in accepted.iter().enumerate() {
        for b in accepted
            .iter()
            .skip(i + 1)
            .filter(|b| switch(b) != switch(a))
        {
            let setting = format!("{a},{b}");
            let weight = lever_reach(facts, a).min(lever_reach(facts, b));
            out.push(
                gate(&setting, weight)
                    .because(format!("{a} and {b} each accepted alone, never together")),
            );
        }
    }
    out
}

/// New seeds of the spec generator, weighted by the forms that only their translation
/// vouches for.
fn explore(facts: &Facts, next_seed: u64) -> Item {
    let untested: f64 = facts
        .forms
        .iter()
        .filter(|f| f.levels.iter().all(|l| l == UNVERIFIED))
        .map(Form::weight)
        .sum();
    Item::new(
        Kind::FuzzExplore,
        "spec",
        &format!("{next_seed:#x}"),
        untested.max(UNKNOWN_REACH),
        Action::Fuzz {
            start: next_seed,
            seeds: EXPLORE_SEEDS,
            gate: None,
        },
    )
    .because(format!(
        "{:.2} % of the title is in forms only implemented",
        100.0 * untested
    ))
}

/// Every item the facts give, one of each id; `next_seed` is the first seed of the spec
/// generator the loop has not fuzzed.
pub fn find(facts: &Facts, next_seed: u64) -> Vec<Item> {
    let mut items = Vec::new();
    items.extend(refuted(facts));
    items.extend(hot(facts));
    items.extend(unverified(facts));
    items.extend(freedoms(facts));
    items.extend(questions(facts));
    items.extend(rules(facts));
    items.extend(rechecks(facts));
    items.extend(gates(facts));
    items.push(explore(facts, next_seed));
    super::item::dedup(items)
}
