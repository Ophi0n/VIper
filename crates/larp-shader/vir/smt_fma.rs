//! The exact fused multiply-add (`LARP_FMA_FORM=exact`, and the fused product of
//! `LARP_LEGACY_FMA=fused`): `lower.rs` `exact_fma`, held to the console's single rounding
//! of `a × b + c` for every f32 input.
//!
//! Asked whole, the question sets the console's 24-bit multiplier against the host's
//! 53-bit one, which the solver must find equal bit by bit: z3 did not decide it in 300 s
//! ([`the_whole_question`], ignored). It is decided in parts, each for every input:
//!
//! 1. the module is the written form `smt_fp::exact_fma` (and `fused_legacy_exact`), on
//!    hosts that keep and that flush f32 denormals
//!    ([`the_emitted_multiply_adds_are_the_written_ones`]);
//! 2. the product of two f32s is exact in f64, zero or of at most 48 significant bits and
//!    an exponent in [-298, 256) ([`a_product_of_two_floats_is_exact_in_double`]): so
//!    `P = a·b`, and the console's fused result, `a·b + c` rounded once (IEEE 754's
//!    definition of the operation, and the theory's), is `P + c` rounded once;
//! 3. for every double `P` of that class and every f32 `c`, `smt_fp::odd_sum(P, c)` is
//!    `P + c` rounded once to f32, and no double on the way is a denormal: in two halves,
//!    TwoSum exact (Knuth's theorem: decided where the exponents are more than 60 apart,
//!    [`two_sum_is_exact_far_apart`], not where they are closer, [`two_sum_is_exact_near`],
//!    both ignored for their time; the whole of 3 not either,
//!    [`the_sum_rounded_to_odd_is_the_sum_rounded_once`]) and, of an exact sum and error,
//!    the rounding to odd then to nearest f32 is one rounding
//!    ([`rounding_to_odd_then_to_nearest_is_once`]: Boldo and Melquiond's theorem, decided);
//! 4. where an input is a NaN or an infinity, the written form is the console's fused
//!    result under both MODEs ([`special_inputs_give_the_fused_result`]);
//! 5. the legacy guard around a fused product is the console's GFX10.3 reading
//!    ([`the_fused_legacy_guard_is_the_consoles`]).
//!
//! A flushed MODE adds the same flush on both sides: the console's MODE on its inputs and
//! result, the host's `fpext` and `fptrunc` (which read and write f32 denormals as its
//! other f32 operations do); 2 and 3 hold of the flushed values as of any.
//!
//! The emitted module is also run by `dxil.rs` against `f32::mul_add`, which covers the
//! half the solver leaves open ([`the_module_rounds_as_mul_add`]; more with
//! `the_module_rounds_as_mul_add_at_length`).

use std::time::Duration;

use super::enc::{self, v};
use super::harness::{self, THREADS, World};
use super::smt::{Query, Solver, Verdict, solver};
use super::smt_expr::{Mode, Words};
use super::smt_fp::{self, Denormals, Form, Host, Profile};
use super::smt_tv::{self, Program};
use super::spec::{Expr, Tri};

/// The switches under which the module is made.
const EXACT: [(&str, &str); 2] = [("LARP_FMA_FORM", "exact"), ("LARP_LEGACY_FMA", "fused")];

/// `v_fma_f32` (VOP3), `v_fmac_f32` (VOP2), and GFX10.3's fused legacy forms in VOP3 0x140
/// and VOP2 0x06, into `v8` to `v11`.
fn body() -> Vec<u32> {
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0);
    [
        w("v_fma_f32", 8, &[v(1), v(2), v(3)]),
        w("v_mov_b32", 9, &[v(3)]),
        w("v_fmac_f32", 9, &[v(1), v(2)]),
        w("v_mad_legacy_f32", 10, &[v(1), v(2), v(3)]),
        w("v_mov_b32", 11, &[v(3)]),
        w("v_mac_legacy_f32", 11, &[v(1), v(2)]),
    ]
    .concat()
}

fn exact() -> Program {
    Program::translated("the exact multiply-adds", body(), &EXACT)
}

fn decided(name: &str, v: &Verdict, took: Duration) {
    println!("{name} | {took:.1?} | {v}");
}

/// The double `p` (bits) is zero, or has at most 48 significant bits and an exponent in
/// [-298, 256): the class of the product of two f32s.
fn product_class(p: &str) -> String {
    let exponent = format!("((_ extract 62 52) {p})");
    format!("(and (= ((_ extract 4 0) {p}) #b00000) (or (= ((_ extract 62 0) {p}) (_ bv0 63)) (and (bvuge {exponent} (_ bv725 11)) (bvule {exponent} (_ bv1279 11)))))")
}

/// The finite f32 `x` (a word).
fn finite(x: &str) -> String {
    format!("(not (or (fp.isNaN (f {x})) (fp.isInfinite (f {x}))))")
}

/// The exact sum of two doubles, rounded once to an f32: in a format wide enough to hold
/// the sum of two doubles of exponents in [-298, 257) exactly.
fn rounded_once(x: &str, y: &str) -> String {
    let wide = |t: &str| format!("((_ to_fp 11 600) RNE {t})");
    format!("((_ to_fp 8 24) RNE (fp.add RNE {} {}))", wide(x), wide(y))
}

/// Column `column` of the module is the written form, on hosts that keep and that flush.
fn as_written(z3: &Solver, p: &Program, column: usize, written: impl Fn(&mut Host, &[String]) -> String) {
    for denormals in [Denormals::Preserve, Denormals::Flush] {
        let profile = Profile::fixed(denormals);
        let (v, took) = smt_tv::as_written(z3, p, column, profile, &written);
        decided(&format!("{} v{} as written ({})", p.name, 8 + column, profile.name()), &v, took);
        assert_eq!(v, Verdict::Proved, "{} v{} ({})", p.name, 8 + column, profile.name());
    }
}

/// Part 1: `v_fma_f32` and `v_fmac_f32` in the module are the written form.
#[test]
fn the_emitted_multiply_adds_are_the_written_ones() {
    let Some(z3) = solver("vir::smt_fma::the_emitted_multiply_adds_are_the_written_ones") else { return };
    let p = exact();
    for column in [0, 1] {
        as_written(z3, &p, column, |h, x| smt_fp::exact_fma(h, &x[0], &x[1], &x[2]));
    }
}

/// Part 1: GFX10.3's fused legacy forms in the module are the written form.
#[test]
fn the_emitted_fused_legacy_forms_are_the_written_ones() {
    let Some(z3) = solver("vir::smt_fma::the_emitted_fused_legacy_forms_are_the_written_ones") else { return };
    let p = exact();
    for column in [2, 3] {
        as_written(z3, &p, column, |h, x| smt_fp::fused_legacy_exact(h, Form::MinAbs, &x[0], &x[1], &x[2]));
    }
}

/// Part 2: the product of two finite f32s, as doubles, is exact (rounded toward zero and
/// toward +infinity alike) and of the class [`product_class`] names.
#[test]
fn a_product_of_two_floats_is_exact_in_double() {
    let Some(z3) = solver("vir::smt_fma::a_product_of_two_floats_is_exact_in_double") else { return };
    let mut q = Query::new();
    for x in ["a", "b"] {
        q.declare(x, "(_ BitVec 32)");
        q.ask(x);
        q.assert(&finite(x));
    }
    let wide = |x: &str| format!("((_ to_fp 11 53) RNE (f {x}))");
    let (a, b) = (wide("a"), wide("b"));
    q.define("down", "Float64", &format!("(fp.mul RTZ {a} {b})"));
    q.define("up", "Float64", &format!("(fp.mul RTP {a} {b})"));
    q.declare("p", "(_ BitVec 64)");
    q.assert("(= ((_ to_fp 11 53) p) down)");
    let (v, took) = z3.prove("a product of two floats in double", q, &format!("(and (= down up) {})", product_class("p")));
    decided("a product of two floats is exact in double", &v, took);
    assert_eq!(v, Verdict::Proved);
}

/// Part 3's question: `P` of the product class, `c` any finite f32, the written form past
/// the product on a host that keeps denormals; `claim` of the host's terms.
fn odd_sum_question(claim: impl Fn(&str, &[String; 6]) -> String) -> (Query, String) {
    let mut q = Query::new();
    q.declare("p", "(_ BitVec 64)");
    q.declare("c", "(_ BitVec 32)");
    q.ask("c");
    q.assert(&product_class("p"));
    q.assert(&finite("c"));
    let mut h = Host::new(&mut q, Profile::fixed(Denormals::Preserve));
    let big_c = h.widen("(f c)");
    let sum = smt_fp::two_sum(&mut h, "((_ to_fp 11 53) p)", &big_c);
    let host = smt_fp::odd_sum(&mut h, "((_ to_fp 11 53) p)", &big_c);
    let once = rounded_once("((_ to_fp 11 53) p)", &big_c);
    let claim = claim(&format!("(= {host} {once})"), &sum);
    (q, claim)
}

/// Part 3, whole: for every double `P` of the product class and every finite f32 `c`,
/// [`smt_fp::odd_sum`] is `P + c` rounded once, and no double it makes is a denormal.
#[test]
#[ignore = "z3 5.5.0 did not decide it in 20 minutes (docs/viper/nuit/corrections-traducteur.md)"]
fn the_sum_rounded_to_odd_is_the_sum_rounded_once() {
    let Some(z3) = solver("vir::smt_fma::the_sum_rounded_to_odd_is_the_sum_rounded_once") else { return };
    let (q, claim) = odd_sum_question(|once, sum| format!("(and {once} {})", sum.iter().map(|d| format!("(not (fp.isSubnormal {d}))")).collect::<Vec<_>>().join(" ")));
    let (v, took) = z3.with_limit(Duration::from_secs(1800)).prove("the sum rounded to odd", q, &claim);
    decided("the sum rounded to odd is the sum rounded once", &v, took);
    assert_eq!(v, Verdict::Proved);
}

/// Part 3, first half's question: TwoSum of `P` (product class) and `c` (any finite f32),
/// where `guard` holds of the exponent fields `ep` and `ec` of `P` and of `c` widened;
/// `claim` of the sum, of `P` and of `c` widened, with what TwoSum must give the second
/// half: no double a denormal, the error zero or of exponent at least -298, the sum zero
/// (then the error too) or of exponent in [-298, 257].
fn two_sum_question(guard: &str, claim: impl Fn(&[String; 6], &str, &str) -> String) -> (Query, String) {
    let mut q = Query::new();
    for (x, sort) in [("p", "(_ BitVec 64)"), ("c", "(_ BitVec 32)"), ("cb", "(_ BitVec 64)"), ("sb", "(_ BitVec 64)"), ("eb", "(_ BitVec 64)")] {
        q.declare(x, sort);
    }
    q.ask("c");
    q.assert(&product_class("p"));
    q.assert(&finite("c"));
    let (big_p, big_c) = ("((_ to_fp 11 53) p)", "((_ to_fp 11 53) RNE (f c))");
    q.assert(&format!("(= ((_ to_fp 11 53) cb) {big_c})"));
    let sum = smt_fp::two_sum(&mut Host::new(&mut q, Profile::fixed(Denormals::Preserve)), big_p, big_c);
    q.assert(&format!("(= ((_ to_fp 11 53) sb) {})", sum[0]));
    q.assert(&format!("(= ((_ to_fp 11 53) eb) {})", sum[5]));
    q.define("ep", "(_ BitVec 11)", "((_ extract 62 52) p)");
    q.define("ec", "(_ BitVec 11)", "((_ extract 62 52) cb)");
    q.assert(guard);
    let exponent = |x: &str| format!("((_ extract 62 52) {x})");
    let normal = sum.iter().map(|d| format!("(not (fp.isSubnormal {d}))")).collect::<Vec<_>>().join(" ");
    let ranges = format!(
        "(or (fp.isZero {e}) (bvuge {ee} (_ bv725 11))) (or (fp.isZero {s}) (and (bvuge {es} (_ bv725 11)) (bvule {es} (_ bv1280 11)))) (=> (fp.isZero {s}) (fp.isZero {e}))",
        e = sum[5],
        s = sum[0],
        ee = exponent("eb"),
        es = exponent("sb")
    );
    let claim = format!("(and {} {normal} {ranges})", claim(&sum, big_p, big_c));
    (q, claim)
}

/// Part 3, first half, exponents more than 60 apart: the sum is the larger, the error the
/// smaller (so `S + E = P + c`), and the rest of what the second half needs.
#[test]
#[ignore = "about a minute each on an idle Mac, a quarter of an hour under load"]
fn two_sum_is_exact_far_apart() {
    let Some(z3) = solver("vir::smt_fma::two_sum_is_exact_far_apart") else { return };
    let cases = [("(and (bvuge ep ec) (bvugt (bvsub ep ec) (_ bv60 11)))", true), ("(and (bvult ep ec) (bvugt (bvsub ec ep) (_ bv60 11)))", false)];
    for (guard, p_larger) in cases {
        let (q, claim) = two_sum_question(guard, |sum, p, c| {
            let (big, small) = if p_larger { (p, c) } else { (c, p) };
            format!("(= {} {big}) (fp.eq {} {small})", sum[0], sum[5])
        });
        let (v, took) = z3.with_limit(Duration::from_secs(1800)).prove("TwoSum far apart", q, &claim);
        decided(&format!("TwoSum, exponents more than 60 apart, P {}", if p_larger { "larger" } else { "smaller" }), &v, took);
        assert_eq!(v, Verdict::Proved);
    }
}

/// Part 3, first half, exponents at most 60 apart: the sum and the error add up to
/// `P + c` in a format of 128 bits, which holds both sums exactly. Not decided.
#[test]
#[ignore = "z3 5.5.0 did not decide it in 30 minutes, nor split by sign and distance (docs/viper/nuit/corrections-traducteur.md)"]
fn two_sum_is_exact_near() {
    let Some(z3) = solver("vir::smt_fma::two_sum_is_exact_near") else { return };
    for guard in ["(and (bvuge ep ec) (bvule (bvsub ep ec) (_ bv60 11)))", "(and (bvult ep ec) (bvule (bvsub ec ep) (_ bv60 11)))"] {
        let (q, claim) = two_sum_question(guard, |sum, p, c| {
            let wide = |t: &str| format!("((_ to_fp 11 128) RNE {t})");
            format!("(fp.eq (fp.add RNE {} {}) (fp.add RNE {} {}))", wide(&sum[0]), wide(&sum[5]), wide(p), wide(c))
        });
        let (v, took) = z3.with_limit(Duration::from_secs(3600)).prove("TwoSum near", q, &claim);
        decided("TwoSum, exponents at most 60 apart", &v, took);
        assert_eq!(v, Verdict::Proved);
    }
}

/// Part 3, second half: of a double sum `S` and its exact error `E` (`S` the exact sum
/// rounded to nearest, both of exponents in [-298, 257) or `E` zero), the rounding to odd
/// of `smt_fp::odd_sum`, then to nearest f32, is the exact sum rounded once.
#[test]
fn rounding_to_odd_then_to_nearest_is_once() {
    let Some(z3) = solver("vir::smt_fma::rounding_to_odd_then_to_nearest_is_once") else { return };
    let mut q = Query::new();
    for x in ["sb", "eb"] {
        q.declare(x, "(_ BitVec 64)");
        q.ask(x);
    }
    let (s, e) = ("((_ to_fp 11 53) sb)", "((_ to_fp 11 53) eb)");
    let exponent = |x: &str| format!("((_ extract 62 52) {x})");
    q.assert(&format!("(and (fp.isNormal {s}) (bvuge {} (_ bv725 11)) (bvule {} (_ bv1280 11)))", exponent("sb"), exponent("sb")));
    q.assert(&format!("(or (fp.isZero {e}) (and (fp.isNormal {e}) (bvuge {} (_ bv725 11))))", exponent("eb")));
    let wide = |t: &str| format!("((_ to_fp 11 600) RNE {t})");
    let x = q.define("x", "(_ FloatingPoint 11 600)", &format!("(fp.add RNE {} {})", wide(s), wide(e)));
    q.assert(&format!("(= ((_ to_fp 11 53) RNE {x}) {s})"));
    let exact = format!("(fp.eq {e} (_ +zero 11 53))");
    let odd = "(bvor (bvsub sb (bvlshr (bvxor sb eb) #x000000000000003f)) #x0000000000000001)";
    let host = format!("((_ to_fp 8 24) RNE ((_ to_fp 11 53) (ite {exact} sb {odd})))");
    let claim = format!("(= {host} ((_ to_fp 8 24) RNE {x}))");
    let (v, took) = z3.with_limit(Duration::from_secs(600)).prove("rounding to odd then to nearest", q, &claim);
    decided("rounding to odd then to nearest is once", &v, took);
    assert_eq!(v, Verdict::Proved);
}

/// The console's `v_fma_f32` of `a`, `b`, `c` under `mode`, as a float.
fn console_fma(q: &mut Query, mode: Mode) -> String {
    let e = Expr::Tri(Tri::Fma, Box::new(Expr::Src(0)), Box::new(Expr::Src(1)), Box::new(Expr::Src(2)));
    Words::new(q, mode, ["a", "b", "c"].map(String::from).to_vec()).float(&e).expect("a pure expression")
}

/// Part 4: where an input is a NaN or an infinity, the written form gives the console's
/// fused result, under each MODE on the host that treats denormals alike.
#[test]
fn special_inputs_give_the_fused_result() {
    let Some(z3) = solver("vir::smt_fma::special_inputs_give_the_fused_result") else { return };
    for (mode, denormals) in [(Mode::SPEC, Denormals::Preserve), (Mode::TITLE, Denormals::Flush)] {
        let mut q = Query::new();
        for x in ["a", "b", "c"] {
            q.declare(x, "(_ BitVec 32)");
            q.ask(x);
        }
        q.assert(&format!("(not (and {} {} {}))", finite("a"), finite("b"), finite("c")));
        let console = console_fma(&mut q, mode);
        let host = smt_fp::exact_fma(&mut Host::new(&mut q, Profile::fixed(denormals)), "(f a)", "(f b)", "(f c)");
        let (v, took) = z3.with_limit(Duration::from_secs(120)).prove("special inputs", q, &format!("(= {console} {host})"));
        decided(&format!("special inputs ({})", mode.name()), &v, took);
        assert_eq!(v, Verdict::Proved, "{}", mode.name());
    }
}

/// Part 5: with any float `F` for the fused product (parts 2 to 4: the same on both
/// sides), the guard of `fused_legacy_exact` is the console's GFX10.3 reading,
/// `smt_fp::fused_legacy`, under each MODE.
#[test]
fn the_fused_legacy_guard_is_the_consoles() {
    let Some(z3) = solver("vir::smt_fma::the_fused_legacy_guard_is_the_consoles") else { return };
    for (mode, denormals) in [(Mode::SPEC, Denormals::Preserve), (Mode::TITLE, Denormals::Flush)] {
        let mut q = Query::new();
        for x in ["a", "b", "c"] {
            q.declare(x, "(_ BitVec 32)");
            q.ask(x);
        }
        q.declare("fused", "Float32");
        let reading = smt_fp::fused_legacy();
        let console = match reading {
            Expr::Select(c, t, _) => {
                let mut words = Words::new(&mut q, mode, ["a", "b", "c"].map(String::from).to_vec());
                let (c, t) = (words.word(&c).expect("pure"), words.float(&t).expect("pure"));
                format!("(ite (distinct {c} #x00000000) {t} fused)")
            }
            other => panic!("the fused reading is a select: {other:?}"),
        };
        let mut h = Host::new(&mut q, Profile::fixed(denormals));
        let z = smt_fp::zero_test(&mut h, Form::MinAbs, "(f a)", "(f b)");
        let plus = h.arith("fp.add", &["pz", "(f c)"], 0);
        let host = format!("(ite {z} {plus} fused)");
        let (v, took) = z3.prove("the fused legacy guard", q, &format!("(= {console} {host})"));
        decided(&format!("the fused legacy guard ({})", mode.name()), &v, took);
        assert_eq!(v, Verdict::Proved, "{}", mode.name());
    }
}

/// The whole question, module against the console, asked as every other form is: the
/// verdict is recorded, not required (an unknown at the limit is the expected answer).
#[test]
#[ignore = "the whole question: minutes, and an unknown expected (docs/viper/nuit/corrections-traducteur.md)"]
fn the_whole_question() {
    let Some(z3) = solver("vir::smt_fma::the_whole_question") else { return };
    let p = Program::translated("v_fma_f32, exact", enc::words("v_fma_f32", 8, &[v(1), v(2), v(3)], 0), &EXACT);
    for (mode, denormals) in [(Mode::SPEC, Denormals::Preserve), (Mode::TITLE, Denormals::Flush)] {
        let (v, took) = smt_tv::validate(z3, &p, mode, Profile::d3d(denormals));
        decided(&format!("{} ({})", p.name, mode.name()), &v, took);
        assert!(!matches!(v, Verdict::Refuted(_)), "{v}");
    }
}

/// The console's fused result as `f32::mul_add` gives it, and whether `got` is it (a NaN
/// for a NaN).
fn fused(a: u32, b: u32, c: u32) -> f32 {
    f32::from_bits(a).mul_add(f32::from_bits(b), f32::from_bits(c))
}

fn same(want: f32, got: u32) -> bool {
    want.to_bits() == got || want.is_nan() && f32::from_bits(got).is_nan()
}

/// GFX10.3's legacy multiply-add as the console has it: `+0 + c` where a factor is zero.
fn fused_legacy(a: u32, b: u32, c: u32) -> f32 {
    let zero = |x: u32| f32::from_bits(x) == 0.0;
    if zero(a) || zero(b) { 0.0 + f32::from_bits(c) } else { fused(a, b, c) }
}

/// Inputs the single rounding is hard on: a product exactly half way between two f32s
/// (`1.5 × (1 + 2^-23)` scaled), and a tiny third of either sign, so that rounding the
/// double sum to nearest lands on the half way point; with the scales, signs and the
/// edges of the range (overflow, the least normal, denormal results).
pub fn hard_triples() -> Vec<[u32; 3]> {
    let mut out = Vec::new();
    let half_way = [(1.5f32, 1.0 + f32::EPSILON), (3.0, 1.0 + f32::EPSILON), (1.0 + 3.0 * f32::EPSILON, 1.5)];
    for (a, b) in half_way {
        for k in [-120, -100, -60, -20, 0, 20, 60, 100] {
            let a = a * 2f32.powi(k / 2) * 2f32.powi(k - k / 2);
            let p = f64::from(a) * f64::from(b);
            let tiny = [p * 2f64.powi(-60), p * 2f64.powi(-30), 1e-45, 0.0].map(|t| t as f32);
            for (a, t) in [a, -a].into_iter().flat_map(|a| tiny.map(|t| (a, t))) {
                out.extend([[a, b, t], [a, b, -t]].map(|x| x.map(f32::to_bits)));
            }
        }
    }
    let edges = [0x7F7F_FFFFu32, 0x0080_0000, 0x007F_FFFF, 0x0000_0001, 0x3F80_0000, 0x4000_0000, 0x3F00_0000, 0x7F80_0000, 0x7FC0_0000];
    for a in edges {
        for b in edges {
            for c in edges {
                for signs in 0..8u32 {
                    let s = |k: u32| (signs >> k & 1) << 31;
                    out.push([a ^ s(0), b ^ s(1), c ^ s(2)]);
                }
            }
        }
    }
    out
}

/// The special values of the harness in every triple.
fn special_triples() -> Vec<[u32; 3]> {
    let s = &harness::SPECIAL;
    s.iter().flat_map(|&a| s.iter().flat_map(move |&b| s.iter().map(move |&c| [a, b, c]))).collect()
}

fn random_triples(n: usize, mut seed: u32) -> Vec<[u32; 3]> {
    (0..n).map(|_| [harness::next(&mut seed), harness::next(&mut seed), harness::next(&mut seed)]).collect()
}

/// Runs `p` by `dxil.rs` on `triples` (`v1` to `v3` of each thread) and holds each column
/// to `want`; gives how many values were compared.
pub fn run_against(p: &Program, triples: &[[u32; 3]], want: &[fn(u32, u32, u32) -> f32]) -> usize {
    let n = THREADS as usize;
    let mut compared = 0;
    for chunk in triples.chunks(n) {
        let mut columns = vec![0; 3 * n];
        for (lane, t) in chunk.iter().enumerate() {
            for (column, &x) in t.iter().enumerate() {
                columns[column * n + lane] = x;
            }
        }
        let world = World { constants: [0; 4], input: enc::bytes(&columns), output: enc::bytes(&vec![0xDEAD_BEEF; (harness::OUTPUTS + 1) * n]) };
        let out = harness::run_host(&p.module, &p.shader, &world, n);
        for (lane, &[a, b, c]) in chunk.iter().enumerate() {
            for (column, f) in want.iter().enumerate() {
                let got = harness::dword(&out.output, column * n + lane);
                let w = f(a, b, c);
                assert!(same(w, got), "{} v{}: ({a:#010x}, {b:#010x}, {c:#010x}) gives {got:#010x}, the fused result {:#010x}", p.name, 8 + column, w.to_bits());
                compared += 1;
            }
        }
    }
    compared
}

const WANT: [fn(u32, u32, u32) -> f32; 4] = [fused, fused, fused_legacy, fused_legacy];

/// The module, run by `dxil.rs` (IEEE f64, denormals kept), gives `f32::mul_add`'s bits on
/// every triple of special values, the hard triples, and random ones.
#[test]
fn the_module_rounds_as_mul_add() {
    let p = exact();
    let triples = [special_triples(), hard_triples(), random_triples(1 << 12, 0x5EED)].concat();
    let n = run_against(&p, &triples, &WANT);
    println!("{n} values held to f32::mul_add");
}

/// [`the_module_rounds_as_mul_add`] on `LARP_FMA_RANDOM` random triples (2^22).
#[test]
#[ignore = "long: run with --release"]
fn the_module_rounds_as_mul_add_at_length() {
    let p = exact();
    let count = std::env::var("LARP_FMA_RANDOM").ok().and_then(|n| n.parse().ok()).unwrap_or(1 << 22);
    let n = run_against(&p, &random_triples(count, 0xFACE), &WANT);
    println!("{n} values held to f32::mul_add");
}

/// The cost of the exact form: the instructions of `v_fma_f32` alone in each form, and
/// of them the f64 ones.
#[test]
fn the_exact_form_costs() {
    let alone = enc::words("v_fma_f32", 8, &[v(1), v(2), v(3)], 0);
    let count = |settings: &[(&str, &str)]| {
        let p = Program::translated("v_fma_f32", alone.clone(), settings);
        (p.module.size(), p.module.double_operations())
    };
    let (fmad, none) = count(&[]);
    let (exact, (arith, casts)) = count(&EXACT);
    println!("v_fma_f32 in the harness's program: {fmad} DXIL instructions with FMad, {exact} exact, of which {arith} f64 operations and {casts} conversions to, from or of f64 bits");
    assert_eq!(none, (0, 0));
    assert_eq!((exact - fmad + 1, arith, casts), (20, 8, 7));
}
