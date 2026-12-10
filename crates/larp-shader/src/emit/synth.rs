//! Rules found and proved by VIper-Synth (`crates/viper-synth`, `docs/viper/nuit/synth.md`),
//! each the whole lowering of one console instruction, taken where `LARP_SYNTH_RULES` names
//! its family: `all`, or families joined by `+` (`bfe+med3`). Off by default, and then no
//! lowering changes. The table ([`rules`]) is written by `viper-lab synth export` from the
//! registry and a selection; a child module of `lower`, for the emitter's state.

use super::{Lower, V, Why};
use crate::emit::bitcode::{Attr, Bin};

#[path = "synth_rules.rs"]
mod rules;

pub use rules::{FAMILIES, RULES};

/// A rule of the table, with what traces it to the registry.
pub struct Rule {
    pub id: &'static str,
    pub family: &'static str,
    pub problem: &'static str,
    /// The console instructions whose semantics is `source`.
    pub opcodes: &'static [&'static str],
    /// The names `source` and `target` give the instruction's sources, in their order.
    pub operands: &'static [&'static str],
    pub source: &'static str,
    pub target: &'static str,
    pub(crate) steps: &'static [Step],
    pub domain: &'static str,
    pub assumptions: &'static [&'static str],
    /// The models the registry proves the rule under.
    pub proved: &'static [&'static str],
    pub provenance: &'static str,
}

/// A step of a rule's target, postfix over the instruction's sources.
pub(crate) enum Step {
    Src(usize),
    K(u32),
    Op(Bin),
    /// A `dx.op` of 32-bit integers, and how many operands it takes.
    Dx(u32, usize),
}

fn bit(family: &str) -> u32 {
    FAMILIES.iter().position(|f| *f == family).map_or(0, |k| 1 << k)
}

/// The families a `LARP_SYNTH_RULES` value names, as a mask over [`FAMILIES`]; names it does not
/// know are left out.
pub(in crate::emit) fn parse(value: Option<&str>) -> u32 {
    let Some(value) = value.map(str::trim) else { return 0 };
    if value == "all" {
        return (1 << FAMILIES.len()) - 1;
    }
    value.split(['+', ',']).map(|f| bit(f.trim())).fold(0, |a, b| a | b)
}

/// The families of `mask` as their setting: `off`, or the names by `+` in [`FAMILIES`]'s order.
pub(in crate::emit) fn show(mask: u32) -> String {
    let on: Vec<&str> = FAMILIES.iter().enumerate().filter(|(k, _)| mask >> k & 1 != 0).map(|(_, f)| *f).collect();
    if on.is_empty() { "off".to_owned() } else { on.join("+") }
}

/// The families `LARP_SYNTH_RULES` turns on.
pub(in crate::emit) fn families() -> u32 {
    if let Some(mask) = super::super::options::scoped(|o| o.synth_rules) {
        return mask;
    }
    static MASK: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MASK.get_or_init(|| parse(std::env::var("LARP_SYNTH_RULES").ok().as_deref()))
}

/// The rule of an instruction named `name`, where its family is on.
fn rule(name: &str) -> Option<&'static Rule> {
    let on = families();
    if on == 0 {
        return None;
    }
    RULES.iter().find(|r| on & bit(r.family) != 0 && r.opcodes.contains(&name))
}

const CLASSES: [&str; 3] = ["binary.i32", "tertiary.i32", "quaternary.i32"];

impl Lower<'_> {
    /// The value of instruction `name` by its rule, its sources read by `src`; `None` where
    /// no rule of a family that is on takes it.
    pub(super) fn synthesised(&mut self, name: &str, src: impl Fn(&mut Self, usize) -> Result<V, Why>) -> Result<Option<V>, Why> {
        let Some(rule) = rule(name) else { return Ok(None) };
        let srcs = (0..rule.operands.len()).map(|k| src(self, k)).collect::<Result<Vec<_>, _>>()?;
        Ok(Some(self.emit_rule(rule, &srcs)))
    }

    fn emit_rule(&mut self, rule: &Rule, srcs: &[V]) -> V {
        let (c, i32t) = (self.cur, self.s.t.i32);
        let mut stack: Vec<V> = Vec::new();
        for step in rule.steps {
            let v = match *step {
                Step::Src(k) => srcs[k],
                Step::K(x) => self.s.m.i32(x),
                Step::Op(op) => {
                    let b = stack.pop().expect("an operand");
                    let a = stack.pop().expect("an operand");
                    self.s.m.bin(c, op, a, b)
                }
                Step::Dx(opcode, n) => {
                    let args = stack.split_off(stack.len() - n);
                    self.s.op(c, CLASSES[n - 2], Attr::ReadNone, i32t, opcode, &args)
                }
            };
            stack.push(v);
        }
        stack.pop().expect("the rule's value")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_names_families_or_all() {
        let all = (1 << FAMILIES.len()) - 1;
        assert_eq!(parse(None), 0);
        assert_eq!(parse(Some("all")), all);
        assert_eq!(parse(Some(" all\n")), all);
        assert_eq!(parse(Some(&FAMILIES.join("+"))), all);
        assert_eq!(parse(Some(&FAMILIES.join(","))), all);
        for nothing in ["", "off", "0", "1", "ALL", "nope"] {
            assert_eq!(parse(Some(nothing)), 0, "{nothing}");
        }
        assert_eq!(show(0), "off");
        assert_eq!(show(all), FAMILIES.join("+"));
        for (k, family) in FAMILIES.iter().enumerate() {
            assert_eq!(parse(Some(family)), 1 << k);
            assert_eq!(show(1 << k), *family);
            assert_eq!(parse(Some(&format!("{family}+nope"))), 1 << k);
        }
    }

    #[test]
    fn the_table_is_whole() {
        for r in RULES {
            assert!(FAMILIES.contains(&r.family), "{}: family {}", r.id, r.family);
            assert!(r.id.starts_with("r-") && !r.proved.is_empty(), "{}", r.id);
            let mut depth = 0usize;
            for step in r.steps {
                depth = match *step {
                    Step::Src(k) => {
                        assert!(k < r.operands.len(), "{}", r.id);
                        depth + 1
                    }
                    Step::K(_) => depth + 1,
                    Step::Op(_) => depth - 1,
                    Step::Dx(_, n) => {
                        assert!((2..=4).contains(&n), "{}", r.id);
                        depth + 1 - n
                    }
                };
            }
            assert_eq!(depth, 1, "{}: one value", r.id);
        }
    }
}
