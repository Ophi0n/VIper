//! The tests of the SMT encodings and what they decide. Each test that needs z3 says on
//! the process's error output that it is skipped where there is none (`smt::solver`).
//! `cargo test -p larp-shader smt -- --nocapture` prints every verdict and its time.

use std::time::Duration;

use super::harness::next;
use super::interp::pure;
use super::rules::{self, VALUES};
use super::smt::{Verdict, solver};
use super::smt_expr::{Mode, decide, evaluate};
use super::spec::{Bin, Cond, Expr, Num, Tri, Un};

fn src(k: usize) -> Box<Expr> {
    Box::new(Expr::Src(k))
}

/// Every primitive of `spec.rs` over operands `Src(0)` to `Src(n - 1)`, by name, with `n`.
fn primitives() -> Vec<(String, Expr, usize)> {
    use Bin::*;
    use Cond::*;
    let un = [Un::FAbs, Un::FromI32, Un::FromU32, Un::ToI32, Un::ToU32, Un::Low, Un::F32ToF16, Un::F16ToF32];
    let bin = [Add, Sub, Mul, And, Or, Xor, AndNot, Shl, Shr, Sar, MinI, MaxI, MinU, MaxU, FAdd, FSub, FMul, LegacyMul, FMin, FMax, WithLow];
    let conds = [Lt, Eq, Le, Gt, Lg, Ge, O, U, Nge, Nlg, Ngt, Nle, Neq, Nlt];
    let mut all: Vec<(String, Expr, usize)> = Vec::new();
    all.extend(un.map(|op| (format!("{op:?}"), Expr::Un(op, src(0)), 1)));
    all.extend(bin.map(|op| (format!("{op:?}"), Expr::Bin(op, src(0), src(1)), 2)));
    all.extend([Tri::Fma, Tri::BfeU, Tri::BfeI].map(|op| (format!("{op:?}"), Expr::Tri(op, src(0), src(1), src(2)), 3)));
    for num in [Num::F32, Num::I32, Num::U32] {
        all.extend(conds.map(|c| (format!("Cmp {c:?} {num:?}"), Expr::Cmp(c, num, src(0), src(1)), 2)));
    }
    all.push(("Select".into(), Expr::Select(src(0), src(1), src(2)), 3));
    all
}

/// Operand tuples of `n` words: every pair of [`VALUES`] (with a third that runs through
/// them), then `random` tuples of which one word in four is a special value and every
/// other tuple has small second and third words (shift counts, field bounds).
fn cases(n: usize, random: usize) -> Vec<Vec<u32>> {
    let m = VALUES.len();
    let special = (0..m * m).map(|i| [VALUES[i / m], VALUES[i % m], VALUES[(i / 7) % m]][..n].to_vec());
    let mut seed = 0x2545_F491;
    let mut out: Vec<Vec<u32>> = if n == 1 { VALUES.iter().map(|&x| vec![x]).collect() } else { special.collect() };
    for i in 0..random {
        let small = if i % 2 == 1 { 63 } else { !0 };
        let tuple = (0..n).map(|k| match next(&mut seed) % 4 {
            0 => VALUES[next(&mut seed) as usize % m],
            _ if k > 0 => next(&mut seed) & small,
            _ => next(&mut seed),
        });
        out.push(tuple.collect());
    }
    out
}

/// The encoding of every primitive gives, for each operand tuple tried, the word
/// `interp.rs` gives: zeros, infinities, NaNs with payloads and signs, denormals, the
/// largest float, the integers' extremes, and random words.
#[test]
fn the_encoding_of_each_primitive_is_the_interpreters() {
    let Some(z3) = solver("vir::smt_tests::the_encoding_of_each_primitive_is_the_interpreters") else { return };
    let (mut tried, mut took) = (0, Duration::ZERO);
    for (name, e, n) in primitives() {
        let envs = cases(n, 300);
        let start = std::time::Instant::now();
        let got = evaluate(z3, &name, &e, Mode::SPEC, &envs).unwrap_or_else(|why| panic!("{why}"));
        took += start.elapsed();
        for (env, got) in envs.iter().zip(got) {
            assert_eq!(got, pure(&e, env), "{name} of {env:#010x?}: the encoding gives {got:#010x}");
            tried += 1;
        }
    }
    println!("{} primitives, {tried} operand tuples, all as interp.rs, in {took:.1?}", primitives().len());
}

/// Every rule of `rules.rs`, decided over all inputs: its facts hold of some operands, and
/// it is proved where it is said to hold, refuted where it is said not to (the model's
/// counterexample run through `interp.rs` gives the same two words). The enumeration of
/// `rules::check` agrees with each.
#[test]
fn the_rules_are_decided_at_full_width() {
    let Some(z3) = solver("vir::smt_tests::the_rules_are_decided_at_full_width") else { return };
    let (mut proved, mut refuted, mut took) = (0, 0, Duration::ZERO);
    for (rule, holds) in rules::rules() {
        let d = decide(z3, &rule);
        took += d.took;
        println!("{:<100} {} ({:.0?})", d.name, d.verdict, d.took);
        assert!(d.applies.is_some(), "{}: {}", d.name, d.verdict);
        let tried = matches!(rules::check(&rule, 2000), rules::Verdict::NoCounterexample(_));
        match (&d.verdict, holds) {
            (Verdict::Proved, true) => proved += 1,
            (Verdict::Refuted(_), false) => {
                let env: Vec<u32> = (0..rule.operands).map(|k| d.verdict.value(&format!("s{k}")).expect("an operand").word()).collect();
                let (lhs, rhs) = (pure(&rule.lhs, &env), pure(&rule.rhs, &env));
                assert_ne!(lhs, rhs, "{}: the model's counterexample {env:#010x?} is none for interp.rs", d.name);
                assert_eq!([d.verdict.value("lhs"), d.verdict.value("rhs")].map(|v| v.expect("a side").word()), [lhs, rhs], "{}", d.name);
                refuted += 1;
            }
            (v, _) => panic!("{}: {v}, said to {}", d.name, if holds { "hold" } else { "fail" }),
        }
        assert!(tried || !holds, "{}: proved, yet the enumeration has a counterexample", d.name);
    }
    println!("{} rules: {proved} proved, {refuted} refuted, 0 unknown, 0 out of domain, in {took:.1?}", proved + refuted);
}

/// A rule over an expression the encoding does not state is out of its domain, and so is
/// one whose facts never hold together (true by vacuity, as Crocus's first question
/// finds): neither is proved.
#[test]
fn rules_out_of_the_encoding_or_never_applied_are_not_proved() {
    let Some(z3) = solver("vir::smt_tests::rules_out_of_the_encoding_or_never_applied_are_not_proved") else { return };
    let rule = rules::Rule { name: "a write under EXEC is its value", operands: 1, lhs: Expr::Masked(src(0)), rhs: Expr::Src(0), facts: Vec::new() };
    assert!(matches!(decide(z3, &rule).verdict, Verdict::OutOfDomain(why) if why.contains("Masked")));
    let wrong = rules::rules().into_iter().find(|(_, holds)| !holds).expect("a wrong rule").0;
    let never = super::smt_expr::decide_under(z3, &wrong, "(and (fp.isNaN (f s0)) (fp.isNormal (f s0)))");
    assert!(never.applies.is_none() && matches!(never.verdict, Verdict::OutOfDomain(ref why) if why.contains("vacuity")), "{}", never.verdict);
}
