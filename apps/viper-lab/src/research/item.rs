//! Work items: what the loop may do, typed by kind, each with the action that does it.
//! A kind says who runs it (the loop, Codex on the owner's PC, or a person), which inputs
//! its result depends on, and the priors the scheduler starts from before the journal has
//! taught it anything.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Catalogue,
    Build,
    SynthExact,
    SynthCheaper,
    SynthDecide,
    TvExtend,
    TvRecheck,
    RulesRecheck,
    PropertiesRecheck,
    FuzzGate,
    FuzzExplore,
    Probe,
    Measure,
    Applies,
    NeedsSpec,
    NeedsProblem,
    NeedsSmtForm,
    ProposeExport,
    NeedsQuestion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    Loop,
    Codex,
    Human,
}

pub struct Info {
    pub runner: Runner,
    /// The input groups (`inputs.rs`) a result of this kind depends on.
    pub deps: &'static [&'static str],
    /// Expected gain of a success, before any outcome: how much a fact of this kind is worth.
    pub gain: f64,
    /// Prior probability that an item of this kind pays.
    pub prior: f64,
    /// Prior seconds and solver calls per unit of work (`Action::units`).
    pub seconds: f64,
    pub calls: f64,
    pub what: &'static str,
}

const TRANSLATED: &[&str] = &["translator", "vir", "tools"];
const SYNTHESISED: &[&str] = &["synth", "tools"];
const FUZZED: &[&str] = &["translator", "vir", "fuzzer", "tools"];
const MEASURED: &[&str] = &["translator", "registry", "hardware"];

impl Kind {
    pub const ALL: [Kind; 19] = [
        Kind::Catalogue,
        Kind::Build,
        Kind::SynthExact,
        Kind::SynthCheaper,
        Kind::SynthDecide,
        Kind::TvExtend,
        Kind::TvRecheck,
        Kind::RulesRecheck,
        Kind::PropertiesRecheck,
        Kind::FuzzGate,
        Kind::FuzzExplore,
        Kind::Probe,
        Kind::Measure,
        Kind::Applies,
        Kind::NeedsSpec,
        Kind::NeedsProblem,
        Kind::NeedsSmtForm,
        Kind::ProposeExport,
        Kind::NeedsQuestion,
    ];

    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default()
    }

    pub fn info(self) -> Info {
        let local = |deps, gain, prior, seconds, calls, what| Info {
            runner: Runner::Loop,
            deps,
            gain,
            prior,
            seconds,
            calls,
            what,
        };
        let away = |runner, deps, gain, what| Info {
            runner,
            deps,
            gain,
            prior: 0.5,
            seconds: 0.0,
            calls: 0.0,
            what,
        };
        match self {
            Kind::Catalogue => local(
                &["translator", "vir", "lab", "verdicts", "usage"],
                0.1,
                0.95,
                30.0,
                0.0,
                "rebuild the catalogue",
            ),
            Kind::Build => local(
                FUZZED,
                0.1,
                0.95,
                600.0,
                0.0,
                "build larp-shader's tests in release",
            ),
            Kind::SynthExact => local(
                SYNTHESISED,
                1.0,
                0.3,
                120.0,
                60.0,
                "synthesise an exact translation for a refuted form",
            ),
            Kind::SynthCheaper => local(
                SYNTHESISED,
                0.5,
                0.3,
                240.0,
                60.0,
                "search a cheaper exact form further",
            ),
            Kind::SynthDecide => local(
                SYNTHESISED,
                0.4,
                0.3,
                120.0,
                60.0,
                "decide a verification z3 left unknown, with more time",
            ),
            Kind::TvExtend => local(
                TRANSLATED,
                0.6,
                0.5,
                400.0,
                1400.0,
                "validate a form with a spec and no verdict",
            ),
            Kind::TvRecheck => local(
                TRANSLATED,
                0.8,
                0.9,
                400.0,
                1400.0,
                "validate every form again after a change",
            ),
            Kind::RulesRecheck => local(
                &["translator", "vir", "registry", "tools"],
                0.8,
                0.9,
                120.0,
                220.0,
                "prove the exported rules again on the DXIL they make",
            ),
            Kind::PropertiesRecheck => local(
                FUZZED,
                0.5,
                0.9,
                300.0,
                30.0,
                "decide the fuzzer's properties again",
            ),
            Kind::FuzzGate => local(
                FUZZED,
                0.5,
                0.6,
                15.0,
                0.0,
                "gate a switch or a pair of switches by the fuzzer",
            ),
            Kind::FuzzExplore => local(
                FUZZED,
                0.3,
                0.1,
                15.0,
                0.0,
                "fuzz new seeds of the spec generator",
            ),
            Kind::Probe => away(
                Runner::Codex,
                &["register", "hardware"],
                0.7,
                "a hardware probe of an open question",
            ),
            Kind::Measure => away(
                Runner::Codex,
                MEASURED,
                0.8,
                "measure rule families by Autolab replay",
            ),
            Kind::Applies => away(
                Runner::Codex,
                &["translator", "registry"],
                0.4,
                "count the rules' sites in the title's dump",
            ),
            Kind::NeedsSpec => away(
                Runner::Human,
                &["lab", "vir"],
                0.6,
                "write an independent spec (vir table entry)",
            ),
            Kind::NeedsProblem => away(
                Runner::Human,
                &["synth", "vir"],
                0.5,
                "write a synthesis problem from the vir table entry",
            ),
            Kind::NeedsSmtForm => away(
                Runner::Human,
                TRANSLATED,
                0.5,
                "add the form to vir/smt_forms.rs",
            ),
            Kind::ProposeExport => away(
                Runner::Human,
                &["registry"],
                0.5,
                "decide whether a proved rule joins selection.txt",
            ),
            Kind::NeedsQuestion => away(
                Runner::Human,
                &["fuzzer", "register"],
                0.4,
                "put a known area of the fuzzer in the register",
            ),
        }
    }
}

/// What runs an item. Items with equal actions are one execution.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "kebab-case")]
pub enum Action {
    Catalogue,
    Build,
    Synth {
        problems: Vec<String>,
        per_problem_s: u64,
        smt_ms: u64,
    },
    TvSweep,
    RuleProofs,
    Properties,
    Fuzz {
        start: u64,
        seeds: u64,
        gate: Option<String>,
    },
    Codex {
        step: String,
    },
    Human,
    /// Tests only: sleep this long, then exit with this status.
    #[cfg(test)]
    Fake {
        name: String,
        ms: u64,
        exit: i32,
    },
}

/// What an action holds while it runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Needs {
    pub z3: usize,
    pub heavy: usize,
}

impl Action {
    pub fn needs(&self, z3_cap: usize) -> Needs {
        match self {
            Action::Synth { .. } => Needs { z3: 1, heavy: 0 },
            Action::TvSweep | Action::RuleProofs | Action::Properties => Needs {
                z3: z3_cap,
                heavy: 1,
            },
            Action::Fuzz { .. } | Action::Build => Needs { z3: 0, heavy: 1 },
            #[cfg(test)]
            Action::Fake { name, .. } if name.starts_with("heavy") => Needs { z3: 0, heavy: 1 },
            #[cfg(test)]
            Action::Fake { name, .. } if name.starts_with("z3") => Needs { z3: 1, heavy: 0 },
            _ => Needs::default(),
        }
    }

    /// Whether it builds on larp-shader's release tests (`Action::Build` first).
    pub fn built(&self) -> bool {
        matches!(
            self,
            Action::TvSweep | Action::RuleProofs | Action::Properties | Action::Fuzz { .. }
        )
    }

    /// Units of work the cost model counts: problems, thousands of seeds, else one.
    pub fn units(&self) -> f64 {
        match self {
            Action::Synth { problems, .. } => problems.len().max(1) as f64,
            Action::Fuzz { seeds, .. } => (*seeds as f64 / 1000.0).max(1.0),
            _ => 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    /// `<kind>:<subject>`: the same work found twice is one item.
    pub id: String,
    pub kind: Kind,
    pub family: String,
    pub subject: String,
    /// The title's use it bears on: a share of its instructions, or of the card's time.
    pub weight: f64,
    pub why: Vec<String>,
    pub action: Action,
    /// The digest of the kind, subject, action and the inputs it depends on.
    pub key: String,
    /// The input digests the key is made of.
    pub inputs: BTreeMap<String, String>,
}

impl Item {
    pub fn new(kind: Kind, family: &str, subject: &str, weight: f64, action: Action) -> Item {
        Item {
            id: format!("{}:{subject}", kind.name()),
            kind,
            family: family.to_owned(),
            subject: subject.to_owned(),
            weight,
            why: Vec::new(),
            action,
            key: String::new(),
            inputs: BTreeMap::new(),
        }
    }

    pub fn because(mut self, why: impl Into<String>) -> Item {
        self.why.push(why.into());
        self
    }

    /// Keyed by the digests of the inputs its kind depends on.
    pub fn keyed(mut self, digests: &BTreeMap<String, String>) -> Item {
        let deps = self.kind.info().deps;
        self.inputs = deps
            .iter()
            .map(|g| {
                (
                    (*g).to_owned(),
                    digests.get(*g).cloned().unwrap_or_default(),
                )
            })
            .collect();
        let text = format!(
            "{}|{}|{}|{}",
            self.kind.name(),
            self.subject,
            serde_json::to_string(&self.action).unwrap_or_default(),
            serde_json::to_string(&self.inputs).unwrap_or_default()
        );
        self.key = blake3::hash(text.as_bytes()).to_hex()[..16].to_owned();
        self
    }
}

/// One item of each id, the heaviest weight and every reason kept.
pub fn dedup(items: Vec<Item>) -> Vec<Item> {
    let mut by_id: BTreeMap<String, Item> = BTreeMap::new();
    for item in items {
        let Some(kept) = by_id.get_mut(&item.id) else {
            by_id.insert(item.id.clone(), item);
            continue;
        };
        kept.weight = kept.weight.max(item.weight);
        for why in item.why {
            if !kept.why.contains(&why) {
                kept.why.push(why);
            }
        }
    }
    by_id.into_values().collect()
}
