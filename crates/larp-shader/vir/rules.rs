//! Rewrite rules over the expression language, checked before they may be used: `lhs` may
//! be emitted as `rhs` where the rule's facts hold of the operands.
//!
//! The check is in the spirit of Alive, without its solver: both sides are evaluated by
//! the table's own primitives ([`super::interp::pure`]) on every tuple of [`VALUES`], then
//! on seeded random tuples, and must give the same bits. This is testing, not proof: "no
//! counterexample in N cases" says nothing of the cases not tried (a rule wrong for one
//! payload of NaN among 2^23 passes). An SMT-backed checker would decide each rule over
//! all 2^(32 n) inputs with the float theory, state the undefined cases of the target
//! (a fast-math product's poison) instead of picking a reading of them, and give the
//! smallest counterexample by a metric rather than by enumeration order.

use super::harness::next;
use super::interp::pure;
use super::spec::{Bin, Cond, Expr, Num, Tri, Un};

/// What a rule requires of an operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fact {
    /// Operand `k` is a float constant that is finite and not zero.
    FiniteNonZero(usize),
    /// Operand `k` is never a zero nor a denormal (which a host may read as a zero); an
    /// infinity or a NaN it may be.
    NeverTiny(usize),
    /// Operand `k` has its sign bit clear wherever it is a number: +0 and +inf are.
    Clean(usize),
    /// Operand `k` is a number, and not an infinite one.
    Finite(usize),
}

impl Fact {
    fn holds(self, env: &[u32]) -> bool {
        let x = |k: usize| f32::from_bits(env[k]);
        match self {
            Fact::FiniteNonZero(k) => x(k).is_finite() && x(k) != 0.0,
            Fact::NeverTiny(k) => x(k).is_nan() || x(k).abs() >= f32::MIN_POSITIVE,
            Fact::Clean(k) => x(k).is_nan() || x(k).is_sign_positive(),
            Fact::Finite(k) => x(k).is_finite(),
        }
    }
}

pub struct Rule {
    pub name: &'static str,
    /// How many operands (`Src` leaves) the two sides are over.
    pub operands: usize,
    pub lhs: Expr,
    pub rhs: Expr,
    pub facts: Vec<Fact>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Not refuted in this many cases that meet the facts.
    NoCounterexample(usize),
    /// The first refutation in the order of trial: tuples of [`VALUES`] in their order
    /// (plainest values first), then random tuples.
    Counterexample { operands: Vec<u32>, lhs: u32, rhs: u32 },
}

/// The values every rule is tried on, plainest first: zeros, ones, small numbers,
/// denormals, the least normal, the largest float, infinities, NaNs (quiet, signalling,
/// with a payload and a sign), the integers' extremes.
pub const VALUES: [u32; 20] = [
    0,
    0x8000_0000,
    0x3F80_0000,
    0xBF80_0000,
    0x4000_0000,
    0x3F00_0000,
    1,
    0x8000_0001,
    0x007F_FFFF,
    0x0080_0000,
    0x7F7F_FFFF,
    0xFF7F_FFFF,
    0x7F80_0000,
    0xFF80_0000,
    0x7FC0_0000,
    0x7F80_0001,
    0xFFC1_2345,
    0x7FFF_FFFF,
    0xFFFF_FFFF,
    0x0000_0020,
];

/// Tries `rule` on every tuple of [`VALUES`] and on `random` seeded tuples.
pub fn check(rule: &Rule, random: usize) -> Verdict {
    let n = rule.operands;
    let special = (0..VALUES.len().pow(n as u32)).map(|i| (0..n).map(|k| VALUES[i / VALUES.len().pow(k as u32) % VALUES.len()]).collect::<Vec<u32>>());
    let mut seed = 0x2545_F491;
    // (a random operand is a special value one time in four, so that mixed tuples are tried)
    let mut draw = move || match next(&mut seed) % 4 {
        0 => VALUES[next(&mut seed) as usize % VALUES.len()],
        _ => next(&mut seed),
    };
    let random = (0..random).map(|_| (0..n).map(|_| draw()).collect::<Vec<u32>>()).collect::<Vec<_>>();
    let mut tried = 0;
    for operands in special.chain(random).filter(|env| rule.facts.iter().all(|f| f.holds(env))) {
        let (lhs, rhs) = (pure(&rule.lhs, &operands), pure(&rule.rhs, &operands));
        if lhs != rhs {
            return Verdict::Counterexample { operands, lhs, rhs };
        }
        tried += 1;
    }
    Verdict::NoCounterexample(tried)
}

type E = Box<Expr>;

fn a() -> E {
    Box::new(Expr::Src(0))
}
fn b() -> E {
    Box::new(Expr::Src(1))
}
fn zero() -> E {
    Box::new(Expr::Imm(0))
}
fn bin(op: Bin, x: E, y: E) -> E {
    Box::new(Expr::Bin(op, x, y))
}
fn is_zero(x: E) -> E {
    Box::new(Expr::Cmp(Cond::Eq, Num::F32, x, zero()))
}
fn select(c: E, t: E, f: E) -> E {
    Box::new(Expr::Select(c, t, f))
}
fn abs(x: E) -> E {
    Box::new(Expr::Un(Un::FAbs, x))
}

/// The rules of this proof of concept, each with whether it must hold: the four forms of
/// `LARP_LEGACY_MUL_FORM` (`lower.rs` `legacy_mul`), its two shortcuts, two rules that
/// are wrong on purpose, the zero tests `LARP_LEGACY_MUL_PROOFS` leaves out
/// (`bitcode/proofs.rs` `tests`) with the weaker rules it must not take, and the forms
/// of `LARP_FMA_FORM` against the console's fused multiply-add.
pub fn rules() -> Vec<(Rule, bool)> {
    use Fact::{Clean, Finite, NeverTiny};
    let legacy = || *bin(Bin::LegacyMul, a(), b());
    let product = || bin(Bin::FMul, a(), b());
    let one_compare = |of: E| select(is_zero(of), zero(), product());
    let rule = |name, operands, lhs, rhs: E, facts| Rule { name, operands, lhs, rhs: *rhs, facts };
    let c = || Box::new(Expr::Src(2));
    let fused = || Expr::Tri(Tri::Fma, a(), b(), c());
    let mut proofs = vec![
        (rule("legacy product of factors that are never zero: no test", 2, legacy(), product(), vec![NeverTiny(0), NeverTiny(1)]), true),
        (rule("legacy product by a factor that is never zero: the other's test", 2, legacy(), one_compare(b()), vec![NeverTiny(0)]), true),
        (rule("legacy product of non-negative finite factors: no test", 2, legacy(), product(), vec![Clean(0), Finite(0), Clean(1), Finite(1)]), true),
        (rule("legacy product of a non-negative finite factor by a non-negative one: the first's test", 2, legacy(), one_compare(a()), vec![Clean(0), Finite(0), Clean(1)]), true),
        (rule("legacy product of a positive finite factor never zero by a non-negative one: no test", 2, legacy(), product(), vec![NeverTiny(0), Clean(0), Finite(0), Clean(1)]), true),
        (rule("wrong: finite factors of any sign need no test", 2, legacy(), product(), vec![Finite(0), Finite(1)]), false),
        (rule("wrong: non-negative factors need no test, infinite or not", 2, legacy(), product(), vec![Clean(0), Clean(1)]), false),
        (rule("wrong: a factor that is never zero leaves no test at all", 2, legacy(), product(), vec![NeverTiny(0)]), false),
        (rule("wrong: a non-negative factor by a finite one needs the first's test only", 2, legacy(), one_compare(a()), vec![Clean(0), Finite(1)]), false),
        (rule("wrong: a positive factor never zero by a non-negative one needs no test, infinite or not", 2, legacy(), product(), vec![NeverTiny(0), Clean(0), Clean(1)]), false),
        // `LARP_FAST_LEGACY_MUL=guarded` (the plain product where no factor comes from
        // an operation that makes infinities): of finite factors, the legacy product
        // but for the sign of a zero; of any factors, not even that (0 x inf).
        (rule("guarded: the plain product of finite factors is the legacy one but for a zero's sign", 2, Expr::Un(Un::FAbs, Box::new(legacy())), abs(product()), vec![Finite(0), Finite(1)]), true),
        (rule("wrong: guarded: the plain product is the legacy one but for a zero's sign", 2, Expr::Un(Un::FAbs, Box::new(legacy())), abs(product()), vec![]), false),
        // `LARP_FMA_FORM`: a product then a sum (`split`, and what a driver that does not
        // fuse makes of `fmad`) is not the console's fused multiply-add.
        (rule("wrong: a fused multiply-add is a product then a sum", 3, fused(), bin(Bin::FAdd, product(), c()), vec![]), false),
        (rule("wrong: a fused multiply-add of finite numbers is a product then a sum", 3, fused(), bin(Bin::FAdd, product(), c()), vec![Finite(0), Finite(1), Finite(2)]), false),
    ];
    let mut rules = vec![
        (rule("legacy product, form `or`", 2, legacy(), select(bin(Bin::Or, is_zero(a()), is_zero(b())), zero(), product()), vec![]), true),
        (rule("legacy product, form `minabs`", 2, legacy(), select(is_zero(bin(Bin::FMin, abs(a()), abs(b()))), zero(), product()), vec![]), true),
        (rule("legacy product, form `masked`", 2, legacy(), bin(Bin::FMul, select(is_zero(b()), zero(), a()), select(is_zero(a()), zero(), b())), vec![]), false),
        // (the plain product is the kindest reading of a product with every fast-math flag)
        (rule("legacy product, form `fast`", 2, legacy(), product(), vec![]), false),
        (rule("legacy product by a finite constant other than zero", 2, legacy(), select(is_zero(b()), zero(), product()), vec![Fact::FiniteNonZero(0)]), true),
        (rule("legacy product of a value by itself", 1, *bin(Bin::LegacyMul, a(), a()), bin(Bin::FMul, a(), a()), vec![]), true),
        (rule("wrong: the constant shortcut without its fact", 2, legacy(), select(is_zero(b()), zero(), product()), vec![]), false),
        (rule("wrong: a minimum as a compare and a select", 2, *bin(Bin::FMin, a(), b()), select(Box::new(Expr::Cmp(Cond::Lt, Num::F32, a(), b())), a(), b()), vec![]), false),
    ];
    rules.append(&mut proofs);
    rules
}
