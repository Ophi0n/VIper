//! The tests of the SMT encodings and what they decide. Each test that needs z3 says on
//! the process's error output that it is skipped where there is none (`smt::solver`).
//! `cargo test -p larp-shader smt -- --nocapture` prints every verdict and its time.

use std::time::Duration;

use super::harness::next;
use super::interp::pure;
use super::rules::{self, VALUES};
use super::smt::{Solver, Value, Verdict, solver};
use super::smt_expr::{Mode, decide, evaluate};
use super::smt_fp::{self, Against, Case, Denormals, FORMS, FmaForm, Form, Fusion, MODES, PROFILES, Profile, fma_case, legacy_case, mac_legacy_case, product_case, square_case, tests, wrong_tests, decide_tests};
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

/// The instantiations named in the expectations below.
const KEPT: (Mode, Profile) = (Mode::SPEC, Profile::d3d(Denormals::Preserve));
const FLUSHED: (Mode, Profile) = (Mode::TITLE, Profile::d3d(Denormals::Flush));
const BEFORE: (Mode, Profile) = (MODES[2], Profile::d3d(Denormals::Flush));
const KEPT_TESTS_FREE: (Mode, Profile) = (Mode::SPEC, Profile::d3d(Denormals::Tests(false)));
const FLUSHED_TESTS_FREE: (Mode, Profile) = (Mode::TITLE, Profile::d3d(Denormals::Tests(true)));

/// Decides `case` in `at` and says so; an unknown is never a pass.
fn decided(z3: &Solver, case: &Case, at: (Mode, Profile)) -> Verdict {
    let (v, took) = smt_fp::decide(z3, case, at.0, at.1);
    println!("{} | {} | {} | {took:.0?} | {v}", case.name, at.0.name(), at.1.name());
    assert!(!matches!(v, Verdict::Unknown(_) | Verdict::OutOfDomain(_)), "{} ({}, {}): {v}", case.name, at.0.name(), at.1.name());
    v
}

fn denormal(v: Option<Value>) -> bool {
    v.is_some_and(|v| v.word() & 0x7F80_0000 == 0 && v.word() & 0x007F_FFFF != 0)
}

/// The legacy product's forms against the console's `v_mul_legacy_f32`, as the title's
/// MODE and `spec.rs`'s have it, on hosts that keep or flush denormals:
///
/// - exact (`minabs`, `or`, a register by itself, a normal constant factor) where the
///   host treats denormals as the console's MODE does, and not where a zero test may read
///   a denormal another way than the product, nor where the console tests for zero before
///   it flushes;
/// - a constant factor that `float_value` finds finite and not zero but is a denormal:
///   exact with denormals kept, not with the title's MODE on a flushing host (the
///   console's product is +0, the host's `K x b` of a negative `b` is -0);
/// - `masked`, `fast` and the plain product of `LARP_FAST_LEGACY_MUL=1` never exact.
#[test]
fn the_legacy_product_forms_against_the_console() {
    let Some(z3) = solver("vir::smt_tests::the_legacy_product_forms_against_the_console") else { return };
    let exact = [product_case(), square_case(), legacy_case(Form::MinAbs), legacy_case(Form::Or), legacy_case(Form::ByConstant).under("(fp.isNormal (f s0))")];
    for case in &exact {
        for at in [KEPT, FLUSHED] {
            assert_eq!(decided(z3, case, at), Verdict::Proved, "{}", case.name);
        }
    }
    for case in &exact[2..4] {
        for at in [BEFORE, KEPT_TESTS_FREE, FLUSHED_TESTS_FREE] {
            let v = decided(z3, case, at);
            assert!(denormal(v.value("s0")) || denormal(v.value("s1")), "{}: {v}", case.name);
        }
    }
    let constant = legacy_case(Form::ByConstant);
    assert_eq!(decided(z3, &constant, KEPT), Verdict::Proved);
    let v = decided(z3, &constant, FLUSHED);
    assert!(denormal(v.value("s0")) && v.value("console") == Some(Value::Float(0)), "{v}");
    for case in [Form::Masked, Form::Fast, Form::Plain].map(legacy_case) {
        for at in [KEPT, FLUSHED] {
            assert!(matches!(decided(z3, &case, at), Verdict::Refuted(_)), "{}", case.name);
        }
    }
}

/// `v_fma_f32` against its forms: `fmad` is exact where the driver fuses FMad and not
/// where it does not (the counterexample has `fused` false); `fast` and `split` never.
/// `v_mac_legacy_f32` as `lower.rs` writes it is the table's reading (a product, then a
/// sum), not GFX10.3's fused one.
#[test]
fn the_multiply_add_forms_against_the_console() {
    let Some(z3) = solver("vir::smt_tests::the_multiply_add_forms_against_the_console") else { return };
    let fused = |at: (Mode, Profile)| (at.0, Profile { fmad: Fusion::Fused, ..at.1 });
    let fmad = fma_case(FmaForm::FMad);
    for at in [KEPT, FLUSHED] {
        assert_eq!(decided(z3, &fmad, fused(at)), Verdict::Proved);
        let v = decided(z3, &fmad, at);
        assert_eq!(v.value("fused!2"), Some(Value::Bool(false)), "{v}");
        for form in [FmaForm::Fast, FmaForm::Split] {
            assert!(matches!(decided(z3, &fma_case(form), at), Verdict::Refuted(_)), "{form:?}");
        }
        assert_eq!(decided(z3, &mac_legacy_case(false), at), Verdict::Proved);
        assert!(matches!(decided(z3, &mac_legacy_case(true), at), Verdict::Refuted(_)));
    }
}

/// `proofs.rs`: for every pair of facts as `Fact::new` makes them and every pair of
/// values they allow, the tests `tests` leaves give what the console gives where the host
/// treats denormals as its MODE does, and what the guard gives on a host that keeps or
/// flushes denormals everywhere. On a host that reads them one way in every operation
/// (the host `proofs.rs` states) the `or` guard is matched; the `minabs` one is not where
/// the host keeps denormal inputs and flushes denormal results: its minimum of a denormal
/// is flushed to +0 and the guard gives +0, the single compare left reads the denormal
/// and gives the product (which is the console's with denormals kept). A `tests` that
/// drops both tests where one factor is finite and not zero is refuted by a zero of the
/// other sign.
#[test]
fn the_proved_zero_tests_against_the_guard_and_the_console() {
    let Some(z3) = solver("vir::smt_tests::the_proved_zero_tests_against_the_guard_and_the_console") else { return };
    let say = |what: &str, (v, took): (Verdict, std::time::Duration)| {
        println!("{what} | {took:.0?} | {v}");
        assert!(!matches!(v, Verdict::Unknown(_) | Verdict::OutOfDomain(_)), "{what}: {v}");
        v
    };
    for form in [Form::MinAbs, Form::Or] {
        for denormals in [Denormals::Preserve, Denormals::Flush, Denormals::Uniform] {
            let what = format!("tests, {form:?}, against the guard, {}", Profile::d3d(denormals).name());
            let v = say(&what, decide_tests(z3, &what, tests, form, Against::Guard, Profile::d3d(denormals)));
            if form == Form::MinAbs && denormals == Denormals::Uniform {
                let keeps_and_flushes = v.value("din!1") == Some(Value::Bool(false)) && v.value("dout!2") == Some(Value::Bool(true));
                assert!(keeps_and_flushes && (denormal(v.value("s0")) || denormal(v.value("s1"))), "{v}");
                continue;
            }
            assert_eq!(v, Verdict::Proved, "{what}");
        }
        for at in [KEPT, FLUSHED] {
            let what = format!("tests, {form:?}, against the console ({}, {})", at.0.name(), at.1.name());
            assert_eq!(say(&what, decide_tests(z3, &what, tests, form, Against::Console(at.0), at.1)), Verdict::Proved);
        }
    }
    let v = say("wrong tests against the console", decide_tests(z3, "wrong tests", wrong_tests, Form::MinAbs, Against::Console(Mode::SPEC), KEPT.1));
    assert_eq!((v.value("want"), v.value("got")), (Some(Value::Float(0)), Some(Value::Float(0x8000_0000))), "{v}");
}

/// Every form in every instantiation, for `docs/viper/lab/preuves-smt.md`.
#[test]
#[ignore = "prints every form in every instantiation (several minutes; unknowns are printed, not failed)"]
fn every_form_in_every_instantiation() {
    let Some(z3) = solver("vir::smt_tests::every_form_in_every_instantiation") else { return };
    let mut cases = vec![product_case(), square_case()];
    cases.extend(FORMS.map(legacy_case));
    cases.push(legacy_case(Form::ByConstant).under("(fp.isNormal (f s0))"));
    cases.extend([FmaForm::FMad, FmaForm::Fast, FmaForm::Split].map(fma_case));
    cases.extend([mac_legacy_case(false), mac_legacy_case(true)]);
    for case in &cases {
        for mode in MODES {
            for profile in PROFILES {
                let (v, took) = smt_fp::decide(z3, case, mode, profile);
                println!("{} | {} | {} | {took:.0?} | {v}", case.name, mode.name(), profile.name());
            }
        }
    }
}
