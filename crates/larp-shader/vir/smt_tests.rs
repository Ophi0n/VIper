//! The tests of the SMT encodings and what they decide. Each test that needs z3 says on
//! the process's error output that it is skipped where there is none (`smt::solver`).
//! `cargo test -p larp-shader smt -- --nocapture` prints every verdict and its time.

use std::time::Duration;

use crate::native::ModeBits;

use super::enc::{self, k, v};
use super::harness::{self, Built, next};
use super::interp::pure;
use super::rules::{self, VALUES};
use super::smt::{Solver, Value, Verdict, solver};
use super::smt_expr::{Mode, Nan, decide, evaluate};
use super::smt_fp::{self, Against, Case, Denormals, Host, FORMS, FmaForm, Form, Fusion, MODES, PROFILES, Profile, decide_tests, fma_case, legacy_case, mac_legacy_case, product_case, square_case, tests, wrong_tests};
use super::smt_tv::{self, Program};
use super::spec::{Bin, Cond, Expr, Num, Tri, Un};

fn src(k: usize) -> Box<Expr> {
    Box::new(Expr::Src(k))
}

/// Every primitive of `spec.rs` over operands `Src(0)` to `Src(n - 1)`, by name, with `n`.
fn primitives() -> Vec<(String, Expr, usize)> {
    use Bin::*;
    use Cond::*;
    let un = [
        Un::FAbs,
        Un::FromI32,
        Un::FromU32,
        Un::ToI32,
        Un::ToU32,
        Un::Low,
        Un::F32ToF16,
        Un::F32ToF16Rtz,
        Un::F16ToF32,
        Un::Floor,
        Un::Ceil,
        Un::Trunc,
        Un::Rndne,
        Un::Fract,
        Un::Rcp,
        Un::Clamp,
        Un::Popcount,
        Un::BitRev,
        Un::Ffbh,
        Un::Ffbl,
        Un::FfbhI,
    ];
    let bin = [Add, Sub, Mul, And, Or, Xor, AndNot, Shl, Shr, Sar, MinI, MaxI, MinU, MaxU, FAdd, FSub, FMul, LegacyMul, FMin, FMax, WithLow, MulHiU, MulHiI, Omod];
    let conds = [Lt, Eq, Le, Gt, Lg, Ge, O, U, Nge, Nlg, Ngt, Nle, Neq, Nlt];
    let mut all: Vec<(String, Expr, usize)> = Vec::new();
    all.extend(un.map(|op| (format!("{op:?}"), Expr::Un(op, src(0)), 1)));
    all.extend(bin.map(|op| (format!("{op:?}"), Expr::Bin(op, src(0), src(1)), 2)));
    all.extend([Tri::Fma, Tri::BfeU, Tri::BfeI, Tri::Perm, Tri::FMed3].map(|op| (format!("{op:?}"), Expr::Tri(op, src(0), src(1), src(2)), 3)));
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

/// The NaN rules and the output modifier on numbers. Under the harness's convention a
/// product of 0 and infinity is 0x7FC00000 and a signalling NaN comes out quieted, under
/// the rule rocjitsu declares of captures 0xFFC00000 and the NaN unchanged; of two NaNs
/// `v_min_f32` gives the second, or the first. The output modifier changes nothing where
/// MODE keeps output denormals or sets IEEE, and doubles where it flushes them, a -0 made
/// +0 (AMD's guide, 6.2.2).
#[test]
fn the_nan_rules_and_the_output_modifier() {
    let Some(z3) = solver("vir::smt_tests::the_nan_rules_and_the_output_modifier") else { return };
    let captured = Mode { nan: Nan::Captured, ..Mode::SPEC };
    let at = |e: &Expr, mode: Mode, envs: &[&[u32]]| evaluate(z3, "nan rules", e, mode, &envs.iter().map(|x| x.to_vec()).collect::<Vec<_>>()).expect("values");
    let product = Expr::Bin(Bin::FMul, src(0), src(1));
    let nans: [&[u32]; 2] = [&[0, 0x7F80_0000], &[0x7F80_0001, 0x3F80_0000]];
    assert_eq!(at(&product, Mode::SPEC, &nans), [0x7FC0_0000, 0x7FC0_0001]);
    assert_eq!(at(&product, captured, &nans), [0xFFC0_0000, 0x7F80_0001]);
    let least = Expr::Bin(Bin::FMin, src(0), src(1));
    assert_eq!(at(&least, Mode::SPEC, &[&[0x7FC0_0000, 0x7F80_0001]]), [0x7F80_0001]);
    assert_eq!(at(&least, captured, &[&[0x7FC0_0000, 0x7F80_0001]]), [0x7FC0_0000]);
    let doubled = Expr::Bin(Bin::Omod, src(0), Box::new(Expr::Imm(0x4000_0000)));
    let values: [&[u32]; 3] = [&[0x3F80_0000], &[0x8000_0000], &[0x3F40_0000]];
    assert_eq!(at(&doubled, Mode::SPEC, &values), [0x3F80_0000, 0x8000_0000, 0x3F40_0000]);
    assert_eq!(at(&doubled, Mode { ieee: true, ..Mode::TITLE }, &values), [0x3F80_0000, 0x8000_0000, 0x3F40_0000]);
    assert_eq!(at(&doubled, Mode::TITLE, &values), [0x4000_0000, 0, 0x3FC0_0000]);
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

fn body(parts: &[(&str, u32, &[u32])]) -> Vec<u32> {
    parts.iter().flat_map(|(name, dst, src)| enc::words(name, *dst, src, 0)).collect()
}

/// Validates `p` in `at` and says so; an unknown is never a pass.
fn validated(z3: &Solver, p: &Program, at: (Mode, Profile)) -> Verdict {
    let (v, took) = smt_tv::validate(z3, p, at.0, at.1);
    println!("{} | {} | {} | {took:.0?} | {v}", p.name, at.0.name(), at.1.name());
    assert!(!matches!(v, Verdict::Unknown(_) | Verdict::OutOfDomain(_)), "{} ({}, {}): {v}", p.name, at.0.name(), at.1.name());
    v
}

/// Both sides of `p` on numbers against the interpreters of the tests.
fn held_against_the_interpreters(z3: &Solver, p: &Program, console: bool) {
    let n = smt_tv::against_the_interpreters(z3, p, &harness::worlds(4), console).unwrap_or_else(|why| panic!("{why}"));
    println!("{}: {n} stored values as dxil.rs{} has them", p.name, if console { " and console.rs" } else { "" });
}

/// Column `column` of `p`'s module is, for every input, the form `written` of
/// `smt_fp`, on hosts that keep and that flush denormals.
fn as_written(z3: &Solver, p: &Program, column: usize, written: impl Fn(&mut Host, &[String]) -> String) {
    for denormals in [Denormals::Preserve, Denormals::Flush] {
        let profile = Profile::fixed(denormals);
        let (v, took) = smt_tv::as_written(z3, p, column, profile, &written);
        println!("{} v{} as written | {} | {took:.0?} | {v}", p.name, 8 + column, profile.name());
        assert_eq!(v, Verdict::Proved, "{} v{} ({})", p.name, 8 + column, profile.name());
    }
}

/// The legacy products the shipped translator makes, read from its module: the fixture
/// of `difftest` (the minimum of magnitudes, a constant 2.0, a register by itself, and
/// `v_mul_f32`), and with `LARP_LEGACY_MUL_PROOFS` the products by factors `proofs.rs`
/// knows something of. Exact where the host treats denormals as the console's MODE
/// does, not where each operation may decide. Each module's reading agrees with
/// `dxil.rs`, and the console side with `console.rs`, on the special values and random
/// ones.
#[test]
fn the_translated_legacy_products_are_validated() {
    let Some(z3) = solver("vir::smt_tests::the_translated_legacy_products_are_validated") else { return };
    let fixture = Program::new("legacy_mul fixture", harness::fixture("legacy_mul"));
    let was = crate::emit::lower::TEST_LEGACY_MUL_PROOFS.replace(Some(true));
    let never_zero = body(&[
        ("v_max_f32", 4, &[244, v(1)]),
        ("v_cvt_f32_u32", 5, &[v(3)]),
        ("v_sub_f32", 6, &[245, v(5)]),
        ("v_mul_legacy_f32", 8, &[v(4), v(2)]),
        ("v_mul_legacy_f32", 9, &[v(5), v(4)]),
        ("v_mul_legacy_f32", 10, &[v(6), v(1)]),
        ("v_mul_legacy_f32", 11, &[v(6), v(5)]),
    ]);
    let proved = Program::new("legacy products by what is never zero, with LARP_LEGACY_MUL_PROOFS", never_zero);
    crate::emit::lower::TEST_LEGACY_MUL_PROOFS.set(was);
    assert_eq!(proved.module.legacy_proofs, [0, 4, 0, 0]);
    for p in [&fixture, &proved] {
        for at in [KEPT, FLUSHED] {
            assert_eq!(validated(z3, p, at), Verdict::Proved, "{}", p.name);
        }
        assert!(matches!(validated(z3, p, (Mode::SPEC, Profile::d3d(Denormals::Any))), Verdict::Refuted(_)));
        held_against_the_interpreters(z3, p, true);
    }
    as_written(z3, &fixture, 0, |h, x| smt_fp::legacy(h, Form::MinAbs, &x[0], &x[1]));
    as_written(z3, &fixture, 1, |h, x| smt_fp::legacy(h, Form::ByConstant, "(f #x40000000)", &x[0]));
    as_written(z3, &fixture, 2, |h, x| h.arith("fp.mul", &[&x[2], &x[2]], 0));
    as_written(z3, &fixture, 3, |h, x| h.arith("fp.mul", &[&x[0], &x[1]], 0));
}

/// `v_mul_legacy_f32 v8, 1, v2`: the inline integer 1 is the denormal 2^-149. The
/// lowering took the shortcut of a constant factor for it (only `v2` tested), which with
/// the title's MODE on a flushing host gave `+0 x v2`, -0 for a negative `v2`, where the
/// console gives +0 (finding F1). It now takes the shortcut for normal constants only:
/// the denormal keeps the general guard, `min(|1|, |v2|) == 0`, which is exact with
/// denormals kept and with the title's MODE, and wrong only if the console tests for zero
/// before it flushes (hypothesis C2 inverted, which no source read supports).
#[test]
fn a_legacy_product_by_a_denormal_constant_is_exact_with_the_titles_mode() {
    let Some(z3) = solver("vir::smt_tests::a_legacy_product_by_a_denormal_constant_is_exact_with_the_titles_mode") else { return };
    let p = Program::new("legacy product by the denormal 1", body(&[("v_mul_legacy_f32", 8, &[k(1), v(2)])]));
    for at in [KEPT, FLUSHED] {
        assert_eq!(validated(z3, &p, at), Verdict::Proved);
    }
    let v = validated(z3, &p, BEFORE);
    assert!(matches!(v, Verdict::Refuted(_)) && v.value("console8") != Some(Value::Float(0)), "{v}");
    held_against_the_interpreters(z3, &p, true);
    as_written(z3, &p, 0, |h, x| smt_fp::legacy(h, Form::MinAbs, "(f #x00000001)", &x[1]));
}

/// `v_cndmask_b32 v8, -v1, abs(v2), s20` and `v_mov_b32 v9, -|v1|` (VOP3): moves whose
/// modifiers the console applies to the sign bit (finding T5, where the lowering wrote
/// `-0 - x`, which a flushing host makes -0 of a denormal and which leaves a NaN's sign to
/// the host). The module stores the console's bits, compared bit for bit.
fn moves_with_modifiers() -> Program {
    let m = enc::Mods { neg: 1, abs: 2, ..enc::Mods::default() };
    let moves = [
        enc::vop3("v_cmp_gt_u32", 20, &[v(3), v(1)], enc::Mods::default()),
        enc::vop3("v_cndmask_b32", 8, &[v(1), v(2), 20], m),
        enc::vop3("v_mov_b32", 9, &[v(1)], enc::Mods { neg: 1, abs: 1, ..m }),
    ];
    let mut p = Program::new("moves with source modifiers", moves.concat());
    p.floats = [false; 4];
    p
}

/// T5, fixed, on numbers: a denormal keeps its bits, a NaN's sign is flipped.
#[test]
fn the_modifiers_of_a_move_move_the_sign_bit() {
    let p = moves_with_modifiers();
    let n = harness::THREADS as usize;
    let cases = [(0x007F_FFFFu32, 0xFFFF_FFFFu32, 0u32), (0x7FFF_FFFF, 0x8000_0001, 0), (0xFFC0_0001, 0x807F_FFFF, u32::MAX), (0x0000_0001, 0xFF80_0000, u32::MAX)];
    let mut columns = vec![0; 3 * n];
    for (lane, (a, b, c)) in cases.iter().enumerate() {
        (columns[lane], columns[n + lane], columns[2 * n + lane]) = (*a, *b, *c);
    }
    let world = harness::World { constants: [0; 4], input: enc::bytes(&columns), output: enc::bytes(&vec![0xDEAD_BEEF; (harness::OUTPUTS + 1) * n]) };
    let out = harness::run_host(&p.module, &p.shader, &world, n);
    for (lane, &(a, b, c)) in cases.iter().enumerate() {
        let picked = if c > a { b & 0x7FFF_FFFF } else { a ^ 0x8000_0000 };
        assert_eq!(harness::dword(&out.output, lane), picked, "v_cndmask_b32 of {a:#010x}, {b:#010x}");
        assert_eq!(harness::dword(&out.output, n + lane), a | 0x8000_0000, "v_mov_b32 -|{a:#010x}|");
    }
}

/// T5, fixed: the moves are proved bit for bit under both MODEs.
#[test]
fn the_modifiers_of_a_move_are_exact() {
    let Some(z3) = solver("vir::smt_tests::the_modifiers_of_a_move_are_exact") else { return };
    let p = moves_with_modifiers();
    for at in [KEPT, FLUSHED] {
        assert_eq!(validated(z3, &p, at), Verdict::Proved);
    }
}

/// The fix of F1 without a solver: a denormal constant factor keeps the guard's minimum
/// of magnitudes (`dx.op` FMin), a normal one is tested by a single compare of the other.
#[test]
fn a_denormal_constant_factor_keeps_its_guard() {
    let minimum = |factor: u32| {
        let p = Program::new("legacy product by a constant", body(&[("v_mul_legacy_f32", 8, &[factor, v(2)])]));
        p.module.stats(crate::emit::bitcode::stats::Assumptions::default()).calls.get("binary.f32#36").copied().unwrap_or(0)
    };
    assert_eq!(minimum(k(1)), 1, "the denormal 1 keeps its guard");
    assert_eq!(minimum(k(64)), 1, "the denormal 64 keeps its guard");
    assert_eq!(minimum(244), 0, "2.0 is tested by one compare of the other factor");
}

/// `v_fma_f32` and `v_fmac_f32` in each `LARP_FMA_FORM`, and `v_mac_legacy_f32`, read
/// from the modules: `fmad` exact only where the host fuses FMad; `split` and `fast`
/// never; `v_mac_legacy_f32` the table's (a product, then a sum).
#[test]
fn the_translated_multiply_adds_are_validated() {
    use crate::emit::lower::{FmaForm as Lowered, TEST_FMA_FORM};
    let Some(z3) = solver("vir::smt_tests::the_translated_multiply_adds_are_validated") else { return };
    let fused = body(&[("v_fma_f32", 8, &[v(1), v(2), v(3)]), ("v_mov_b32", 9, &[v(3)]), ("v_fmac_f32", 9, &[v(1), v(2)])]);
    for form in [Lowered::FMad, Lowered::Split, Lowered::Fast] {
        let was = TEST_FMA_FORM.replace(Some(form));
        let p = Program::new(&format!("v_fma_f32 and v_fmac_f32, {form:?}"), fused.clone());
        TEST_FMA_FORM.set(was);
        assert!(matches!(validated(z3, &p, KEPT), Verdict::Refuted(_)), "{form:?}");
        held_against_the_interpreters(z3, &p, false);
        let written = match form {
            Lowered::FMad => FmaForm::FMad,
            Lowered::Split => FmaForm::Split,
            Lowered::Fast => FmaForm::Fast,
            Lowered::Exact => FmaForm::Exact,
        };
        for column in [0, 1] {
            as_written(z3, &p, column, |h, x| smt_fp::fma(h, written, &x[0], &x[1], &x[2]));
        }
        if form == Lowered::FMad {
            for at in [KEPT, FLUSHED] {
                assert_eq!(validated(z3, &p, (at.0, Profile { fmad: Fusion::Fused, ..at.1 })), Verdict::Proved);
            }
        }
    }
    let mac = Program::new("v_mac_legacy_f32", body(&[("v_mov_b32", 10, &[v(3)]), ("v_mac_legacy_f32", 10, &[v(1), v(2)])]));
    for at in [KEPT, FLUSHED] {
        assert_eq!(validated(z3, &mac, at), Verdict::Proved);
    }
    held_against_the_interpreters(z3, &mac, false);
    as_written(z3, &mac, 2, |h, x| {
        let m = smt_fp::legacy(h, Form::MinAbs, &x[0], &x[1]);
        h.arith("fp.add", &[&m, &x[2]], 0)
    });
}

const NAMED: &str = "emit::vir::smt_tests::the_forms_the_environment_names_are_validated";

/// The forms `LARP_LEGACY_MUL_FORM` and `LARP_FAST_LEGACY_MUL` name, each translated in a
/// process of its own (a process reads them once): `or` exact as `minabs` is; `masked`,
/// `fast`, the plain product (`1`) and `guarded` not, even where the host treats
/// denormals as the console's MODE does.
#[test]
fn the_forms_the_environment_names_are_validated() {
    let Some(z3) = solver(NAMED) else { return };
    let settings = [("LARP_LEGACY_MUL_FORM", "or"), ("LARP_LEGACY_MUL_FORM", "masked"), ("LARP_LEGACY_MUL_FORM", "fast"), ("LARP_FAST_LEGACY_MUL", "1"), ("LARP_FAST_LEGACY_MUL", "guarded")];
    for setting in settings {
        if harness::alone(NAMED, &[setting]) {
            return validate_the_named_form(z3);
        }
    }
}

fn validate_the_named_form(z3: &Solver) {
    let named = ["LARP_LEGACY_MUL_FORM", "LARP_FAST_LEGACY_MUL"].map(|k| std::env::var(k).map(|v| format!("{k}={v}")));
    let setting = named.into_iter().flatten().next().expect("a form named");
    let p = Program::new(&format!("legacy product of two registers, {setting}"), body(&[("v_mul_legacy_f32", 8, &[v(1), v(2)])]));
    for at in [KEPT, FLUSHED] {
        let v = validated(z3, &p, at);
        assert_eq!(v == Verdict::Proved, setting == "LARP_LEGACY_MUL_FORM=or", "{setting}: {v}");
    }
    held_against_the_interpreters(z3, &p, true);
    let form = match setting.as_str() {
        "LARP_LEGACY_MUL_FORM=or" => Form::Or,
        "LARP_LEGACY_MUL_FORM=masked" => Form::Masked,
        "LARP_LEGACY_MUL_FORM=fast" => Form::Fast,
        _ => Form::Plain,
    };
    as_written(z3, &p, 0, |h, x| smt_fp::legacy(h, form, &x[0], &x[1]));
}

/// Uniformity by self-composition against `scalar.rs`, on the straight-line fixtures, the
/// counterexamples of the review of `scalar.rs` that are straight-line, and fragments
/// whose values are uniform for a reason no rule of `scalar.rs` states (`v1 - v1`, a
/// first-lane read of a uniform value under a mask). `scalar.rs` never proves a value the
/// solver refutes; what the solver proves beyond it is listed.
#[test]
fn uniformity_by_self_composition_against_scalar_rs() {
    use super::spec::Precondition;
    let Some(z3) = solver("vir::smt_tests::uniformity_by_self_composition_against_scalar_rs") else { return };
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0x5555_5555);
    let uniform = [w("v_mov_b32", 4, &[0]), w("v_mov_b32", 5, &[1])].concat();
    let mut programs: Vec<(String, Vec<u32>)> = ["legacy_mul", "bfe", "f16", "alu", "first_lane", "memory_load"].map(|f| (f.to_string(), harness::fixture(f))).to_vec();
    programs.extend([
        ("an accumulator's old destination".to_string(), [uniform.clone(), w("v_cvt_f32_u32", 6, &[v(0)]), w("v_fmac_f32", 6, &[v(4), v(5)]), w("v_mov_b32", 7, &[2]), w("v_fmac_f32", 7, &[v(4), v(5)])].concat()),
        ("a number taken as a mask".to_string(), [uniform.clone(), w("s_mov_b32", 16, &[enc::LIT]), w("v_cndmask_b32", 6, &[v(4), v(5), 16])].concat()),
        ("EXEC as data".to_string(), w("v_mov_b32", 6, &[enc::EXEC])),
        ("v1 - v1".to_string(), w("v_sub_nc_u32", 6, &[v(1), v(1)])),
        ("first lanes".to_string(), [uniform.clone(), w("v_readfirstlane_b32", 16, &[v(1)]), w("v_cmp_gt_u32", 0, &[v(1), v(2)]), w("s_and_saveexec_b32", 20, &[enc::VCC]), w("v_readfirstlane_b32", 17, &[v(4)]), w("v_readfirstlane_b32", 18, &[v(1)])].concat()),
    ]);
    let (mut same, mut more_all) = (0, Vec::new());
    for (name, body) in programs {
        let b = Built::new(&body, false);
        let (agree, unsound, more) = super::smt_uniform::against_scalar(z3, &b, &[Precondition::TablesStandStill]).unwrap_or_else(|why| panic!("{name}: {why}"));
        println!("{name}: {agree} values decided alike; beyond scalar.rs: {more:?}");
        assert_eq!(unsound, Vec::<String>::new(), "{name}");
        same += agree;
        more_all.extend(more.into_iter().map(|m| format!("{name}: {m}")));
    }
    println!("{same} values decided alike, {} proved beyond scalar.rs", more_all.len());
    assert!(more_all.iter().any(|m| m.starts_with("v1 - v1")), "{more_all:?}");
}

/// `v_add_f32 v8, v1, v2 mul:2` and `v_mul_f32 v9, v1, v2 div:2`.
fn scaled_f32() -> Vec<u32> {
    let m = |omod| enc::Mods { omod, ..enc::Mods::default() };
    [enc::vop3("v_add_f32", 8, &[v(1), v(2)], m(1)), enc::vop3("v_mul_f32", 9, &[v(1), v(2)], m(3))].concat()
}

/// [`scaled_f32`] and `v_cvt_f16_f32 v10, v1 mul:2`.
fn scaled_body() -> Vec<u32> {
    let half = [enc::words("v_mov_b32", 10, &[k(0)], 0), enc::vop3("v_cvt_f16_f32", 10, &[v(1)], enc::Mods { omod: 1, ..enc::Mods::default() })];
    [scaled_f32(), half.concat()].concat()
}

/// [`scaled_body`] under `settings`.
fn scaled(settings: &[(&str, &str)]) -> Program {
    let mut p = Program::translated("results with an output modifier", scaled_body(), settings);
    p.floats = [true, true, false, false];
    p
}

/// What `p` stores in `v8` to `v10`, a thread for each of `cases` (`v1`, `v2`).
fn stored(p: &Program, cases: &[(u32, u32)]) -> Vec<[u32; 3]> {
    let n = harness::THREADS as usize;
    let mut columns = vec![0; 3 * n];
    for (lane, (a, b)) in cases.iter().enumerate() {
        (columns[lane], columns[n + lane]) = (*a, *b);
    }
    let world = harness::World { constants: [0; 4], input: enc::bytes(&columns), output: enc::bytes(&vec![0xDEAD_BEEF; (harness::OUTPUTS + 1) * n]) };
    let out = harness::run_host(&p.module, &p.shader, &world, n);
    (0..cases.len()).map(|lane| [0, 1, 2].map(|c| harness::dword(&out.output, c * n + lane))).collect()
}

/// -0 and -0, 1 and 1, 1 and -0.
const SCALED_CASES: [(u32, u32); 3] = [(0x8000_0000, 0x8000_0000), (0x3F80_0000, 0x3F80_0000), (0x3F80_0000, 0x8000_0000)];

/// OMOD as the RDNA 2 captures and the guide have it under the title's MODE: an f32
/// result scaled, a zero made +0 (`-0 + -0 mul:2` is +0); an f16 result unscaled (the
/// title keeps f16 denormals). `LARP_OMOD=always` scales everything and keeps the sign of
/// a zero.
#[test]
fn the_output_modifier_follows_the_titles_mode() {
    let guide = stored(&scaled(&[]), &SCALED_CASES);
    assert_eq!(guide, [[0, 0, 0x8000], [0x4080_0000, 0x3F00_0000, 0x3C00], [0x4000_0000, 0, 0x3C00]]);
    let always = stored(&scaled(&[("LARP_OMOD", "always")]), &SCALED_CASES);
    assert_eq!(always, [[0x8000_0000, 0, 0x8000], [0x4080_0000, 0x3F00_0000, 0x4000], [0x4000_0000, 0x8000_0000, 0x4000]]);
}

/// OMOD under the program's own MODE bits: IEEE set, or the output denormals of the
/// result's type kept, leave a result as it is; FLOAT_MODE flushing f16 output denormals
/// scales an f16 result after its rounding, a zero made +0.
#[test]
fn the_output_modifier_follows_the_programs_mode() {
    let under = |mode: ModeBits| stored(&Program::under("results with an output modifier", scaled_body(), mode), &SCALED_CASES);
    let unscaled = [[0x8000_0000, 0, 0x8000], [0x4000_0000, 0x3F80_0000, 0x3C00], [0x3F80_0000, 0x8000_0000, 0x3C00]];
    assert_eq!(under(ModeBits { ieee: Some(true), ..ModeBits::TITLE }), unscaled);
    assert_eq!(under(ModeBits { ieee: Some(true), float: 0x00, ..ModeBits::TITLE }), unscaled);
    assert_eq!(under(ModeBits { float: 0xF0, ..ModeBits::TITLE }), unscaled);
    assert_eq!(under(ModeBits { ieee: Some(false), ..ModeBits::TITLE }), stored(&scaled(&[]), &SCALED_CASES));
    assert_eq!(under(ModeBits { float: 0x00, ..ModeBits::TITLE }), [[0, 0, 0], [0x4080_0000, 0x3F00_0000, 0x4000], [0x4000_0000, 0, 0x4000]]);
    assert_eq!(under(ModeBits { float: 0x20, ..ModeBits::TITLE }), [[0x8000_0000, 0, 0], [0x4000_0000, 0x3F80_0000, 0x4000], [0x3F80_0000, 0x8000_0000, 0x4000]]);
}

/// `v_add_f32 v8, v1, v2 clamp` and `v_mul_f32 v9, v1, v2 clamp`.
fn clamped_f32() -> Vec<u32> {
    let m = enc::Mods { clamp: true, ..enc::Mods::default() };
    [enc::vop3("v_add_f32", 8, &[v(1), v(2)], m), enc::vop3("v_mul_f32", 9, &[v(1), v(2)], m)].concat()
}

/// [`clamped_f32`] and `v_cvt_f16_f32 v10, v1 clamp`, as a program starting with `mode`.
fn clamped(mode: ModeBits) -> Program {
    let half = [enc::words("v_mov_b32", 10, &[k(0)], 0), enc::vop3("v_cvt_f16_f32", 10, &[v(1)], enc::Mods { clamp: true, ..enc::Mods::default() })];
    let mut p = Program::under("clamped results", [clamped_f32(), half.concat()].concat(), mode);
    p.floats = [true, true, false, false];
    p
}

/// The output clamp of a NaN, under the program's DX10_CLAMP: +0 where it is set (or not
/// given), the NaN where it is clear, as rocjitsu's RX 6800 XT captures have it.
#[test]
fn the_clamp_passes_a_nan_where_dx10_clamp_is_clear() {
    let cases = [(0x7FC0_0001, 0), (0x4000_0000, 0x3F80_0000), (0xBF80_0000, 0x3F80_0000)];
    let saturated = [[0, 0, 0], [0x3F80_0000, 0x3F80_0000, 0x3C00], [0, 0, 0]];
    for set in [ModeBits::TITLE, ModeBits { dx10_clamp: Some(true), ..ModeBits::TITLE }] {
        assert_eq!(stored(&clamped(set), &cases), saturated);
    }
    let passed = stored(&clamped(ModeBits { dx10_clamp: Some(false), ..ModeBits::TITLE }), &cases);
    assert!(passed[0][..2].iter().all(|&x| f32::from_bits(x).is_nan()), "{passed:x?}");
    assert_eq!(passed[0][2], 0x7E00);
    assert_eq!(passed[1..], saturated[1..]);
}

/// The f32 results with an output modifier are proved under the title's MODE, and refuted
/// with denormals kept, where the guide ignores OMOD (O1: the translation keys on the
/// title's MODE).
#[test]
fn the_output_modifier_is_exact_under_the_titles_mode() {
    let Some(z3) = solver("vir::smt_tests::the_output_modifier_is_exact_under_the_titles_mode") else { return };
    let p = Program::new("f32 results with an output modifier", scaled_f32());
    assert_eq!(validated(z3, &p, FLUSHED), Verdict::Proved);
    assert!(matches!(validated(z3, &p, KEPT), Verdict::Refuted(_)));
}

/// The f32 results with an output modifier, translated as programs starting with IEEE set
/// or with f32 denormals kept, proved against the table under that MODE: the module follows
/// the program's bits, and IEEE set under the title's FLOAT_MODE is refuted by the title's
/// MODE with IEEE clear (the bit is read).
#[test]
fn the_output_modifier_is_exact_under_the_programs_mode() {
    let Some(z3) = solver("vir::smt_tests::the_output_modifier_is_exact_under_the_programs_mode") else { return };
    let ieee = ModeBits { ieee: Some(true), ..ModeBits::TITLE };
    let kept = ModeBits { float: 0xF0, ..ModeBits::TITLE };
    let console_ieee = |m: Mode| Mode { ieee: true, ..m };
    let cases = [
        (ieee, (console_ieee(Mode::TITLE), Profile::d3d(Denormals::Flush))),
        (ieee, (console_ieee(Mode::SPEC), Profile::d3d(Denormals::Preserve))),
        (ModeBits { ieee: Some(false), ..ModeBits::TITLE }, FLUSHED),
        (kept, KEPT),
    ];
    for (bits, at) in cases {
        let p = Program::under(&format!("f32 results with an output modifier, {bits:?}"), scaled_f32(), bits);
        assert_eq!(validated(z3, &p, at), Verdict::Proved);
    }
    let p = Program::under("f32 results with an output modifier, IEEE set", scaled_f32(), ieee);
    assert!(matches!(validated(z3, &p, FLUSHED), Verdict::Refuted(_)));
}

/// The clamped f32 results, translated as programs starting with DX10_CLAMP set (Saturate)
/// and clear (a NaN passed, else Saturate), proved against the table under that MODE, with
/// f32 denormals kept and flushed, on hosts whose other choices are the console's: the sign
/// of a zero Saturate gives is DXIL's to choose, a host freedom of every clamped form
/// (`smt_forms.rs`). Each is refuted under the other bit.
#[test]
fn the_clamp_is_exact_under_either_dx10_clamp_bit() {
    let Some(z3) = solver("vir::smt_tests::the_clamp_is_exact_under_either_dx10_clamp_bit") else { return };
    let set = ModeBits { dx10_clamp: Some(true), ..ModeBits::TITLE };
    let clear = ModeBits { dx10_clamp: Some(false), ..ModeBits::TITLE };
    let strict = |(mode, profile): (Mode, Profile)| (mode, Profile::strict(profile.denormals));
    let passes = |(mode, profile): (Mode, Profile)| (Mode { dx10_clamp: false, ..mode }, profile);
    let (flushed, kept) = (strict(FLUSHED), strict(KEPT));
    let program = |bits: ModeBits| Program::under(&format!("clamped f32 results, {bits:?}"), clamped_f32(), bits);
    for (bits, at) in [(set, flushed), (set, kept), (clear, passes(flushed)), (clear, passes(kept))] {
        assert_eq!(validated(z3, &program(bits), at), Verdict::Proved);
    }
    assert!(matches!(validated(z3, &program(set), passes(flushed)), Verdict::Refuted(_)));
    assert!(matches!(validated(z3, &program(clear), flushed), Verdict::Refuted(_)));
}

/// `v_cvt_f16_f32` in both forms of `LARP_HALF_ROUND` (`bits`, the default, and `add`, one
/// f32 addition), read from the modules, against the table's rounding to nearest even (IEEE's
/// conversion, `smt_expr.rs`) for every input: the same half on hosts that keep denormals,
/// flush them, or decide at each operation. Both sides agree with the interpreters too.
#[test]
fn both_forms_of_the_rounding_to_a_half_are_validated() {
    use crate::emit::{HostModel, Options, with_options};
    let Some(z3) = solver("vir::smt_tests::both_forms_of_the_rounding_to_a_half_are_validated") else { return };
    let per_operation = (Mode::SPEC, Profile::d3d(Denormals::Any));
    let mut modules = Vec::new();
    for form in ["bits", "add"] {
        let options = Options::from_vars(|name| (name == "LARP_HALF_ROUND").then(|| form.to_owned()), HostModel::default());
        let body = enc::words("v_cvt_f16_f32", 8, &[v(1)], 0);
        let p = with_options(&options, || Program::new(&format!("v_cvt_f16_f32, LARP_HALF_ROUND={form}"), body));
        let p = Program { floats: [false; 4], ..p };
        for at in [KEPT, FLUSHED, per_operation] {
            assert_eq!(validated(z3, &p, at), Verdict::Proved, "{form}");
        }
        held_against_the_interpreters(z3, &p, true);
        println!("LARP_HALF_ROUND={form}: {} instructions, {} bytes of DXIL", p.module.size(), p.shader.dxil.len());
        modules.push(p.shader.dxil);
    }
    assert_ne!(modules[0], modules[1], "the two forms are one module");
}

/// `v_mad_u64_u32 v[8:9], s20, v1, v2, v[2:3]` (the addend's low dword the second factor:
/// the form whose carry AMD's compiler gets wrong on RDNA 3, Darner fa0e0448) and its carry
/// as `v10` (`v_cndmask_b32_e64 v10, 0, 1, s20`), in both forms of `LARP_MAD64_CARRY`, read
/// from the modules: for every input, the two dwords and the carry of
/// `v1 * v2 + (v3 << 32 | v2)` in 65 bits. The reading agrees with `dxil.rs`.
#[test]
fn both_forms_of_the_mad64_carry_are_validated() {
    use crate::emit::{HostModel, Options, with_options};
    let Some(z3) = solver("vir::smt_tests::both_forms_of_the_mad64_carry_are_validated") else { return };
    let body = vec![0xD400_0000 | 0x176 << 16 | 20 << 8 | 8, v(1) | v(2) << 9 | v(2) << 18, 0xD400_0000 | 0x101 << 16 | 10, k(0) | k(1) << 9 | 20 << 18];
    let sum = "(bvadd (bvmul ((_ zero_extend 96) v1) ((_ zero_extend 96) v2)) ((_ zero_extend 64) (concat v3 v2)))";
    let mut modules = Vec::new();
    for form in ["i64", "dwords"] {
        let options = Options::from_vars(|name| (name == "LARP_MAD64_CARRY").then(|| form.to_owned()), HostModel::default());
        let name = format!("v_mad_u64_u32 sharing its factor, LARP_MAD64_CARRY={form}");
        let p = with_options(&options, || Program::new(&name, body.clone()));
        let mut q = super::smt::Query::new();
        let inputs = ["v1", "v2", "v3"].map(String::from);
        inputs.iter().for_each(|x| q.declare(x, "(_ BitVec 32)"));
        let against = harness::host(&p.shader, &harness::worlds(0).swap_remove(0), 1);
        let stored = smt_tv::host(&p.module, &against, &mut Host::new(&mut q, Profile::INTERPRETER), 0, &inputs, &Default::default()).map(|(stored, _)| stored).unwrap_or_else(|why| panic!("{name}: {why}"));
        let claim = format!(
            "(and (= {} ((_ extract 31 0) {sum})) (= {} ((_ extract 63 32) {sum})) (= {} ((_ zero_extend 31) ((_ extract 64 64) {sum}))))",
            stored[0], stored[1], stored[2]
        );
        let (verdict, took) = z3.prove(&name, q, &claim);
        println!("{name} | {took:.0?} | {verdict}");
        assert_eq!(verdict, Verdict::Proved, "{name}");
        modules.push(p.shader.dxil.clone());
        held_against_the_interpreters(z3, &Program { floats: [false; 4], ..p }, false);
    }
    assert_ne!(modules[0], modules[1], "the two forms are one module");
}

/// The words `p`'s module stores as `v8` to `v11` for inputs `v1` to `v3`, as terms of `q`.
fn stored_terms(p: &Program, q: &mut super::smt::Query) -> [String; 4] {
    let inputs = ["v1", "v2", "v3"].map(String::from);
    inputs.iter().for_each(|x| q.declare(x, "(_ BitVec 32)"));
    let against = harness::host(&p.shader, &harness::worlds(0).swap_remove(0), 1);
    smt_tv::host(&p.module, &against, &mut Host::new(q, Profile::INTERPRETER), 0, &inputs, &Default::default()).map(|(stored, _)| stored).unwrap_or_else(|why| panic!("{}: {why}", p.name))
}

/// A float inline constant (codes 240 to 248) in a 64-bit operand is the double, read from the
/// modules: both dwords through the vector reader (`v_lshrrev_b64 v[8:9], 0, c`) and the
/// scalar one (`s_mov_b64 s[20:21], c`, then `v10`, `v11`), equal to SMT-LIB's binary64 of the
/// real number (1/(2 pi): LLVM's 0x3fc45f306dc9c882); and `v_cmp_eq_u64 vcc, 1.0, v[1:2]` holds
/// exactly where `v[1:2]` is the double 1.0 (Darner 6c8ce401). Before, the float's bits were
/// zero-extended by the one and sign-extended by the other.
#[test]
fn float_inline_constants_in_64_bit_operands_are_doubles() {
    let Some(z3) = solver("vir::smt_tests::float_inline_constants_in_64_bit_operands_are_doubles") else { return };
    let reals = ["0.5", "(- 0.5)", "1.0", "(- 1.0)", "2.0", "(- 2.0)", "4.0", "(- 4.0)"];
    for code in 240u32..=248 {
        let body = vec![
            0xD400_0000 | 0x300 << 16 | 8,
            k(0) | code << 9,
            0xBE80_0000 | 20 << 16 | 0x04 << 8 | code,
            0x7E00_0000 | 10 << 17 | 1 << 9 | 20,
            0x7E00_0000 | 11 << 17 | 1 << 9 | 21,
        ];
        let p = Program::new(&format!("inline constant {code} in 64-bit operands"), body);
        let mut q = super::smt::Query::new();
        let [lo, hi, slo, shi] = stored_terms(&p, &mut q);
        let double = match reals.get(code as usize - 240) {
            Some(real) => format!("((_ to_fp 11 53) RNE {real})"),
            None => "((_ to_fp 11 53) #x3fc45f306dc9c882)".to_string(),
        };
        let read = |hi: &str, lo: &str| format!("(= ((_ to_fp 11 53) (concat {hi} {lo})) {double})");
        let claim = format!("(and {} {})", read(&hi, &lo), read(&shi, &slo));
        let (verdict, took) = z3.prove(&p.name, q, &claim);
        println!("{} | {took:.0?} | {verdict}", p.name);
        assert_eq!(verdict, Verdict::Proved, "{}", p.name);
    }
    let compare = vec![0x7C00_0000 | 0xE2 << 17 | 1 << 9 | 242, 0xD400_0000 | 0x101 << 16 | 8, k(0) | k(1) << 9 | 106 << 18];
    let p = Program::new("v_cmp_eq_u64 against 1.0", compare);
    let mut q = super::smt::Query::new();
    let [equal, ..] = stored_terms(&p, &mut q);
    let claim = format!("(= {equal} (ite (= (concat v2 v1) #x3ff0000000000000) #x00000001 #x00000000))");
    let (verdict, took) = z3.prove(&p.name, q, &claim);
    println!("{} | {took:.0?} | {verdict}", p.name);
    assert_eq!(verdict, Verdict::Proved);
    held_against_the_interpreters(z3, &Program { floats: [false; 4], ..p }, false);
}
