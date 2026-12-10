//! The primitives: DXIL's integer and float operations as LLVM 3.7 and the `dx.op`
//! intrinsics define them, and the console operations a specification may use.
//!
//! What each means is `eval.rs` (concrete) and `encode.rs` (SMT-LIB), written once each and
//! held against each other by the tests. In short:
//!
//! - integers wrap; a shift by the width or more is poison (LLVM), so is anything computed
//!   from poison but the arm a `select` does not take;
//! - floats round to nearest even; denormals are kept or flushed as the side's [`Env`]
//!   says; a NaN result is a NaN (its payload the host's choice);
//! - `fneg` is LLVM 3.7's `fsub -0.0, x` (an arithmetic operation, flushed like one);
//!   `fabs` is `dx.op` FAbs, the sign cleared;
//! - `fmin`/`fmax` are `dx.op` FMin/FMax: a NaN operand gives the other, of two zeros of
//!   both signs either; `fmad` is `dx.op` FMad, fused or not as the host likes;
//! - `ubfe`, `ibfe`, `bfi` are `dx.op` Ubfe, Ibfe, Bfi with the D3D11 semantics (five bits
//!   of width and offset); operands here are (value, offset, width[, base]), DXIL's order
//!   is (width, offset, value[, base]);
//! - `firstbithi` counts from the top bit (D3D11 `firstbit_hi`), `firstbitlo` from the
//!   bottom, both -1 for no bit; `firstbitshi` looks for the first bit that differs from
//!   the sign;
//! - `fma` is a fused f32 multiply-add: the console has it, DXIL does not (its `Fma` is
//!   double precision only);
//! - `console.*` and `legacy_mul` are the console's, as `larp-shader/vir/spec.rs` states
//!   them: shifts by the low five bits, bit-field extracts of five-bit fields, 24-bit
//!   products, `v_min_f32`/`v_max_f32` (-0 below +0) and `v_mul_legacy_f32` (+0 where a
//!   factor is a zero, after MODE flushed the operands).
//!
//! [`Env`]: crate::eval::Env

use crate::ty::{ALL, Ty};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum IPred {
    Eq,
    Ne,
    Ult,
    Ule,
    Ugt,
    Uge,
    Slt,
    Sle,
    Sgt,
    Sge,
}

pub const IPREDS: [IPred; 10] = [
    IPred::Eq,
    IPred::Ne,
    IPred::Ult,
    IPred::Ule,
    IPred::Ugt,
    IPred::Uge,
    IPred::Slt,
    IPred::Sle,
    IPred::Sgt,
    IPred::Sge,
];

/// One of each pair a swap of operands turns into the other.
pub const CANONICAL_IPREDS: [IPred; 6] = [
    IPred::Eq,
    IPred::Ne,
    IPred::Ult,
    IPred::Ule,
    IPred::Slt,
    IPred::Sle,
];

impl IPred {
    pub fn name(self) -> &'static str {
        match self {
            IPred::Eq => "eq",
            IPred::Ne => "ne",
            IPred::Ult => "ult",
            IPred::Ule => "ule",
            IPred::Ugt => "ugt",
            IPred::Uge => "uge",
            IPred::Slt => "slt",
            IPred::Sle => "sle",
            IPred::Sgt => "sgt",
            IPred::Sge => "sge",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FPred {
    Oeq,
    One,
    Olt,
    Ole,
    Ogt,
    Oge,
    Ord,
    Uno,
    Ueq,
    Une,
    Ult,
    Ule,
    Ugt,
    Uge,
}

pub const FPREDS: [FPred; 14] = [
    FPred::Oeq,
    FPred::One,
    FPred::Olt,
    FPred::Ole,
    FPred::Ogt,
    FPred::Oge,
    FPred::Ord,
    FPred::Uno,
    FPred::Ueq,
    FPred::Une,
    FPred::Ult,
    FPred::Ule,
    FPred::Ugt,
    FPred::Uge,
];

pub const CANONICAL_FPREDS: [FPred; 10] = [
    FPred::Oeq,
    FPred::One,
    FPred::Olt,
    FPred::Ole,
    FPred::Ord,
    FPred::Uno,
    FPred::Ueq,
    FPred::Une,
    FPred::Ult,
    FPred::Ule,
];

impl FPred {
    pub fn name(self) -> &'static str {
        match self {
            FPred::Oeq => "oeq",
            FPred::One => "one",
            FPred::Olt => "olt",
            FPred::Ole => "ole",
            FPred::Ogt => "ogt",
            FPred::Oge => "oge",
            FPred::Ord => "ord",
            FPred::Uno => "uno",
            FPred::Ueq => "ueq",
            FPred::Une => "une",
            FPred::Ult => "ult",
            FPred::Ule => "ule",
            FPred::Ugt => "ugt",
            FPred::Uge => "uge",
        }
    }

    /// (less, equal, greater, unordered): which outcomes of a comparison make it hold.
    pub fn holds(self) -> (bool, bool, bool, bool) {
        match self {
            FPred::Oeq => (false, true, false, false),
            FPred::One => (true, false, true, false),
            FPred::Olt => (true, false, false, false),
            FPred::Ole => (true, true, false, false),
            FPred::Ogt => (false, false, true, false),
            FPred::Oge => (false, true, true, false),
            FPred::Ord => (true, true, true, false),
            FPred::Uno => (false, false, false, true),
            FPred::Ueq => (false, true, false, true),
            FPred::Une => (true, false, true, true),
            FPred::Ult => (true, false, false, true),
            FPred::Ule => (true, true, false, true),
            FPred::Ugt => (false, false, true, true),
            FPred::Uge => (false, true, true, true),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Op {
    Add,
    Sub,
    Mul,
    And,
    Or,
    Xor,
    Not,
    Shl,
    LShr,
    AShr,
    UMin,
    UMax,
    SMin,
    SMax,
    ICmp(IPred),
    Select,
    ZExt,
    SExt,
    Trunc,
    Ubfe,
    Ibfe,
    Bfi,
    Countbits,
    FirstbitLo,
    FirstbitHi,
    FirstbitSHi,
    UMad,
    FAdd,
    FSub,
    FMul,
    FNeg,
    FAbs,
    Fma,
    FMad,
    FMin,
    FMax,
    FCmp(FPred),
    Bitcast,
    LegacyMul,
    CFMin,
    CFMax,
    CShl,
    CLShr,
    CAShr,
    CBfeU,
    CBfeI,
    Mul24U,
    Mul24I,
}

const SIMPLE: [Op; 46] = [
    Op::Add,
    Op::Sub,
    Op::Mul,
    Op::And,
    Op::Or,
    Op::Xor,
    Op::Not,
    Op::Shl,
    Op::LShr,
    Op::AShr,
    Op::UMin,
    Op::UMax,
    Op::SMin,
    Op::SMax,
    Op::Select,
    Op::ZExt,
    Op::SExt,
    Op::Trunc,
    Op::Ubfe,
    Op::Ibfe,
    Op::Bfi,
    Op::Countbits,
    Op::FirstbitLo,
    Op::FirstbitHi,
    Op::FirstbitSHi,
    Op::UMad,
    Op::FAdd,
    Op::FSub,
    Op::FMul,
    Op::FNeg,
    Op::FAbs,
    Op::Fma,
    Op::FMad,
    Op::FMin,
    Op::FMax,
    Op::Bitcast,
    Op::LegacyMul,
    Op::CFMin,
    Op::CFMax,
    Op::CShl,
    Op::CLShr,
    Op::CAShr,
    Op::CBfeU,
    Op::CBfeI,
    Op::Mul24U,
    Op::Mul24I,
];

/// Every operation, comparisons with each predicate.
pub fn all() -> Vec<Op> {
    let mut ops = SIMPLE.to_vec();
    ops.extend(IPREDS.map(Op::ICmp));
    ops.extend(FPREDS.map(Op::FCmp));
    ops
}

const INTS: [Ty; 3] = [Ty::I16, Ty::I32, Ty::I64];
const LOGIC: [Ty; 4] = [Ty::I1, Ty::I16, Ty::I32, Ty::I64];

impl Op {
    pub fn name(self) -> String {
        match self {
            Op::ICmp(p) => format!("icmp.{}", p.name()),
            Op::FCmp(p) => format!("fcmp.{}", p.name()),
            other => other.simple_name().to_string(),
        }
    }

    fn simple_name(self) -> &'static str {
        match self {
            Op::Add => "add",
            Op::Sub => "sub",
            Op::Mul => "mul",
            Op::And => "and",
            Op::Or => "or",
            Op::Xor => "xor",
            Op::Not => "not",
            Op::Shl => "shl",
            Op::LShr => "lshr",
            Op::AShr => "ashr",
            Op::UMin => "umin",
            Op::UMax => "umax",
            Op::SMin => "smin",
            Op::SMax => "smax",
            Op::Select => "select",
            Op::ZExt => "zext",
            Op::SExt => "sext",
            Op::Trunc => "trunc",
            Op::Ubfe => "ubfe",
            Op::Ibfe => "ibfe",
            Op::Bfi => "bfi",
            Op::Countbits => "countbits",
            Op::FirstbitLo => "firstbitlo",
            Op::FirstbitHi => "firstbithi",
            Op::FirstbitSHi => "firstbitshi",
            Op::UMad => "umad",
            Op::FAdd => "fadd",
            Op::FSub => "fsub",
            Op::FMul => "fmul",
            Op::FNeg => "fneg",
            Op::FAbs => "fabs",
            Op::Fma => "fma",
            Op::FMad => "fmad",
            Op::FMin => "fmin",
            Op::FMax => "fmax",
            Op::Bitcast => "bitcast",
            Op::LegacyMul => "legacy_mul",
            Op::CFMin => "console.fmin",
            Op::CFMax => "console.fmax",
            Op::CShl => "console.shl",
            Op::CLShr => "console.lshr",
            Op::CAShr => "console.ashr",
            Op::CBfeU => "console.bfe_u32",
            Op::CBfeI => "console.bfe_i32",
            Op::Mul24U => "console.mul_u32_u24",
            Op::Mul24I => "console.mul_i32_i24",
            Op::ICmp(_) | Op::FCmp(_) => unreachable!("named with their predicate"),
        }
    }

    pub fn parse(name: &str) -> Option<Op> {
        all().into_iter().find(|op| op.name() == name)
    }

    /// The operation's result type is not its operands': written in the text (`zext:i32`).
    pub fn casts(self) -> bool {
        matches!(self, Op::ZExt | Op::SExt | Op::Trunc | Op::Bitcast)
    }

    pub fn arity(self) -> usize {
        match self {
            Op::Not
            | Op::ZExt
            | Op::SExt
            | Op::Trunc
            | Op::Countbits
            | Op::FirstbitLo
            | Op::FirstbitHi
            | Op::FirstbitSHi
            | Op::FNeg
            | Op::FAbs
            | Op::Bitcast => 1,
            Op::Select
            | Op::Ubfe
            | Op::Ibfe
            | Op::UMad
            | Op::Fma
            | Op::FMad
            | Op::CBfeU
            | Op::CBfeI => 3,
            Op::Bfi => 4,
            _ => 2,
        }
    }

    /// The (operand types, result type) the operation takes over the types `universe`.
    pub fn instances(self, universe: &[Ty]) -> Vec<(Vec<Ty>, Ty)> {
        let i32s = |n: usize| (vec![Ty::I32; n], Ty::I32);
        let f32s = |n: usize| (vec![Ty::F32; n], Ty::F32);
        let all: Vec<(Vec<Ty>, Ty)> = match self {
            Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Shl
            | Op::LShr
            | Op::AShr
            | Op::UMin
            | Op::UMax
            | Op::SMin
            | Op::SMax => INTS.iter().map(|&t| (vec![t, t], t)).collect(),
            Op::And | Op::Or | Op::Xor => LOGIC.iter().map(|&t| (vec![t, t], t)).collect(),
            Op::Not => LOGIC.iter().map(|&t| (vec![t], t)).collect(),
            Op::UMad => INTS.iter().map(|&t| (vec![t, t, t], t)).collect(),
            Op::ICmp(_) => INTS.iter().map(|&t| (vec![t, t], Ty::I1)).collect(),
            Op::Select => ALL.iter().map(|&t| (vec![Ty::I1, t, t], t)).collect(),
            Op::ZExt | Op::SExt => widenings().collect(),
            Op::Trunc => widenings().map(|(from, to)| (vec![to], from[0])).collect(),
            Op::Ubfe | Op::Ibfe | Op::CBfeU | Op::CBfeI => vec![i32s(3)],
            Op::Bfi => vec![i32s(4)],
            Op::Countbits | Op::FirstbitLo | Op::FirstbitHi | Op::FirstbitSHi => vec![i32s(1)],
            Op::CShl | Op::CLShr | Op::CAShr | Op::Mul24U | Op::Mul24I => vec![i32s(2)],
            Op::FAdd
            | Op::FSub
            | Op::FMul
            | Op::FMin
            | Op::FMax
            | Op::LegacyMul
            | Op::CFMin
            | Op::CFMax => vec![f32s(2)],
            Op::FNeg | Op::FAbs => vec![f32s(1)],
            Op::Fma | Op::FMad => vec![f32s(3)],
            Op::FCmp(_) => vec![(vec![Ty::F32, Ty::F32], Ty::I1)],
            Op::Bitcast => vec![(vec![Ty::F32], Ty::I32), (vec![Ty::I32], Ty::F32)],
        };
        all.into_iter()
            .filter(|(args, ret)| {
                universe.contains(ret) && args.iter().all(|t| universe.contains(t))
            })
            .collect()
    }

    /// Whether the operation applies to `args` and gives `ret`.
    pub fn types(self, args: &[Ty], ret: Ty) -> bool {
        self.instances(&ALL)
            .iter()
            .any(|(a, r)| a == args && *r == ret)
    }

    /// The two operands may be swapped.
    pub fn commutative(self) -> bool {
        matches!(
            self,
            Op::Add
                | Op::Mul
                | Op::And
                | Op::Or
                | Op::Xor
                | Op::UMin
                | Op::UMax
                | Op::SMin
                | Op::SMax
                | Op::ICmp(IPred::Eq | IPred::Ne)
                | Op::FAdd
                | Op::FMul
                | Op::FMin
                | Op::FMax
                | Op::FCmp(
                    FPred::Oeq | FPred::One | FPred::Ord | FPred::Uno | FPred::Ueq | FPred::Une
                )
                | Op::LegacyMul
                | Op::CFMin
                | Op::CFMax
                | Op::Mul24U
                | Op::Mul24I
        )
    }

    /// The first two of three operands may be swapped (the factors of a multiply-add).
    pub fn commutes_first_two(self) -> bool {
        matches!(self, Op::UMad | Op::Fma | Op::FMad)
    }

    /// A console operation, or one DXIL does not have for f32: a specification may use it,
    /// a target may not.
    pub fn console_only(self) -> bool {
        matches!(
            self,
            Op::Fma
                | Op::LegacyMul
                | Op::CFMin
                | Op::CFMax
                | Op::CShl
                | Op::CLShr
                | Op::CAShr
                | Op::CBfeU
                | Op::CBfeI
                | Op::Mul24U
                | Op::Mul24I
        )
    }

    /// The `dx.op` opcode of an intrinsic (a specialised operation).
    pub fn dx_op(self) -> Option<u32> {
        Some(match self {
            Op::FAbs => 6,
            Op::Countbits => 31,
            Op::FirstbitLo => 32,
            Op::FirstbitHi => 33,
            Op::FirstbitSHi => 34,
            Op::FMax => 35,
            Op::FMin => 36,
            Op::SMax => 37,
            Op::SMin => 38,
            Op::UMax => 39,
            Op::UMin => 40,
            Op::FMad => 46,
            Op::UMad => 49,
            Op::Ibfe => 51,
            Op::Ubfe => 52,
            Op::Bfi => 53,
            _ => return None,
        })
    }

    pub fn is_float_arith(self) -> bool {
        matches!(
            self,
            Op::FAdd
                | Op::FSub
                | Op::FMul
                | Op::Fma
                | Op::FMad
                | Op::FMin
                | Op::FMax
                | Op::FCmp(_)
                | Op::LegacyMul
                | Op::CFMin
                | Op::CFMax
        )
    }
}

/// (`[from]`, to) for every integer widening.
fn widenings() -> impl Iterator<Item = (Vec<Ty>, Ty)> {
    LOGIC.into_iter().flat_map(|from| {
        INTS.into_iter()
            .filter(move |to| to.bits() > from.bits())
            .map(move |to| (vec![from], to))
    })
}

impl std::fmt::Display for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_reads_back() {
        for op in all() {
            assert_eq!(Op::parse(&op.name()), Some(op), "{op:?}");
            assert!(!op.instances(&ALL).is_empty(), "{op:?} has no instance");
            for (args, _) in op.instances(&ALL) {
                assert_eq!(args.len(), op.arity(), "{op:?}");
            }
        }
    }

    #[test]
    fn instances_stay_in_the_universe() {
        let universe = [Ty::I1, Ty::I32];
        assert_eq!(Op::ZExt.instances(&universe), vec![(vec![Ty::I1], Ty::I32)]);
        assert_eq!(
            Op::Trunc.instances(&[Ty::I16, Ty::I64]),
            vec![(vec![Ty::I64], Ty::I16)]
        );
        assert!(Op::FAdd.instances(&universe).is_empty());
        assert!(Op::ICmp(IPred::Ult).types(&[Ty::I64, Ty::I64], Ty::I1));
    }
}
