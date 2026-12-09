//! The language instruction semantics are written in ([`Entry`]), and an entry bound to
//! one decoded instruction ([`Bound`]).
//!
//! An entry says what an opcode reads (its explicit operands, each with a [`Role`]; the
//! implicit ones as leaves of its expressions: [`Expr::Exec`], [`Expr::Old`],
//! [`Expr::Scc`], [`Expr::Vcc`]), what it writes ([`Write`]) and the value of each write
//! as an [`Expr`] over primitive operations whose meaning is fixed here, once.
//!
//! The primitives, on 32-bit words unless said otherwise:
//!
//! - integers wrap; shifts take the low five bits of their amount;
//! - floats are IEEE binary32, rounded to nearest even, denormals kept. An operation
//!   that gives a NaN gives its first NaN operand quieted, or `0x7FC0_0000` when it has
//!   none. The hardware's NaN payloads are not public: this is the harness's convention,
//!   stated, not verified. MODE can change rounding and flush denormals; an entry that
//!   depends on it says so ([`Entry::mode`]) and the tools refuse any other MODE;
//! - [`Bin::LegacyMul`]: +0 when either factor is a zero of either sign, whatever the
//!   other is (infinity and NaN included); else the product;
//! - [`Tri::Fma`]: fused, one rounding;
//! - [`Bin::FMin`], [`Bin::FMax`]: a NaN operand gives the other operand (as it is: two
//!   NaNs give the second); of zeros of both signs the minimum is -0, the maximum +0;
//! - [`Un::ToU32`], [`Un::ToI32`]: toward zero, saturating, 0 for a NaN;
//! - [`Un::FromU32`], [`Un::FromI32`]: to nearest even;
//! - [`Un::F32ToF16`]: to nearest even, overflow to infinity, a NaN keeps the top of its
//!   payload, quieted; [`Un::F16ToF32`] is exact;
//! - [`Tri::BfeU`], [`Tri::BfeI`]: five bits of the offset, five of the width; width 0
//!   gives 0; a signed field that runs past bit 31 extends from bit 31;
//! - compares: the float conditions named `n..` hold for unordered operands, `u` too;
//!   the others do not.

use crate::gfx10::{Fields, Instruction, NULL, Operand};
use crate::ir::Reg;

use super::types::Class;

/// What an explicit operand is used as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// A number: of the lane in a vector instruction (a scalar source is broadcast), of
    /// the wave in a scalar one.
    Value,
    /// One bit per lane.
    Mask,
    /// A 64-bit address in a scalar register pair.
    Address,
    /// A buffer descriptor in four scalar registers.
    Descriptor,
}

/// Whether an entry's expressions are evaluated once a wave or once a lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Domain {
    Wave,
    Lane,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Un {
    FAbs,
    FromI32,
    FromU32,
    ToI32,
    ToU32,
    /// The low half of a word.
    Low,
    F32ToF16,
    F16ToF32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bin {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    AndNot,
    Shl,
    Shr,
    Sar,
    MinI,
    MaxI,
    MinU,
    MaxU,
    FAdd,
    FSub,
    FMul,
    LegacyMul,
    FMin,
    FMax,
    /// The first operand with its low half replaced by the second (a half).
    WithLow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tri {
    Fma,
    BfeU,
    BfeI,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cond {
    Lt,
    Eq,
    Le,
    Gt,
    /// Less or greater: for integers, not equal.
    Lg,
    Ge,
    O,
    U,
    Nge,
    Nlg,
    Ngt,
    Nle,
    Neq,
    Nlt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Num {
    F32,
    I32,
    U32,
}

/// Memory a load reads, by kind. Each kind names what must hold of the host for two
/// reads of one address to give one value ([`Region::precondition`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Region {
    /// The address a scalar load computes: which of the kinds below it is depends on
    /// where the address comes from (resource tracking says, not the opcode).
    ByAddress,
    /// A table of descriptors or a descriptor heap.
    Table,
    /// Constant data in the program's own code.
    Code,
    /// Title memory at an address no root parameter gives.
    TitleMemory,
    /// A buffer through a descriptor.
    Buffer,
    /// Memory the thread group shares (LDS). No entry reads it yet.
    #[allow(dead_code)]
    GroupShared,
}

/// A fact about the host or the program that a proof may rest on. None is assumed: the
/// caller declares the ones that hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Precondition {
    /// No shader writes a descriptor table or heap, and the host writes none while a
    /// list that reads it runs.
    TablesStandStill,
    /// No entry of the host's page directory that a list reads changes between the
    /// list's submission and its end. The host does not give this today.
    DirectoryStandsStill,
    /// The program holds no instruction that may write a buffer (a store, an atomic, or
    /// an instruction the table does not describe).
    NoBufferWrite,
    /// Never holds: lanes write group-shared memory in an order the program does not fix.
    Never,
}

impl Region {
    /// What makes a load of this region repeatable; `None`: always.
    pub fn precondition(self) -> Option<Precondition> {
        match self {
            Region::Code => None,
            Region::Table => Some(Precondition::TablesStandStill),
            Region::TitleMemory => Some(Precondition::DirectoryStandsStill),
            Region::Buffer => Some(Precondition::NoBufferWrite),
            Region::ByAddress | Region::GroupShared => Some(Precondition::Never),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// Explicit operand `k`, read as its role says.
    Src(usize),
    /// The destination's value before the instruction.
    Old,
    Scc,
    Vcc,
    Exec,
    Imm(u32),
    Un(Un, Box<Expr>),
    Bin(Bin, Box<Expr>, Box<Expr>),
    Tri(Tri, Box<Expr>, Box<Expr>, Box<Expr>),
    Cmp(Cond, Num, Box<Expr>, Box<Expr>),
    /// The second where the boolean holds, else the third.
    Select(Box<Expr>, Box<Expr>, Box<Expr>),
    /// A vector write: the value in the lanes EXEC holds, the old value in the others.
    /// Reads EXEC as the write mask and the destination's old value.
    Masked(Box<Expr>),
    /// A Wave number in every lane.
    Broadcast(Box<Expr>),
    /// The Lane number of the first lane EXEC holds, of lane 0 when it holds none. Reads
    /// EXEC as data.
    FirstLane(Box<Expr>),
    /// A Wave number read as a mask.
    AsMask(Box<Expr>),
    /// A mask read as a Wave number.
    MaskWord(Box<Expr>),
    /// The lane's bit of a mask.
    MaskBit(Box<Expr>),
    /// Whether a mask holds any lane.
    Any(Box<Expr>),
    /// The mask of the lanes EXEC holds where the Lane boolean holds; clear elsewhere.
    /// Reads EXEC as data.
    Ballot(Box<Expr>),
    /// The lanes of both masks.
    Both(Box<Expr>, Box<Expr>),
    /// Dword `k` at the address the instruction's memory operands give: operand 0 (an
    /// [`Role::Address`], or the base in a [`Role::Descriptor`]) plus the immediate
    /// offset plus operand 1, the two low bits of the sum ignored. Through a descriptor,
    /// zero outside its `num_records` bytes.
    Load(Region, u8),
}

/// Where a write goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dst {
    /// Dword `k` of the explicit destination; of a mask, the whole of it.
    Operand(u8),
    /// The second destination (a carry out).
    Carry,
    Scc,
    Exec,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Write {
    pub dst: Dst,
    pub class: Class,
    pub value: Expr,
}

/// How an entry's semantics were confronted with a public source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// The source says otherwise.
    Differs,
    /// Nothing public was found, or what was found does not settle it.
    Unverified,
    /// The source implies the semantics (a selection pattern, a rewrite) without
    /// stating the value.
    Consistent,
    /// The source states the semantics and the entry says the same.
    Verified,
}

/// One public source's word on an entry, paraphrased (no text or code is copied).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cite {
    pub source: &'static str,
    pub place: &'static str,
    pub says: &'static str,
    pub status: Status,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: &'static str,
    pub domain: Domain,
    pub roles: Vec<Role>,
    /// In the order they are committed; every value is computed before any is written.
    pub writes: Vec<Write>,
    /// Reads MODE (rounding, denormals).
    pub mode: bool,
    /// Dwords of the masks named implicitly (EXEC, VCC); `None`: as wide as the wave.
    pub mask_dwords: Option<u8>,
    pub cites: Vec<Cite>,
    /// What of the entry no source read settles.
    pub open: &'static str,
}

impl Entry {
    pub fn status(&self) -> Status {
        self.cites.iter().map(|c| c.status).max().unwrap_or(Status::Unverified)
    }
}

impl Expr {
    /// `self` with every operand leaf `Src(k)` replaced by `f(k)`.
    pub fn with_sources(&self, f: &mut dyn FnMut(usize) -> Expr) -> Expr {
        let mut g = |e: &Expr| Box::new(e.with_sources(f));
        match self {
            Expr::Src(k) => f(*k),
            Expr::Old | Expr::Scc | Expr::Vcc | Expr::Exec | Expr::Imm(_) | Expr::Load(..) => self.clone(),
            Expr::Un(op, a) => Expr::Un(*op, g(a)),
            Expr::Bin(op, a, b) => Expr::Bin(*op, g(a), g(b)),
            Expr::Tri(op, a, b, c) => Expr::Tri(*op, g(a), g(b), g(c)),
            Expr::Cmp(c, n, a, b) => Expr::Cmp(*c, *n, g(a), g(b)),
            Expr::Select(c, t, e) => Expr::Select(g(c), g(t), g(e)),
            Expr::Masked(a) => Expr::Masked(g(a)),
            Expr::Broadcast(a) => Expr::Broadcast(g(a)),
            Expr::FirstLane(a) => Expr::FirstLane(g(a)),
            Expr::AsMask(a) => Expr::AsMask(g(a)),
            Expr::MaskWord(a) => Expr::MaskWord(g(a)),
            Expr::MaskBit(a) => Expr::MaskBit(g(a)),
            Expr::Any(a) => Expr::Any(g(a)),
            Expr::Ballot(a) => Expr::Ballot(g(a)),
            Expr::Both(a, b) => Expr::Both(g(a), g(b)),
        }
    }

    /// Calls `f` on every node.
    pub fn walk(&self, f: &mut dyn FnMut(&Expr)) {
        f(self);
        match self {
            Expr::Un(_, a)
            | Expr::Masked(a)
            | Expr::Broadcast(a)
            | Expr::FirstLane(a)
            | Expr::AsMask(a)
            | Expr::MaskWord(a)
            | Expr::MaskBit(a)
            | Expr::Any(a)
            | Expr::Ballot(a) => a.walk(f),
            Expr::Bin(_, a, b) | Expr::Cmp(_, _, a, b) | Expr::Both(a, b) => {
                a.walk(f);
                b.walk(f);
            }
            Expr::Tri(_, a, b, c) | Expr::Select(a, b, c) => {
                a.walk(f);
                b.walk(f);
                c.walk(f);
            }
            Expr::Src(_) | Expr::Old | Expr::Scc | Expr::Vcc | Expr::Exec | Expr::Imm(_) | Expr::Load(..) => {}
        }
    }
}

/// An entry and the operands of one instruction it describes.
#[derive(Debug, Clone)]
pub struct Bound {
    pub entry: &'static Entry,
    pub src: Vec<Operand>,
    pub dst: Option<Operand>,
    pub carry: Option<Operand>,
    /// SMEM's immediate offset.
    pub offset: i32,
    /// Dwords of a wave's mask.
    pub lanes: u8,
}

pub const VCC: u8 = 106;
pub const EXEC: u8 = 126;

/// The register dwords of an operand.
pub fn regs(op: &Operand) -> Vec<Reg> {
    match *op {
        Operand::Scalar { code, .. } if code == NULL => Vec::new(),
        Operand::Scalar { code, dwords } => (0..dwords).map(|k| Reg::S(code + k)).collect(),
        Operand::Vector { reg, dwords } => (0..dwords).map(|k| Reg::V(reg + k)).collect(),
        _ => Vec::new(),
    }
}

impl Bound {
    /// Dwords of the masks the entry names implicitly.
    pub fn mask_dwords(&self) -> u8 {
        self.entry.mask_dwords.unwrap_or(self.lanes)
    }

    /// The registers a write goes to: of a mask, every dword of the destination.
    pub fn target(&self, w: &Write) -> Vec<Reg> {
        match (w.dst, &self.dst) {
            (Dst::Scc, _) => vec![Reg::Scc],
            (Dst::Exec, _) => (0..self.mask_dwords()).map(|k| Reg::S(EXEC + k)).collect(),
            (Dst::Carry, _) => self.carry.as_ref().map_or_else(Vec::new, regs),
            (Dst::Operand(_), Some(d)) if w.class == Class::Mask => regs(d),
            (Dst::Operand(k), Some(d)) => regs(d).get(usize::from(k)).copied().into_iter().collect(),
            (Dst::Operand(_), None) => Vec::new(),
        }
    }
}

/// The entry of `inst` bound to its operands, or why the table does not describe it: no
/// entry, an operand modifier, or a source the entry's roles do not cover.
pub fn bind(inst: &Instruction, wave64: bool) -> Result<Bound, &'static str> {
    let entry = inst.name().and_then(super::table::entry).ok_or("no table entry")?;
    let bound = |src: Vec<Operand>, dst, carry, offset| Bound { entry, src, dst, carry, offset, lanes: 1 + u8::from(wave64) };
    let b = match inst.fields(wave64) {
        Fields::Valu(v) => {
            let plain = v.neg == 0 && v.abs == 0 && v.neg_hi == 0 && v.opsel == 0 && v.opsel_hi == 0 && !v.clamp && v.omod == 0;
            if !plain || v.sdwa.is_some() || v.dpp.is_some() {
                return Err("an operand modifier");
            }
            bound(v.src, v.dst, v.carry, 0)
        }
        Fields::Sop { dst, src, imm: None } => bound(src, dst, None, 0),
        Fields::Smem { data, base, offset, soffset, .. } => bound(vec![base, soffset], data, None, offset),
        _ => return Err("an encoding the table does not cover"),
    };
    if b.src.len() != entry.roles.len() {
        return Err("operands the entry does not name");
    }
    // A special source (VCCZ, EXECZ, SCC, LDS_DIRECT) or an attribute is no register and no number.
    if b.src.iter().any(|op| matches!(op, Operand::Const(249..) | Operand::Attr { .. })) {
        return Err("a special source");
    }
    Ok(b)
}
