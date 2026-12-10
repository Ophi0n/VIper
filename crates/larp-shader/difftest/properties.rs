//! The differential campaigns' findings as properties for the solver: each
//! class a reduced program showed, written as the one-lane program of
//! `vir/smt_forms.rs` that states it and decided by `smt_forms::decide`
//! (the console as the table reads it, the shipped translation read
//! symbolically, both MODEs, a strict host where a free one refutes). Where a
//! class is a question of reading, the other reading is decided too
//! (`Form::reading`). `docs/viper/nuit/fuzzing-verify.md`, section 6.

use super::super::vir::enc::{self, LIT, Mods, v};
use super::super::vir::smt::solver;
use super::super::vir::smt_forms::{Form, Record, class, decide};
use super::super::vir::spec::{Bin, Expr, Tri, Un};

/// A property: what the program states, and the verdict it must get.
struct Property {
    name: &'static str,
    form: Form,
    verdict: &'static str,
}

fn form(opcode: &'static str, body: Vec<u32>, floats: bool, reading: Option<(&'static str, (&'static str, Expr))>) -> Form {
    let text = enc::decode(&body[body.len() - words_of_last(&body)..]).text(false);
    Form { opcode, encoding: String::new(), form: text, body, floats: [floats, false, false, false], reading, float: true, clamp: false }
}

/// The words of the last instruction of `body`.
fn words_of_last(body: &[u32]) -> usize {
    let decoded = crate::gfx10::decode(&enc::bytes(&[body, &[enc::sopp("s_endpgm", 0)]].concat())).expect("console code");
    decoded[decoded.len() - 2].words.len()
}

fn masked(e: Expr) -> Expr {
    Expr::Masked(Box::new(e))
}

fn properties() -> Vec<Property> {
    let w = |name: &str, dst: u32, src: &[u32], literal: u32| enc::words(name, dst, src, literal);
    let half = Mods { opsel_hi: 1, ..Mods::default() };
    let high_third = Mods { opsel_hi: 4, opsel: 4, ..Mods::default() };
    // (the f32's low half of the constant: `Low` of no bare source, which `spec::constant_halves` leaves)
    let b = Box::new;
    let bits_low = masked(Expr::Un(Un::F16ToF32, b(Expr::Un(Un::Low, b(Expr::Bin(Bin::Or, b(Expr::Src(0)), b(Expr::Imm(0))))))));
    let high_zero = masked(Expr::Tri(Tri::Fma, b(Expr::Src(0)), b(Expr::Src(1)), b(Expr::Imm(0))));
    let guard = |lo: u32, hi: u32, name: &str| [w("v_max_f32", 8, &[lo, v(1)], 0xCEFF_FFFF), w("v_min_f32", 8, &[LIT, v(8)], hi), w(name, 8, &[v(8)], 0)].concat();
    vec![
        Property { name: "H1: v_cvt_f32_f16 of the inline 0.5 is 0.5", form: form("v_cvt_f32_f16", w("v_cvt_f32_f16", 8, &[240], 0), true, None), verdict: "proved" },
        Property {
            name: "H1: read as the f32's low half (the table before the fix), it is +0",
            form: form("v_cvt_f32_f16", w("v_cvt_f32_f16", 8, &[240], 0), true, Some(("the f32's low half", ("v_cvt_f32_f16", bits_low)))),
            verdict: "refuted",
        },
        Property { name: "H1: v_fma_mix_f32 of the inline 1.0 as a low half", form: form("v_fma_mix_f32", enc::vop3("v_fma_mix_f32", 8, &[242, v(2), v(3)], half), true, None), verdict: "host_freedom" },
        Property { name: "H2: the high half of the inline 2.0, read as the table reads it", form: form("v_fma_mix_f32", enc::vop3("v_fma_mix_f32", 8, &[v(1), v(2), 244], high_third), true, None), verdict: "refuted" },
        Property {
            name: "H2: the same, the high half read as 0 (the translation's reading)",
            form: form("v_fma_mix_f32", enc::vop3("v_fma_mix_f32", 8, &[v(1), v(2), 244], high_third), true, Some(("the high half 0", ("v_fma_mix_f32", high_zero)))),
            verdict: "host_freedom",
        },
        Property { name: "guard: v_cvt_i32_f32 behind its range guard is exact", form: form("v_cvt_i32_f32", guard(LIT, 0x4EFF_FFFF, "v_cvt_i32_f32"), false, None), verdict: "proved" },
        Property { name: "guard: v_cvt_rpi_i32_f32 behind its range guard is exact", form: form("v_cvt_rpi_i32_f32", guard(LIT, 0x4EFF_FFFF, "v_cvt_rpi_i32_f32"), false, None), verdict: "proved" },
        Property { name: "guard: v_cvt_u32_f32 behind its range guard is exact", form: form("v_cvt_u32_f32", guard(241, 0x4F7F_FFFF, "v_cvt_u32_f32"), false, None), verdict: "proved" },
        Property { name: "guard: without it, v_cvt_i32_f32 is the host's choice out of range", form: form("v_cvt_i32_f32", w("v_cvt_i32_f32", 8, &[v(1)], 0), false, None), verdict: "host_freedom" },
        Property { name: "N2: v_min_f32 compared as a word: the bits of two NaNs", form: form("v_min_f32", w("v_min_f32", 8, &[v(1), v(2)], 0), false, None), verdict: "host_freedom" },
        Property { name: "zeros: v_med3_f32 of zeros of both signs", form: form("v_med3_f32", w("v_med3_f32", 8, &[v(1), v(2), v(3)], 0), true, None), verdict: "host_freedom" },
    ]
}

fn line(p: &Property, r: &Record) -> String {
    let shown = r.shown.map(|i| format!("{} ({})", r.runs[i].checked.verdict, r.runs[i].at.name)).unwrap_or_default();
    let modes: Vec<String> = r.by_mode.iter().map(|(at, v, _)| format!("{at} {v}")).collect();
    format!("{}: {} [{}] {}; {} {:.1?}", p.name, r.verdict, modes.join(", "), class(r), shown, r.took)
}

/// Those decided in seconds.
const QUICK: [&str; 5] = [
    "H1: v_cvt_f32_f16 of the inline 0.5 is 0.5",
    "H1: read as the f32's low half (the table before the fix), it is +0",
    "guard: v_cvt_u32_f32 behind its range guard is exact",
    "guard: without it, v_cvt_i32_f32 is the host's choice out of range",
    "N2: v_min_f32 compared as a word: the bits of two NaNs",
];

#[test]
fn the_quick_findings_are_decided() {
    decided("emit::difftest::properties::the_quick_findings_are_decided", false);
}

/// Every property: minutes of solver time, the multiply-adds the longest
/// (`LARP_SMT_TIMEOUT_MS` raises the limit of one question).
#[test]
#[ignore = "the solver for minutes: LARP_SMT_TIMEOUT_MS=120000 and --release (docs/viper/nuit/fuzzing-verify.md)"]
fn every_finding_is_decided() {
    decided("emit::difftest::properties::every_finding_is_decided", true);
}

/// Each property has its verdict: those of [`QUICK`], or every one.
fn decided(test: &str, every: bool) {
    let Some(z3) = solver(test) else { return };
    let mut wrong = Vec::new();
    for p in properties().into_iter().filter(|p| every || QUICK.contains(&p.name)) {
        let r = decide(z3, &p.form);
        println!("{}", line(&p, &r));
        if r.verdict != p.verdict {
            wrong.push(format!("{}: {} where {} was stated", p.name, r.verdict, p.verdict));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
