//! The account of a campaign (`fuzz.rs` `campaign`): what became of the
//! programs, told apart so that a share of agreement is never read as a
//! share of programs tested; and what they covered: instructions, pairs of
//! instructions one after the other, the program's forms, and what the
//! translator did with them (the module's counts, `bitcode/stats.rs`, and
//! its legacy products' fates). Printed, and written as JSON
//! (`viper.fuzz/1`).
//!
//! A program is, by its verdict and its runs (a run: a dispatch on a host
//! wave size):
//!
//! - not compared: `refused`, `unsupported`, `invalid`, or a translator that
//!   panicked or did not finish;
//! - compared and disagreed: stores that differ, a value the host chooses
//!   reaching a store, a module that does not run;
//! - compared and agreed fully: every dword of every run is the console's;
//! - agreed under a host choice only: every dword is the console's where the
//!   host keeps denormals, or rounds a fused product twice;
//! - agreed partially: some dwords of some runs differ where a known area
//!   allows it (a first-lane read on waves not the console's, a scalar of the
//!   wave, the loop limit); the share of the dwords stored that were the
//!   console's is counted.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use crate::emit::bitcode::Module;
use crate::emit::bitcode::stats::Assumptions;

use super::super::r#gen::{Case, OPS, Shape, Src, Stmt, base, entry, features};

/// One program's line of a campaign's process.
pub(super) struct Record {
    pub module: String,
    pub verdict: String,
    pub runs: usize,
    pub exact: usize,
    pub dwords: usize,
    pub excused: usize,
    pub choices: Vec<String>,
    pub events: Vec<String>,
}

fn words(field: Option<&str>) -> Vec<String> {
    field.unwrap_or("").split(',').filter(|w| !w.is_empty()).map(str::to_string).collect()
}

impl Record {
    /// `FUZZ`, the seed, the module's digest, the verdict, the runs, those
    /// exact, the dwords stored, those excused, the host's choices, the
    /// translator's decisions.
    pub(super) fn line(&self, seed: u64) -> String {
        let Record { module, verdict, runs, exact, dwords, excused, choices, events } = self;
        format!("FUZZ\t{seed}\t{module}\t{verdict}\t{runs}\t{exact}\t{dwords}\t{excused}\t{}\t{}", choices.join(","), events.join(","))
    }

    pub(super) fn parse(line: &str) -> Option<(u64, Record)> {
        let f: Vec<&str> = line.strip_prefix("FUZZ\t")?.split('\t').collect();
        let n = |k: usize| f.get(k).and_then(|x| x.parse().ok()).unwrap_or(0);
        let record = Record {
            module: f.get(1)?.to_string(),
            verdict: f.get(2)?.to_string(),
            runs: n(3),
            exact: n(4),
            dwords: n(5),
            excused: n(6),
            choices: words(f.get(7).copied()),
            events: words(f.get(8).copied()),
        };
        Some((f[0].parse().ok()?, record))
    }

    fn word(&self) -> &str {
        self.verdict.split(':').next().unwrap_or("")
    }

    /// The kind of a finding: `stores`, `panic`...
    fn kind(&self) -> &str {
        self.verdict.split(": ").nth(1).unwrap_or("")
    }

    /// Whether the translation ran and its stores were compared.
    pub(super) fn compared(&self) -> bool {
        match self.word() {
            "agree" | "known" => true,
            "disagree" => !matches!(self.kind(), "panic" | "hang"),
            _ => false,
        }
    }
}

/// What the translator did with a program, from its module: each `dx.op`
/// called and each kind of instruction (`bitcode/stats.rs`), the legacy
/// products' fates (`bitcode/proofs.rs`), the branches and phis the
/// divergence model calls uniform or not, the wave size required, wave
/// operations, and a fused product written as FMad or as a product and a sum
/// (`LARP_FMA_FORM`).
pub(super) fn decisions(module: &Module, required: Option<u32>, fused: bool) -> Vec<String> {
    let stats = module.stats(Assumptions::default());
    let mut out: Vec<String> = stats.calls.keys().map(|c| format!("call {c}")).collect();
    out.extend(stats.kinds.keys().map(|k| format!("instruction {k}")));
    let fates = ["legacy product proved to need no test", "legacy product left one compare", "legacy product kept its tests", "legacy product made plain (guarded)"];
    out.extend(fates.iter().zip(module.legacy_proofs).filter(|(_, n)| *n > 0).map(|(fate, _)| fate.to_string()));
    let d = stats.divergence;
    for (what, n) in [("uniform branch", d.branches.uniform), ("divergent branch", d.branches.divergent), ("uniform load", d.loads.uniform), ("divergent load", d.loads.divergent)] {
        if n > 0 {
            out.push(what.into());
        }
    }
    if let Some(n) = required {
        out.push(format!("wave size {n} required"));
    }
    if module.usage().wave_ops {
        out.push("wave operations".into());
    }
    if fused {
        let fmad = stats.calls.keys().any(|c| c.starts_with("tertiary.f32#46"));
        out.push(if fmad { "fused product as FMad" } else { "fused product as a product and a sum" }.into());
    }
    out
}

/// What a program is made of: its instructions (without their modifiers)
/// in the order written, the pairs of instructions one after the other in a
/// list, and its forms (statements, modifiers, shapes of the dispatch).
pub(super) struct Made {
    pub ops: Vec<&'static str>,
    pub pairs: Vec<(&'static str, &'static str)>,
    pub forms: BTreeSet<String>,
}

pub(super) fn made(case: &Case) -> Made {
    let mut m = Made { ops: Vec::new(), pairs: Vec::new(), forms: BTreeSet::new() };
    list(&case.body, &mut m);
    if case.wave64 {
        m.forms.insert("waves of 64".into());
    }
    if case.threads < 64 {
        m.forms.insert("a group of fewer than 64 threads".into());
    }
    m
}

fn list(body: &[Stmt], m: &mut Made) {
    let mut before: Option<&'static str> = None;
    for s in body {
        let form = |m: &mut Made, f: &str| {
            m.forms.insert(f.into());
        };
        let now = match s {
            Stmt::Op(i) => Some(op(i.op, &i.src, m)),
            Stmt::Load { .. } => {
                form(m, "load");
                None
            }
            Stmt::Reload { .. } => {
                form(m, "reload");
                None
            }
            Stmt::Store { .. } => None,
            Stmt::Break(cmp) => {
                form(m, "break");
                Some(op(cmp.op, &cmp.src, m))
            }
            Stmt::If { cmp, shape, then, els } => {
                let name = match shape {
                    Shape::Mask => "masked region",
                    Shape::If => "masked region with branches",
                    Shape::Flip => "masked region as LLVM writes it",
                };
                form(m, name);
                if els.is_some() {
                    form(m, "masked region with another side");
                }
                op(cmp.op, &cmp.src, m);
                list(then, m);
                list(els.as_deref().unwrap_or(&[]), m);
                None
            }
            Stmt::Branch { cmp, then, els } => {
                form(m, "uniform branch");
                op(cmp.op, &cmp.src, m);
                list(then, m);
                list(els, m);
                None
            }
            Stmt::Repeat { body, .. } => {
                form(m, "uniform loop");
                list(body, m);
                None
            }
            Stmt::While { last, body, .. } => {
                form(m, if *last { "loop lanes leave, tested last" } else { "loop lanes leave, tested first" });
                list(body, m);
                None
            }
        };
        if let (Some(a), Some(b)) = (before, now) {
            m.pairs.push((a, b));
        }
        before = now;
    }
}

/// Notes the instruction and its forms; its name without modifiers.
fn op(name: &'static str, src: &[Src], m: &mut Made) -> &'static str {
    let o = entry(name).expect("an instruction of OPS");
    let plain = OPS.iter().find(|p| p.name == base(name)).map_or(name, |p| p.name);
    m.ops.push(plain);
    if o.neg != 0 {
        m.forms.insert("a negated source".into());
    }
    if o.abs != 0 {
        m.forms.insert("a source's magnitude".into());
    }
    let float = |s: &Src| matches!(s, Src::Imm(x) if f32::from_bits(*x).is_finite() && f32::from_bits(*x) != 0.0);
    if plain == "v_mul_legacy_f32" {
        match (float(&src[0]), float(&src[1]), src[0] == src[1] && o.neg | o.abs == 0) {
            (_, _, true) => m.forms.insert("legacy product of a source by itself".into()),
            (true, true, _) => m.forms.insert("legacy product of two constants".into()),
            (true, _, _) | (_, true, _) => m.forms.insert("legacy product by a finite constant other than zero".into()),
            _ => m.forms.insert("legacy product of two unknown factors".into()),
        };
    }
    plain
}

/// Programs and instances of one instruction.
#[derive(Default, Clone, Copy)]
pub(super) struct Count {
    pub programs: usize,
    pub instances: usize,
    pub compared: usize,
    pub fully: usize,
}

/// A set's account.
#[derive(Default)]
pub(super) struct Account {
    pub programs: usize,
    pub verdicts: BTreeMap<String, usize>,
    pub refused: BTreeMap<String, usize>,
    pub unsupported: BTreeMap<String, usize>,
    pub invalid: usize,
    /// By kind, the seeds.
    pub not_run: BTreeMap<String, Vec<u64>>,
    pub disagreed: BTreeMap<String, Vec<u64>>,
    pub fully: usize,
    /// Agreed with no dword excused, under the host's choices named.
    pub chosen: BTreeMap<String, usize>,
    /// Agreed with dwords excused, by known area.
    pub partial: BTreeMap<String, usize>,
    pub partial_dwords: usize,
    pub partial_excused: usize,
    pub runs: usize,
    pub exact_runs: usize,
    pub ops: BTreeMap<&'static str, Count>,
    pub pairs: BTreeMap<(&'static str, &'static str), Count>,
    pub forms: BTreeMap<String, Count>,
    pub decisions: BTreeMap<String, Count>,
    pub features: BTreeMap<&'static str, Count>,
}

fn note<K: Ord>(map: &mut BTreeMap<K, Count>, key: K, instances: usize, compared: bool, fully: bool) {
    let c = map.entry(key).or_default();
    c.programs += 1;
    c.instances += instances;
    c.compared += usize::from(compared);
    c.fully += usize::from(fully);
}

impl Account {
    pub(super) fn add(&mut self, seed: u64, r: &Record, m: &Made, class: &str) {
        self.programs += 1;
        *self.verdicts.entry(class.into()).or_default() += 1;
        self.runs += r.runs;
        self.exact_runs += r.exact;
        let rest = || r.verdict.split_once(": ").map_or("", |(_, rest)| rest).to_string();
        match r.word() {
            "refused" => *self.refused.entry(rest()).or_default() += 1,
            "unsupported" => *self.unsupported.entry(rest()).or_default() += 1,
            "invalid" => self.invalid += 1,
            "disagree" if !r.compared() => self.not_run.entry(r.kind().into()).or_default().push(seed),
            "disagree" => self.disagreed.entry(r.kind().into()).or_default().push(seed),
            _ if r.excused > 0 => {
                *self.partial.entry(rest()).or_default() += 1;
                self.partial_dwords += r.dwords;
                self.partial_excused += r.excused;
            }
            "known" => *self.chosen.entry(r.choices.join(" and ")).or_default() += 1,
            _ => self.fully += 1,
        }
        let (compared, fully) = (r.compared(), r.verdict == "agree");
        let mut ops: BTreeMap<&'static str, usize> = BTreeMap::new();
        m.ops.iter().for_each(|o| *ops.entry(o).or_default() += 1);
        ops.into_iter().for_each(|(o, n)| note(&mut self.ops, o, n, compared, fully));
        let pairs: BTreeSet<_> = m.pairs.iter().copied().collect();
        pairs.into_iter().for_each(|p| note(&mut self.pairs, p, 1, compared, fully));
        m.forms.iter().for_each(|f| note(&mut self.forms, f.clone(), 1, compared, fully));
        r.events.iter().for_each(|e| note(&mut self.decisions, e.clone(), 1, compared, fully));
        features(seed).names().into_iter().for_each(|f| note(&mut self.features, f, 1, compared, fully));
    }

    pub(super) fn not_compared(&self) -> usize {
        self.refused.values().sum::<usize>() + self.unsupported.values().sum::<usize>() + self.invalid + self.not_run.values().map(Vec::len).sum::<usize>()
    }

    /// The share of the partially compared programs' stored dwords that
    /// were compared to the console's and were the same.
    pub(super) fn partial_share(&self) -> f64 {
        match self.partial_dwords {
            0 => 1.0,
            n => 1.0 - self.partial_excused as f64 / n as f64,
        }
    }
}

/// The rows of the account, one column a set.
pub(super) fn table(names: &[String], accounts: &[Account]) -> String {
    let mut out = String::new();
    let row = |out: &mut String, name: &str, cells: Vec<String>| {
        let _ = writeln!(out, "{:>9}  {name}", cells.join(" "));
    };
    let cells = |f: &dyn Fn(&Account) -> String| accounts.iter().map(|a| format!("{:>9}", f(a))).collect::<Vec<_>>();
    let count = |f: &dyn Fn(&Account) -> usize| cells(&|a| f(a).to_string());
    row(&mut out, "", names.iter().map(|n| format!("{:>9}", if n.len() > 9 { "gate" } else { n })).collect());
    row(&mut out, "programs generated", count(&|a| a.programs));
    row(&mut out, "not compared", count(&|a| a.not_compared()));
    row(&mut out, "  refused by the translator", count(&|a| a.refused.values().sum()));
    row(&mut out, "  an operation dxil.rs does not run", count(&|a| a.unsupported.values().sum()));
    row(&mut out, "  invalid (the console does not run it)", count(&|a| a.invalid));
    row(&mut out, "  the translator panicked or hung", count(&|a| a.not_run.values().map(Vec::len).sum()));
    row(&mut out, "compared", count(&|a| a.programs - a.not_compared()));
    row(&mut out, "  disagreed", count(&|a| a.disagreed.values().map(Vec::len).sum()));
    row(&mut out, "  agreed fully: every dword, every wave size, no host choice", count(&|a| a.fully));
    row(&mut out, "  agreed under a host choice only (denormals kept, FMad unfused)", count(&|a| a.chosen.values().sum()));
    row(&mut out, "  agreed partially (a known area excuses some dwords)", count(&|a| a.partial.values().sum()));
    row(&mut out, "    share of their stored dwords compared and equal", cells(&|a| format!("{:.1}%", 100.0 * a.partial_share())));
    row(&mut out, "runs (dispatch x host wave size)", count(&|a| a.runs));
    row(&mut out, "  runs whose every dword was the console's", count(&|a| a.exact_runs));
    let universe = OPS.len();
    row(&mut out, &format!("instructions generated (of {universe})"), count(&|a| a.ops.len()));
    row(&mut out, "  compared", count(&|a| a.ops.values().filter(|c| c.compared > 0).count()));
    row(&mut out, "  in a program that agreed fully", count(&|a| a.ops.values().filter(|c| c.fully > 0).count()));
    row(&mut out, &format!("pairs one after the other (of {})", universe * universe), count(&|a| a.pairs.len()));
    row(&mut out, "  compared", count(&|a| a.pairs.values().filter(|c| c.compared > 0).count()));
    row(&mut out, "forms of programs", count(&|a| a.forms.len()));
    row(&mut out, "translator decisions seen", count(&|a| a.decisions.len()));
    row(&mut out, "  in a compared program", count(&|a| a.decisions.values().filter(|c| c.compared > 0).count()));
    out
}

/// A JSON value, written by hand (the crate has no serializer).
pub(super) enum Json {
    Num(f64),
    Int(u64),
    Str(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

impl Json {
    pub(super) fn map(fields: Vec<(&str, Json)>) -> Json {
        Json::Map(fields.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }

    pub(super) fn str(s: impl Into<String>) -> Json {
        Json::Str(s.into())
    }

    pub(super) fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, 0);
        out.push('\n');
        out
    }

    fn write(&self, out: &mut String, depth: usize) {
        let pad = |depth: usize| "  ".repeat(depth);
        match self {
            Json::Num(x) if x.is_finite() => {
                let _ = write!(out, "{x}");
            }
            Json::Num(_) => out.push_str("null"),
            Json::Int(x) => {
                let _ = write!(out, "{x}");
            }
            Json::Str(s) => quote(out, s),
            Json::List(items) if items.is_empty() => out.push_str("[]"),
            Json::Map(fields) if fields.is_empty() => out.push_str("{}"),
            Json::List(items) => {
                out.push('[');
                for (k, item) in items.iter().enumerate() {
                    out.push_str(if k == 0 { "\n" } else { ",\n" });
                    out.push_str(&pad(depth + 1));
                    item.write(out, depth + 1);
                }
                let _ = write!(out, "\n{}]", pad(depth));
            }
            Json::Map(fields) => {
                out.push('{');
                for (k, (key, value)) in fields.iter().enumerate() {
                    out.push_str(if k == 0 { "\n" } else { ",\n" });
                    out.push_str(&pad(depth + 1));
                    quote(out, key);
                    out.push_str(": ");
                    value.write(out, depth + 1);
                }
                let _ = write!(out, "\n{}}}", pad(depth));
            }
        }
    }
}

fn quote(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn counts<K>(map: &BTreeMap<K, usize>, key: impl Fn(&K) -> String) -> Json {
    Json::Map(map.iter().map(|(k, n)| (key(k), Json::Int(*n as u64))).collect())
}

fn seeds(map: &BTreeMap<String, Vec<u64>>) -> Json {
    Json::Map(map.iter().map(|(k, s)| (k.clone(), Json::List(s.iter().map(|s| Json::str(format!("{s:#x}"))).collect()))).collect())
}

fn coverage<K>(map: &BTreeMap<K, Count>, key: impl Fn(&K) -> String) -> Json {
    let count = |c: &Count| Json::map(vec![("programs", Json::Int(c.programs as u64)), ("instances", Json::Int(c.instances as u64)), ("compared", Json::Int(c.compared as u64)), ("fully", Json::Int(c.fully as u64))]);
    Json::Map(map.iter().map(|(k, c)| (key(k), count(c))).collect())
}

impl Account {
    pub(super) fn json(&self) -> Json {
        let int = |n: usize| Json::Int(n as u64);
        let never: Vec<Json> = OPS.iter().filter(|o| !self.ops.get(o.name).is_some_and(|c| c.compared > 0)).map(|o| Json::str(o.name)).collect();
        Json::map(vec![
            ("programs", int(self.programs)),
            (
                "not_compared",
                Json::map(vec![
                    ("total", int(self.not_compared())),
                    ("refused", counts(&self.refused, String::clone)),
                    ("unsupported", counts(&self.unsupported, String::clone)),
                    ("invalid", int(self.invalid)),
                    ("not_run", seeds(&self.not_run)),
                ]),
            ),
            (
                "compared",
                Json::map(vec![
                    ("total", int(self.programs - self.not_compared())),
                    ("disagreed", seeds(&self.disagreed)),
                    ("agreed_fully", int(self.fully)),
                    ("agreed_under_host_choice", counts(&self.chosen, String::clone)),
                    ("agreed_partially", counts(&self.partial, String::clone)),
                    ("partial_dwords", int(self.partial_dwords)),
                    ("partial_dwords_excused", int(self.partial_excused)),
                    ("partial_share_compared", Json::Num(self.partial_share())),
                    ("runs", int(self.runs)),
                    ("runs_exact", int(self.exact_runs)),
                ]),
            ),
            ("verdicts", counts(&self.verdicts, String::clone)),
            (
                "coverage",
                Json::map(vec![
                    ("instructions_in_table", int(OPS.len())),
                    ("instructions", coverage(&self.ops, |k| k.to_string())),
                    ("instructions_never_compared", Json::List(never)),
                    ("pairs_generated", int(self.pairs.len())),
                    ("pairs_compared", int(self.pairs.values().filter(|c| c.compared > 0).count())),
                    ("forms", coverage(&self.forms, String::clone)),
                    ("decisions", coverage(&self.decisions, String::clone)),
                    ("features", coverage(&self.features, |k| k.to_string())),
                ]),
            ),
        ])
    }
}
