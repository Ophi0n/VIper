//! The exchange with rj-arith, AMD rocjitsu's arithmetic library (`scripts/oracles/rj_arith`,
//! CI Linux): [`write_the_rj_arith_cases`] writes, for every opcode both describe, inputs and
//! what the interpreter derived from the table makes of them; `rj_oracle` appends rj-arith's
//! result under rocjitsu's rdna2 routing; [`rj_arith_against_the_derived_interpreter`] reads
//! the lines back and reports each difference, with no Rust call into C. MODE on both sides:
//! nearest-even, denormals kept; rj-arith runs with IEEE clear and set.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use super::super::enc::{self, v};
use super::super::harness::{self, SPECIAL};
use super::super::interp::Wave;
use super::super::table;

/// The opcodes, by the decoder's names, with the entry point `rj_oracle` calls for each.
/// `v_mac_legacy_f32` is VOP2 6, which rocjitsu's rdna2 executor runs as V_FMAC_LEGACY_F32.
const OPCODES: [&str; 15] = [
    "v_add_f32",
    "v_sub_f32",
    "v_mul_f32",
    "v_mul_legacy_f32",
    "v_min_f32",
    "v_max_f32",
    "v_fma_f32",
    "v_fmac_f32",
    "v_mac_legacy_f32",
    "v_cvt_f32_i32",
    "v_cvt_f32_u32",
    "v_cvt_i32_f32",
    "v_cvt_u32_f32",
    "v_cvt_f16_f32",
    "v_cvt_f32_f16",
];

/// The old destination where an opcode reads it or writes half of it.
const OLD: u32 = 0xA5A5_A5A5;
const THIRD: [u32; 7] = [0, 0x8000_0000, 0x3F80_0000, 0x7F80_0001, 0x7FC0_0000, 1, OLD];

/// Inputs `(a, b, c)` for an opcode of `n` value sources (`c` is also the old destination).
fn inputs(n: usize) -> Vec<[u32; 3]> {
    let mut seed = 0x1234_5678;
    let mut out: Vec<[u32; 3]> = match n {
        1 => SPECIAL.iter().map(|&a| [a, 0, OLD]).collect(),
        2 => SPECIAL.iter().flat_map(|&a| SPECIAL.iter().map(move |&b| [a, b, OLD])).collect(),
        _ => SPECIAL.iter().flat_map(|&a| SPECIAL.iter().flat_map(move |&b| THIRD.iter().map(move |&c| [a, b, c]))).collect(),
    };
    for _ in 0..256 {
        out.push([harness::next(&mut seed), harness::next(&mut seed), harness::next(&mut seed)]);
    }
    out
}

/// What the derived interpreter leaves in `v8` for each input, `v8` holding `c` before.
fn derived(name: &str, cases: &[[u32; 3]]) -> Vec<u32> {
    let roles = table::entry(name).expect("a table entry").roles.len();
    let inst = enc::decode(&enc::words(name, 8, &[v(1), v(2), v(3)][..roles], 0));
    let memory = |_: u64| 0;
    let mut out = Vec::new();
    for chunk in cases.chunks(32) {
        let mut w = Wave::new(false, 32, &memory);
        for (lane, [a, b, c]) in chunk.iter().enumerate() {
            (w.v[1][lane], w.v[2][lane], w.v[3][lane], w.v[8][lane]) = (*a, *b, *c, *c);
        }
        w.step(&inst).unwrap_or_else(|why| panic!("{name}: {why}"));
        out.extend((0..chunk.len()).map(|lane| w.v[8][lane]));
    }
    out
}

fn path(var: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_else(|_| panic!("{var}")))
}

/// Writes `<opcode> <ieee> <a> <b> <c> <viper>` for every case to `RJ_ARITH_CASES`.
#[test]
#[ignore = "writes the rj-arith exchange file (CI Linux: .github/workflows/oracles.yml)"]
fn write_the_rj_arith_cases() {
    let mut out = String::new();
    for name in OPCODES {
        let n = table::entry(name).expect("a table entry").roles.len() + usize::from(name.contains("mac"));
        let cases = inputs(n);
        for (case, viper) in cases.iter().zip(derived(name, &cases)) {
            for ieee in 0..2 {
                let _ = writeln!(out, "{name} {ieee} {:08x} {:08x} {:08x} {viper:08x}", case[0], case[1], case[2]);
            }
        }
    }
    std::fs::write(path("RJ_ARITH_CASES"), out).expect("the cases");
}

fn nan(x: u32, half: bool) -> bool {
    if half { x & 0x7C00 == 0x7C00 && x & 0x3FF != 0 } else { x & 0x7F80_0000 == 0x7F80_0000 && x & 0x7F_FFFF != 0 }
}

/// What a difference is: both NaNs (sign or payload), or another value.
fn kind(name: &str, viper: u32, rj: u32) -> &'static str {
    let half = name == "v_cvt_f16_f32";
    let (v, r) = if half { (viper & 0xFFFF, rj & 0xFFFF) } else { (viper, rj) };
    if v == r && viper != rj {
        "high half"
    } else if nan(v, half) && nan(r, half) {
        "nan"
    } else {
        "value"
    }
}

/// Reads `rj_oracle`'s output (`RJ_ARITH_RESULTS`) and writes the report to
/// `VIPER_ORACLE_REPORT`: per opcode and IEEE, agreements and differences by kind, with the
/// first differences of each kind. Fails only where a line is missing or rj-arith refused one.
#[test]
#[ignore = "needs rj_oracle's output (CI Linux: .github/workflows/oracles.yml)"]
fn rj_arith_against_the_derived_interpreter() {
    let results = std::fs::read_to_string(path("RJ_ARITH_RESULTS")).expect("rj_oracle's output");
    let mut counts: BTreeMap<(String, String), BTreeMap<&str, usize>> = BTreeMap::new();
    let mut examples: BTreeMap<(String, &str), Vec<String>> = BTreeMap::new();
    let mut refused = Vec::new();
    for line in results.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let [name, ieee, a, b, c, viper, rj, status] = f[..] else { panic!("a line of eight fields: {line}") };
        if status != "0" {
            refused.push(line.to_owned());
            continue;
        }
        let word = |x: &str| u32::from_str_radix(x, 16).expect("a hex word");
        let (viper, rj) = (word(viper), word(rj));
        let verdict = if viper == rj { "agree" } else { kind(name, viper, rj) };
        *counts.entry((name.to_owned(), ieee.to_owned())).or_default().entry(verdict).or_default() += 1;
        let shown = examples.entry((name.to_owned(), verdict)).or_default();
        if verdict != "agree" && shown.len() < 8 {
            shown.push(format!("ieee={ieee} a={a} b={b} c={c} viper={viper:08x} rj-arith={rj:08x}"));
        }
    }
    let mut report = String::from("rj-arith (rocjitsu rdna2 routing) against the derived interpreter\n");
    for ((name, ieee), by) in &counts {
        let _ = writeln!(report, "{name:18} ieee={ieee} {by:?}");
    }
    for ((name, verdict), lines) in &examples {
        if !lines.is_empty() {
            let _ = writeln!(report, "\n{name} {verdict}:\n  {}", lines.join("\n  "));
        }
    }
    let _ = writeln!(report, "\nrefused by rj-arith: {}\n  {}", refused.len(), refused.iter().take(20).cloned().collect::<Vec<_>>().join("\n  "));
    std::fs::write(path("VIPER_ORACLE_REPORT"), &report).expect("the report");
    println!("{report}");
    let expected: usize = OPCODES.len();
    assert_eq!(counts.keys().map(|(n, _)| n).collect::<std::collections::BTreeSet<_>>().len(), expected, "an opcode has no result");
    assert!(refused.is_empty(), "rj-arith refused {} cases", refused.len());
}

#[test]
fn every_opcode_of_the_exchange_is_in_the_table() {
    for name in OPCODES {
        assert!(table::entry(name).is_some(), "{name}");
        assert_eq!(derived(name, &[[0x3F80_0000, 0x4000_0000, 0]]).len(), 1, "{name}");
    }
}
