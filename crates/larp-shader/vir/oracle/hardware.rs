//! rocjitsu's hardware vectors (`rocjitsu.toml`) against VIper's three readings of an
//! instruction: the interpreter derived from the table, the hand-written console interpreter
//! (`difftest/console.rs`) and the translation, run on the DXIL interpreter under the host
//! model of the captured device. A difference is a finding: [`FINDINGS`] lists each with the
//! reading that differs, and the register (`docs/viper/nuit/desaccords`) says what it means.
//! No vector changes a spec here.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::emit::{HostModel, Options, with_options};
use crate::gfx10::Instruction;
use crate::native::ModeBits;

use super::super::enc::{self, LIT, VCC, k, v};
use super::super::harness::{self, Built, THREADS, World};
use super::super::interp::Wave;
use super::{decoder_names, hex, text};

const FIXTURE: &str = include_str!("rocjitsu.toml");

/// What a reading made of a vector.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    Agrees,
    Differs(u64),
    /// The translation stores a value DXIL leaves to the host (`difftest/dxil.rs`).
    Host,
    /// Not run, and why.
    Out(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Reading {
    Derived,
    Console,
    Translation,
}

const READINGS: [Reading; 3] = [Reading::Derived, Reading::Console, Reading::Translation];

/// Every difference between a vector and a reading of VIper, with its cause: a question of the
/// register (`docs/viper/nuit/desaccords`) or a `mode-` setting VIper does not model. A new
/// difference fails the test, and so does one that goes away, until this file says why.
const FINDINGS: &str = include_str!("rocjitsu_findings.toml");

fn findings() -> toml::Table {
    FINDINGS.parse().expect("rocjitsu_findings.toml parses")
}

fn reading(name: &str) -> Reading {
    match name {
        "derived" => Reading::Derived,
        "console" => Reading::Console,
        "translation" => Reading::Translation,
        _ => panic!("no reading {name}"),
    }
}

fn vectors() -> Vec<toml::Table> {
    let doc: toml::Table = FIXTURE.parse().expect("rocjitsu.toml parses");
    let list = doc["vector"].as_array().expect("[[vector]] entries");
    list.iter().map(|v| v.as_table().expect("a vector is a table").clone()).collect()
}

/// The ids of the vectors.
pub(super) fn ids() -> BTreeSet<String> {
    vectors().iter().map(|t| text(t, "id").to_owned()).collect()
}

/// The MAC form of a MAD vector without modifiers: rocjitsu calibrates gfx1010's MAC and MAD
/// as one function (`lib/arith/COVERAGE.md`, "RDNA1 (`gfx1010`) FP32 MAC/MAD"), and the
/// table describes the MAC forms only.
fn mac(t: &toml::Table) -> Option<toml::Table> {
    let name = match text(t, "opcode") {
        "v_mad_f32" => "v_mac_f32",
        "v_mad_legacy_f32" => "v_mac_legacy_f32",
        _ => return None,
    };
    let plain = ["omod", "clamp", "neg", "abs"].iter().all(|k| !t.contains_key(*k));
    if !plain || text(t, "form") != "VOP3" {
        return None;
    }
    let mut m = t.clone();
    m.insert("id".into(), format!("{}/mac", text(t, "id")).into());
    m.insert("opcode".into(), name.into());
    m.insert("form".into(), "MAC".into());
    Some(m)
}

/// The vectors, each MAD one followed by its MAC form.
fn runs() -> Vec<toml::Table> {
    vectors().into_iter().flat_map(|t| std::iter::once(t.clone()).chain(mac(&t))).collect()
}

fn wave64(t: &toml::Table) -> bool {
    text(t, "wave") == "64"
}

fn compare(t: &toml::Table) -> bool {
    text(t, "opcode").starts_with("v_cmp")
}

fn bits(list: Option<&toml::Value>) -> u32 {
    let Some(list) = list.and_then(toml::Value::as_array) else { return 0 };
    list.iter().enumerate().fold(0, |m, (i, b)| m | u32::from(b.as_integer() == Some(1) || b.as_bool() == Some(true)) << i)
}

/// The VOP3 form of `name` on `v1` to `v3`, result in `v8`, with the vector's modifiers.
fn vop3(t: &toml::Table, name: &str) -> Result<Vec<u32>, String> {
    use crate::gfx10::Encoding::*;
    let (encoding, op) = enc::opcode(name).ok_or(format!("the decoder knows no {name}"))?;
    let op = u32::from(op)
        + match encoding {
            Vop2 => 0x100,
            Vop1 => 0x180,
            _ => 0,
        };
    let omod = match text(t, "omod") {
        "mul2" => 1,
        "mul4" => 2,
        "div2" => 3,
        _ => 0,
    };
    let clamp = u32::from(t.get("clamp").and_then(toml::Value::as_bool) == Some(true));
    let src = |key: &str, reg: u32| if t.contains_key(key) { v(reg) } else { k(0) };
    let (abs, neg) = (bits(t.get("abs")), bits(t.get("neg")));
    Ok(vec![
        0x35 << 26 | op << 16 | clamp << 15 | abs << 8 | 8,
        src("src0", 1) | src("src1", 2) << 9 | src("src2", 3) << 18 | omod << 27 | neg << 29,
    ])
}

/// The vector's own SDWA or DPP words, moved to the harness's registers: `src0` in `v1`,
/// `vsrc1` in `v2`, the result in `v8`.
fn moved(t: &toml::Table) -> Result<Vec<u32>, String> {
    let words: Vec<u32> = (t.get("words").and_then(toml::Value::as_array).into_iter().flatten())
        .filter_map(|w| w.as_str().and_then(hex))
        .map(|w| w as u32)
        .collect();
    let [mut w0, ext] = words[..] else { return Err("no words".into()) };
    let opcode = w0 >> 25;
    if opcode != 0x3E {
        w0 = w0 & !(0xFF << 17) | 8 << 17;
    }
    if opcode != 0x3F {
        w0 = w0 & !(0xFF << 9) | 2 << 9;
    }
    Ok(vec![w0, ext & !0xFF | 1])
}

/// The console code of a vector on the harness's registers: sources in `v1` to `v3` (a
/// 64-bit one in `v[1:2]`), the old destination written to `v8` first, the result in `v8` (a
/// compare's mask as one bit per lane).
fn body(t: &toml::Table) -> Result<Vec<u32>, String> {
    let name = text(t, "opcode");
    if name.starts_with("v_interp_") {
        return Err("interpolation: the translation makes it the host's attribute interpolation (io.rs)".into());
    }
    let mut code = Vec::new();
    if let Some(old) = hex(text(t, "old")) {
        code.extend(enc::words("v_mov_b32", 8, &[LIT], old as u32));
    }
    code.extend(match text(t, "form") {
        "VOP3" => vop3(t, name)?,
        "VOP2" => [enc::words(name, 8, &[v(1), v(2)], 0), vec![hex(text(t, "k")).ok_or("no literal")? as u32]].concat(),
        "MAC" => [enc::words("v_mov_b32", 8, &[v(3)], 0), enc::words(name, 8, &[v(1), v(2)], 0)].concat(),
        "SDWA" | "DPP16" => moved(t)?,
        form => return Err(format!("form {form}")),
    });
    if compare(t) {
        code.extend(enc::words("v_cndmask_b32", 8, &[k(0), k(1), VCC], 0));
    }
    Ok(code)
}

/// A per-lane operand as rocjitsu's DPP tests write it.
fn formula(text: &str, lane: u32) -> Option<u32> {
    Some(match text.split_once("= ")?.1 {
        "lane" => lane,
        "lane ^ (lane >> 5)" => lane ^ (lane >> 5),
        "0x10000 | lane" => 0x10000 | lane,
        "0x20000 | (lane & ~3) | (lane >> 5)" => 0x20000 | (lane & !3) | (lane >> 5),
        _ => return None,
    })
}

/// `v1` to `v3` in lane `lane` of its wave.
fn inputs(t: &toml::Table, lane: u32) -> Result<[u32; 3], String> {
    let mut regs = [0; 3];
    for (key, slot) in [("src0", 0), ("src1", 1), ("src2", 2)] {
        let Some(value) = t.get(key).and_then(toml::Value::as_str) else { continue };
        let x = hex(value).or_else(|| formula(value, lane).map(u64::from)).ok_or(format!("{key} = {value}"))?;
        regs[slot] = x as u32;
        if x >> 32 != 0 {
            regs[slot + 1] = (x >> 32) as u32;
        }
    }
    Ok(regs)
}

fn width(t: &toml::Table) -> u32 {
    if wave64(t) { 64 } else { 32 }
}

fn world(t: &toml::Table) -> Result<World, String> {
    let n = THREADS as usize;
    let mut columns = vec![0; harness::INPUTS * n];
    for thread in 0..THREADS {
        for (c, x) in inputs(t, thread % width(t))?.into_iter().enumerate() {
            columns[c * n + thread as usize] = x;
        }
    }
    Ok(World { constants: [0; 4], input: enc::bytes(&columns), output: enc::bytes(&vec![0xDEAD_BEEF; (harness::OUTPUTS + 1) * n]) })
}

/// The result of the first wave from its lanes' `v8`.
fn result(t: &toml::Table, lane: impl Fn(u32) -> u32) -> u64 {
    if !compare(t) {
        return lane(0).into();
    }
    (0..width(t)).fold(0, |mask, l| mask | u64::from(lane(l) & 1) << l)
}

fn judge(t: &toml::Table, got: u64) -> Verdict {
    if hex(text(t, "expected")) == Some(got) { Verdict::Agrees } else { Verdict::Differs(got) }
}

fn decoded(code: &[u32]) -> Vec<Instruction> {
    let mut insts = crate::gfx10::decode(&enc::bytes(&[code, &[enc::sopp("s_endpgm", 0)]].concat())).expect("the body decodes");
    insts.pop();
    insts
}

fn derived(t: &toml::Table, code: &[u32]) -> Verdict {
    let memory = |_: u64| 0;
    let mut w = Wave::new(wave64(t), width(t) as usize, &memory);
    for l in 0..width(t) {
        let Ok(regs) = inputs(t, l) else { return Verdict::Out("inputs".into()) };
        for (c, x) in regs.into_iter().enumerate() {
            w.v[1 + c][l as usize] = x;
        }
    }
    for inst in decoded(code) {
        if let Err(why) = w.step(&inst) {
            return Verdict::Out(format!("{}: {why}", inst.name().unwrap_or("?")));
        }
    }
    judge(t, result(t, |l| w.v[8][l as usize]))
}

fn caught(run: impl FnOnce() -> World) -> Result<World, String> {
    catch_unwind(AssertUnwindSafe(run)).map_err(|e| {
        let text = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()));
        text.unwrap_or_default().lines().next().unwrap_or("").chars().take(90).collect()
    })
}

fn stored(t: &toml::Table, out: Result<World, String>) -> Verdict {
    match out {
        Ok(world) => judge(t, result(t, |l| harness::dword(&world.output, l as usize))),
        Err(why) if why.contains("is undefined in lane") => Verdict::Host,
        Err(why) => Verdict::Out(why),
    }
}

fn console(t: &toml::Table, code: &[u32], world: &World) -> Verdict {
    stored(t, caught(|| harness::run_console(code, wave64(t), world)))
}

/// The host the captured device is: an AMD RDNA 2 or an AMD RDNA 1.
fn host(t: &toml::Table) -> HostModel {
    HostModel { amd: true, rdna2: text(t, "device") == "gfx1030", max_wave: 64, ..HostModel::default() }
}

/// The values a MODE field of the vector takes: a list where the test asserts the same result
/// under each, else the one it gives; none where it gives none.
fn values<'t>(t: &'t toml::Table, key: &str) -> Vec<&'t toml::Value> {
    match t.get(key) {
        Some(toml::Value::Array(list)) => list.iter().collect(),
        Some(one) => vec![one],
        None => Vec::new(),
    }
}

/// A denormal field of the vector as FLOAT_MODE's pair: the high bit keeps output denormals,
/// the low one input denormals.
fn denormals(name: &str) -> u8 {
    match name {
        "keep" => 3,
        "flush_out" => 1,
        "flush_in" => 2,
        "flush" => 0,
        other => panic!("denormals {other}"),
    }
}

fn set(v: &toml::Value) -> bool {
    v.as_integer() == Some(1) || v.as_bool() == Some(true)
}

/// The MODE bits a program of the vector starts with, one for each combination of the values
/// it lists of the fields the translation reads (denormals, IEEE, DX10_CLAMP); a field the
/// vector does not give is the title's.
fn modes(t: &toml::Table) -> Vec<ModeBits> {
    let title = ModeBits::TITLE;
    let pairs = |key: &str, at: u32, title: u8| -> Vec<u8> {
        let given: Vec<u8> = values(t, key).iter().map(|v| denormals(v.as_str().expect("a denormal mode")) << at).collect();
        if given.is_empty() { vec![title & 3 << at] } else { given }
    };
    let bits = |key: &str| -> Vec<Option<bool>> {
        let given: Vec<Option<bool>> = values(t, key).into_iter().map(|v| Some(set(v))).collect();
        if given.is_empty() { vec![None] } else { given }
    };
    let mut out = Vec::new();
    for f32 in pairs("denorm_f32", 4, title.float) {
        for f16 in pairs("denorm_f16", 6, title.float) {
            for &ieee in &bits("ieee") {
                for &dx10_clamp in &bits("dx10_clamp") {
                    out.push(ModeBits { float: f32 | f16, ieee, dx10_clamp });
                }
            }
        }
    }
    out
}

/// The translation of the vector's code as a program starting with each of its [`modes`]: the
/// first that does not agree, else agreement.
fn translation(t: &toml::Table, code: &[u32], world: &World) -> Verdict {
    let options = Options::from_vars(|_| None, host(t));
    let run = |mode: ModeBits| {
        caught(|| {
            with_options(&options, || {
                let (module, shader, wave) = Built::under(code, wave64(t), mode).translate();
                harness::run_host(&module, &shader, world, wave.map_or(width(t) as usize, |n| n as usize))
            })
        })
    };
    modes(t).into_iter().map(|mode| stored(t, run(mode))).find(|v| *v != Verdict::Agrees).unwrap_or(Verdict::Agrees)
}

fn verdicts(t: &toml::Table) -> [Verdict; 3] {
    let (code, world) = match body(t).and_then(|code| Ok((code, world(t)?))) {
        Ok(ready) => ready,
        Err(why) => return [(); 3].map(|_| Verdict::Out(why.clone())),
    };
    [derived(t, &code), console(t, &code, &world), translation(t, &code, &world)]
}

fn shown(value: Option<&toml::Value>) -> String {
    match value {
        Some(toml::Value::String(s)) => s.clone(),
        Some(toml::Value::Array(a)) => a.iter().map(|x| shown(Some(x))).collect::<Vec<_>>().join("|"),
        Some(x) => x.to_string(),
        None => "-".into(),
    }
}

fn mode(t: &toml::Table) -> String {
    let keys = ["round_f32", "denorm_f32", "denorm_f16", "ieee", "dx10_clamp", "omod", "clamp", "neg", "abs"];
    keys.iter().filter(|k| t.contains_key(**k)).map(|k| format!("{k}={}", shown(t.get(*k)))).collect::<Vec<_>>().join(" ")
}

#[test]
fn every_vector_names_a_decoder_opcode_and_its_source() {
    let all = vectors();
    let names: BTreeSet<&str> = decoder_names().into_iter().map(|(_, _, n)| n).collect();
    let ids: BTreeSet<&str> = all.iter().map(|t| text(t, "id")).collect();
    assert_eq!(ids.len(), all.len(), "a vector id is used twice");
    for t in &all {
        let id = text(t, "id");
        assert!(matches!(text(t, "device"), "gfx1030" | "gfx1010"), "{id}: device");
        assert!(matches!(text(t, "evidence"), "capture" | "inferred"), "{id}: evidence");
        assert!(text(t, "source").rsplit_once(':').is_some_and(|(_, line)| line.parse::<u32>().is_ok()), "{id}: source");
        assert!(names.contains(text(t, "opcode")), "{id}: the decoder knows no {}", text(t, "opcode"));
        assert!(hex(text(t, "expected")).is_some(), "{id}: expected");
    }
    for device in ["gfx1030", "gfx1010"] {
        assert!(all.iter().filter(|t| text(t, "device") == device).count() >= 50, "{device}");
    }
}

#[test]
fn every_finding_has_a_cause_the_register_knows() {
    let questions = super::register::ids();
    for (id, finding) in findings() {
        let cause = text(finding.as_table().expect("a finding is a table"), "cause");
        assert!(cause.starts_with("mode-") || questions.contains(cause), "{id}: no question {cause} in the register");
    }
}

/// On gfx1030 with f16 output denormals kept, as the title's FLOAT_MODE 0xC0 keeps them, the
/// hardware ignores OMOD on an f16 result whatever IEEE says, and so does the translation
/// since the OMOD rule of `viper/verify-fixes` (`LARP_OMOD=always` restores the old one).
/// Register: `omod`, `omod-ordre`.
#[test]
fn omod_on_an_f16_result_under_the_titles_float_mode() {
    let all = vectors();
    for id in ["f16omod-015", "f16omod-017", "f16omod-019", "f16omod-021", "sdwa1030-006"] {
        let t = all.iter().find(|t| text(t, "id") == id).expect("the vector");
        let (code, world) = (body(t).expect("a runnable vector"), world(t).expect("its inputs"));
        assert_eq!(translation(t, &code, &world), Verdict::Agrees, "{id}");
    }
}

/// Runs every vector on the three readings, prints each result (`--nocapture`) and holds the
/// differences to [`FINDINGS`].
#[test]
fn hardware_vectors_against_the_three_readings() {
    let mut report = String::new();
    let mut found = BTreeSet::new();
    let mut counts = [[0usize; 3]; 3];
    for t in runs() {
        let verdicts = verdicts(&t);
        let _ = write!(report, "{:16} {} {:9} {:18} {:6} {:12}", text(&t, "id"), text(&t, "device"), text(&t, "evidence"), text(&t, "opcode"), text(&t, "form"), text(&t, "expected"));
        for (reading, verdict) in READINGS.iter().zip(&verdicts) {
            let (column, shown) = match verdict {
                Verdict::Agrees => (0, "=".to_owned()),
                Verdict::Differs(got) => (1, format!("{got:#010x}")),
                Verdict::Host => (1, "host".to_owned()),
                Verdict::Out(why) => (2, format!("({why})")),
            };
            counts[*reading as usize][column] += 1;
            if column == 1 {
                found.insert((text(&t, "id").to_owned(), *reading));
            }
            let _ = write!(report, " | {reading:?} {shown}");
        }
        let _ = writeln!(report, " | {}", mode(&t));
    }
    for (reading, [agree, differ, out]) in READINGS.iter().zip(counts) {
        let _ = writeln!(report, "{reading:?}: {agree} agree, {differ} differ, {out} not run");
    }
    println!("{report}");
    let pinned: BTreeSet<(String, Reading)> = (findings().into_iter())
        .flat_map(|(id, f)| {
            let readings = f.get("readings").and_then(toml::Value::as_array).cloned().unwrap_or_default();
            readings.into_iter().map(move |r| (id.clone(), reading(r.as_str().unwrap_or(""))))
        })
        .collect();
    let new: Vec<_> = found.difference(&pinned).collect();
    let gone: Vec<_> = pinned.difference(&found).collect();
    assert!(new.is_empty() && gone.is_empty(), "new differences {new:?}, settled ones {gone:?}");
}
