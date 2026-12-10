//! The rules `LARP_SYNTH_RULES` turns on (`emit/synth_rules.rs`), held against the console's
//! table (`docs/viper/nuit/synth-integration.md`):
//!
//! - H1, what DXIL's bit-field operations compute: `dxil.rs` against the text of DXIL.rst
//!   (D3D11's `ubfe`, `ibfe`, `bfi` pages, word for word), and `dxil_smt.rs` against
//!   `dxil.rs` through z3;
//! - each rule's DXIL, as the translator emits it with its family on, validated by `smt_tv`
//!   against the table under both MODEs and the host profiles;
//! - on Windows, the same instructions run on the host GPU and on WARP over edge operands,
//!   bit for bit against the table: the driver's own compiler in the loop.

use super::enc::{self, k, v};
use super::smt::{Query, Verdict, hex, solver};
use super::smt_expr::Mode;
use super::smt_fp::{Denormals, Profile};
use super::smt_tv::{self, Program};
use super::table;
use crate::emit::bitcode::interp::{bfe, bfi, binary, smt, tertiary};
use crate::emit::{HostModel, Options, SYNTH_RULES, SynthRule, with_options};

/// Widths and offsets: every five-bit value and some beyond, which DXIL masks.
fn fields() -> Vec<u32> {
    (0..=40).chain([63, 64, 0x7FFF_FFFF, 0xFFFF_FFE0, u32::MAX]).collect()
}

/// D3D11's `ubfe` and `ibfe` as their reference pages write them (DXIL.rst copies the text):
/// `shl`, `ushr` and `ishr` read the low five bits of their shift.
fn bfe_text(src0: u32, src1: u32, src2: u32, signed: bool) -> u32 {
    let shl = |x: u32, s: u32| x << (s & 31);
    let shr = |x: u32, s: u32| if signed { ((x as i32) >> (s & 31)) as u32 } else { x >> (s & 31) };
    let (width, offset) = (src0 & 31, src1 & 31);
    if width == 0 {
        return 0;
    }
    if width + offset < 32 {
        let dest = shl(src2, 32 - (width + offset));
        return shr(dest, 32 - width);
    }
    shr(src2, offset)
}

/// D3D11's `bfi`: `bitmask = (((1 << width)-1) << offset) & 0xffffffff`,
/// `dest = ((src2 << offset) & bitmask) | (src3 & ~bitmask)`.
fn bfi_text(src0: u32, src1: u32, src2: u32, src3: u32) -> u32 {
    let (width, offset) = (u64::from(src0 & 31), u64::from(src1 & 31));
    let bitmask = (((1u64 << width) - 1) << offset) & 0xFFFF_FFFF;
    (((u64::from(src2) << offset) & bitmask) | (u64::from(src3) & !bitmask)) as u32
}

const WORDS: [u32; 8] = [0, 1, 0x8000_0000, 0xFFFF_FFFF, 0x1234_5678, 0x8765_4321, 0x7FFF_FFFF, 0x00FF_FFFF];

#[test]
fn dxil_bit_fields_and_integer_operations_are_the_d3d11_text() {
    for w in fields() {
        for o in fields() {
            for x in WORDS {
                for signed in [false, true] {
                    assert_eq!(bfe(w, o, x, signed), bfe_text(w, o, x, signed), "bfe {signed} {w:#x} {o:#x} {x:#x}");
                }
                for base in [0, u32::MAX, 0x5555_5555] {
                    assert_eq!(bfi([w, o, x, base]), bfi_text(w, o, x, base), "bfi {w:#x} {o:#x} {x:#x} {base:#x}");
                }
            }
        }
    }
    for a in WORDS {
        for b in WORDS {
            let (sa, sb) = (a as i32, b as i32);
            let two = |opcode| binary("dx.op.binary.i32", opcode, false, a.into(), b.into()).map(|r| r as u32);
            assert_eq!(two(37), Some(if sa > sb { a } else { b }), "IMax");
            assert_eq!(two(38), Some(if sa < sb { a } else { b }), "IMin");
            assert_eq!(two(39), Some(if a > b { a } else { b }), "UMax");
            assert_eq!(two(40), Some(if a < b { a } else { b }), "UMin");
            for c in WORDS {
                let mad = |opcode| tertiary("dx.op.tertiary.i32", opcode, false, a.into(), b.into(), c.into()).map(|r| r as u32);
                assert_eq!(mad(49), Some(a.wrapping_mul(b).wrapping_add(c)), "UMad");
                assert_eq!(mad(48), Some(a.wrapping_mul(b).wrapping_add(c)), "IMad");
            }
        }
    }
}

#[test]
fn the_smt_bit_fields_are_the_interpreters() {
    let Some(z3) = solver("vir::synth_rules::the_smt_bit_fields_are_the_interpreters") else { return };
    let grid = [0, 1, 7, 8, 23, 24, 31, 32, 33, 63, u32::MAX];
    let mut claims = Vec::new();
    for w in grid {
        for o in grid {
            for x in WORDS {
                for signed in [false, true] {
                    let term = smt::bfe_term(&hex(w), &hex(o), &hex(x), signed);
                    claims.push(format!("(= {term} {})", hex(bfe(w, o, x, signed))));
                }
                let term = smt::bfi_term(&hex(w), &hex(o), &hex(x), &hex(0x5555_5555));
                claims.push(format!("(= {term} {})", hex(bfi([w, o, x, 0x5555_5555]))));
            }
        }
    }
    let (verdict, took) = z3.prove("bit fields of dxil_smt.rs", Query::new(), &format!("(and {})", claims.join(" ")));
    println!("{} terms: {verdict} in {took:.1?}", claims.len());
    assert_eq!(verdict, Verdict::Proved);
}

/// The options of a plain host (`viper-lab`'s RX 6700 XT where `amd`) with `family` on.
fn under(family: &str, amd: bool) -> Options {
    let host = if amd { HostModel { amd: true, rdna2: true, max_wave: 64, ..HostModel::default() } } else { HostModel::default() };
    Options::from_vars(|name| (name == "LARP_SYNTH_RULES").then(|| family.to_owned()), host)
}

/// The programs of a rule's instruction: the forms `smt_forms` gives it, then the
/// instruction with constant operands where it has vector ones.
fn programs(opcode: &'static str) -> Vec<(String, Vec<u32>)> {
    let mut out: Vec<(String, Vec<u32>)> = super::smt_forms::forms().into_iter().filter(|f| f.opcode == opcode).map(|f| (f.form, f.body)).collect();
    let n = table::entry(opcode).expect("an entry").roles.len();
    if opcode.starts_with("v_") {
        let constants = if n == 2 { vec![k(12), v(1)] } else { vec![v(1), k(8), k(24)] };
        let body = enc::words(opcode, 8, &constants, 0);
        out.push((enc::decode(&body).text(false), body));
    }
    out
}

/// The instantiations a rule is proved under: each MODE on its host, the strict hosts, and
/// a host that flushes or keeps each operation's denormals on its own.
const AT: [(&str, Mode, Profile); 5] = [
    ("kept", Mode::SPEC, Profile::d3d(Denormals::Preserve)),
    ("flushed", Mode::TITLE, Profile::d3d(Denormals::Flush)),
    ("kept, strict host", Mode::SPEC, Profile::strict(Denormals::Preserve)),
    ("flushed, strict host", Mode::TITLE, Profile::strict(Denormals::Flush)),
    ("per operation", Mode::SPEC, Profile::d3d(Denormals::Any)),
];

fn proved(z3: &super::smt::Solver, rule: &SynthRule) -> Vec<String> {
    let mut lines = Vec::new();
    for &opcode in rule.opcodes {
        for (form, body) in programs(opcode) {
            for amd in [false, true] {
                let off = with_options(&under("off", amd), || Program::new(&form, body.clone()));
                let mut p = with_options(&under(rule.family, amd), || Program::new(&form, body.clone()));
                assert_ne!(p.shader.dxil, off.shader.dxil, "{} does not change {form}", rule.id);
                p.floats = [false; 4];
                for (at, mode, profile) in AT {
                    let checked = smt_tv::check(z3, &p, mode, profile);
                    let host = if amd { "AMD host" } else { "plain host" };
                    lines.push(format!("{}\t{form}\t{host}\t{at}\t{}\t{:.0?}", rule.id, checked.verdict, checked.took));
                    assert_eq!(checked.verdict, Verdict::Proved, "{}: {form}, {host}, {at}", rule.id);
                }
            }
        }
    }
    lines
}

/// Each rule's DXIL, as the translator makes it with the rule's family on, stores what the
/// table says for every input, on a plain and an AMD host, under each instantiation.
#[test]
fn each_rule_is_proved_on_the_dxil_it_makes() {
    let Some(z3) = solver("vir::synth_rules::each_rule_is_proved_on_the_dxil_it_makes") else { return };
    for rule in SYNTH_RULES {
        proved(z3, rule).iter().for_each(|l| println!("{l}"));
    }
}

/// Every operand of an instruction taken from `values`.
fn tuples(values: &[u32], n: usize) -> Vec<[u32; 4]> {
    let mut out = vec![[0; 4]];
    for at in 0..n {
        out = out.iter().flat_map(|t| values.iter().map(move |&x| {
            let mut t = *t;
            t[at] = x;
            t
        })).collect();
    }
    out
}

/// Width 0, fields that run past bit 31, offsets of 32 and more, all ones, the 24-bit and
/// sign boundaries.
const EDGES: [u32; 12] = [0, 1, 8, 24, 31, 32, 33, 0x00FF_FFFF, 0x0100_0000, 0x7FFF_FFFF, 0x8000_0000, u32::MAX];

#[test]
fn the_edges_are_those_the_rules_need() {
    let cases = tuples(&EDGES, 3);
    assert_eq!(cases.len(), 1728);
    assert!(cases.iter().any(|c| c[2] == 0));
    assert!(cases.iter().any(|c| c[1] & 31 != 0 && (c[1] & 31) + (c[2] & 31) >= 32));
    assert!(cases.iter().any(|c| c[1] >= 32 && c[1] & 31 != 0));
    assert!(cases.contains(&[u32::MAX, u32::MAX, u32::MAX, 0]));
}

#[cfg(windows)]
mod gpu {
    use super::super::interp::pure;
    use super::super::spec::Expr;
    use super::*;
    use crate::emit::buffer_tests::gpu::{build_valu_cs, run_cases};

    /// The instruction on `v1`, `v2`, `v3` (the root constants) into `v0`; a scalar one on
    /// `s0`, `s1` into `s20`, then `v0`.
    fn body(opcode: &str, n: usize) -> Vec<u32> {
        if opcode.starts_with("s_") {
            return [enc::words(opcode, 20, &[0, 1], 0), enc::words("v_mov_b32", 0, &[20], 0)].concat();
        }
        enc::words(opcode, 0, &[v(1), v(2), v(3)][..n], 0)
    }

    /// Each rule's instruction, translated with its family on, run on the host GPU and on
    /// WARP (those there are) over every tuple of [`EDGES`], stores what the table says.
    #[test]
    fn each_rule_runs_on_the_host_gpu_as_the_table_says() {
        for rule in SYNTH_RULES {
            for &opcode in rule.opcodes {
                let entry = table::entry(opcode).expect("an entry");
                let n = entry.roles.len();
                let value = match &entry.writes[0].value {
                    Expr::Masked(lanes) => lanes.as_ref(),
                    other => other,
                };
                let off = with_options(&under("off", true), || build_valu_cs(&body(opcode, n)));
                let on = with_options(&under(rule.family, true), || build_valu_cs(&body(opcode, n)));
                assert_ne!(on.dxil, off.dxil, "{} does not change {opcode}", rule.id);
                let cases = tuples(&EDGES, n);
                let mut wrong = Vec::new();
                run_cases(&on, &cases, |backend, case, got| {
                    let want = pure(value, &case[..n]);
                    if got != want {
                        wrong.push(format!("{backend}: {opcode} {:x?} = {got:#x}, the table {want:#x}", &case[..n]));
                    }
                });
                println!("{} {opcode}: {} cases, {} wrong", rule.id, cases.len(), wrong.len());
                assert!(wrong.is_empty(), "{}", wrong.iter().take(16).cloned().collect::<Vec<_>>().join("\n"));
            }
        }
    }
}
