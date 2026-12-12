//! Proven optimisation candidates for offline corpus searches.

use super::bitcode::Bin;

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
    #[allow(dead_code)]
    pub(crate) steps: &'static [Step],
    pub domain: &'static str,
    pub assumptions: &'static [&'static str],
    /// The models the registry proves the rule under.
    pub proved: &'static [&'static str],
    pub provenance: &'static str,
}

/// A step of a rule's target, postfix over the instruction's sources.
#[allow(dead_code)]
pub(crate) enum Step {
    Src(usize),
    K(u32),
    Op(Bin),
    /// A `dx.op` of 32-bit integers, and how many operands it takes.
    Dx(u32, usize),
}
