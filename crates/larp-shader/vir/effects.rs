//! What an instruction reads and writes, implicit operands included, from its entry alone.
//!
//! Every read says why it is read ([`Why`]): the IR's read set (`ir::Inst::reads`) names
//! the same registers but not the reason, which is how an analysis came to take EXEC named
//! as a source for the mask an instruction runs under, and an accumulator's old
//! destination for a value only disabled lanes keep.

use crate::ir::Reg;

use super::spec::{Bound, EXEC, Expr, Region, Role, VCC, regs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// An explicit operand, in its role.
    Operand(Role),
    /// The destination's old value as data (an accumulator, a write of part of a register).
    Old,
    /// The destination's old value, kept by the lanes EXEC does not hold.
    Kept,
    /// EXEC as the mask a vector write runs under.
    WriteMask,
    /// EXEC as data: which lanes vote, which lane is first.
    Lanes,
    /// SCC, VCC or EXEC named by the entry itself.
    Implicit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effects {
    pub reads: Vec<(Reg, Why)>,
    pub writes: Vec<Reg>,
    /// Reads MODE, which the IR has no register for.
    pub mode: bool,
    pub loads: Vec<Region>,
}

impl Effects {
    /// The registers read for a reason `keep` accepts, each once.
    pub fn read(&self, keep: impl Fn(Why) -> bool) -> Vec<Reg> {
        let mut out: Vec<Reg> = self.reads.iter().filter(|r| keep(r.1)).map(|r| r.0).collect();
        out.sort();
        out.dedup();
        out
    }
}

/// The effects of the instruction `b` is bound to.
pub fn effects(b: &Bound) -> Effects {
    let mut out = Effects { mode: b.entry.mode, ..Effects::default() };
    let mask = |code: u8, dwords: u8| (0..dwords).map(move |k| Reg::S(code + k));
    for w in &b.entry.writes {
        let target = b.target(w);
        w.value.walk(&mut |e| match e {
            Expr::Src(k) => out.reads.extend(regs(&b.src[*k]).into_iter().map(|r| (r, Why::Operand(b.entry.roles[*k])))),
            Expr::Old => out.reads.extend(target.iter().map(|&r| (r, Why::Old))),
            Expr::Masked(_) => {
                out.reads.extend(target.iter().map(|&r| (r, Why::Kept)));
                out.reads.extend(mask(EXEC, b.lanes).map(|r| (r, Why::WriteMask)));
            }
            Expr::FirstLane(_) | Expr::Ballot(_) => out.reads.extend(mask(EXEC, b.lanes).map(|r| (r, Why::Lanes))),
            Expr::Scc => out.reads.push((Reg::Scc, Why::Implicit)),
            Expr::Vcc => out.reads.extend(mask(VCC, b.mask_dwords()).map(|r| (r, Why::Implicit))),
            Expr::Exec => out.reads.extend(mask(EXEC, b.mask_dwords()).map(|r| (r, Why::Implicit))),
            Expr::Load(region, _) => {
                out.loads.push(*region);
                for k in 0..b.src.len() {
                    out.reads.extend(regs(&b.src[k]).into_iter().map(|r| (r, Why::Operand(b.entry.roles[k]))));
                }
            }
            _ => {}
        });
        out.writes.extend(target);
    }
    out
}
