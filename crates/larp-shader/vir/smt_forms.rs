//! Translation validation form by form (`docs/viper/nuit/validation-traductions.md`).
//!
//! A form is one instruction in one encoding with its operands and modifiers, run on a
//! thread's inputs (`v1` to `v3`, the root constants `s0` to `s3`) by the smallest console
//! program that makes it observable: what sets the VCC or SCC it reads, then the
//! instruction, then what copies its masks and SCC into `v8` to `v11`. Each program is
//! translated by the shipped translator and validated by `smt_tv` against the table under
//! each instantiation ([`AT`]): the console's MODE with denormals kept or flushed, on a
//! host that treats denormals the same way and leaves every other DXIL freedom free; where
//! that is refuted, again on a host whose other freedoms are the console's
//! (`Profile::strict`), which tells a counterexample made of the host's freedom from one
//! that is not.
//!
//! The verdicts are written as JSON (`{"schema": "viper.tv/1", "verdicts": [..]}`), a
//! record for each form and MODE, as `viper-lab verify catalog --tv` reads them:
//!
//! ```sh
//! cargo test -p larp-shader --release --lib vir::smt_forms::every_form -- --ignored --nocapture
//! ```
//!
//! writes `docs/viper/nuit/tv/verdicts.json` (`LARP_TV_JSON` names another file) and, of
//! each opcode and verdict that is not a proof, the first counterexample as a program of
//! `difftest/corpus/tv/` (`LARP_TV_CORPUS` names another folder, `none` writes none),
//! which [`the_counterexamples_are_kept`] replays.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::enc::{self, EXEC, Mods, ONES, VCC, k, v};
use super::smt::{Solver, Value, Verdict, solver};
use super::smt_expr::Mode;
use super::smt_fp::{self, Denormals, Form as Guard, Host, Profile, fused_legacy};
use super::smt_tv::{self, Checked, Program, Reading};
use super::spec::{Domain, Dst, Entry, Expr, Modifiers, Role, Status, Un, bind_modified, is_float};
use super::table::entries;
use super::types::Class;

/// One form and the console program that runs it.
#[derive(Clone)]
pub struct Form {
    pub opcode: &'static str,
    /// The encoding of the instruction under test, as AMD's guide names it.
    pub encoding: String,
    /// The instruction under test, as the disassembler writes it.
    pub form: String,
    pub body: Vec<u32>,
    pub floats: [bool; 4],
    /// The console read otherwise than by the table, and the name of that reading.
    pub reading: Option<(&'static str, Reading)>,
    /// Whether a float operation is in the form (the per-operation host is then asked).
    pub float: bool,
    /// Whether the form clamps (DX10_CLAMP clear is then asked).
    pub clamp: bool,
    /// The translator's switches the form is translated with (none: the defaults).
    pub settings: &'static [(&'static str, &'static str)],
    /// Decided in parts: `v8` is this written form of `smt_fp` for every input, which
    /// `smt_fma.rs` holds to the console's result (one question whole is two multipliers
    /// the solver does not decide).
    pub parts: Option<Written>,
}

/// A written form of `smt_fp` over the inputs `v1` to `v3` as floats.
pub type Written = fn(&mut Host, &[String]) -> String;

/// What the parts of [`Form::parts`] stand on (`vir/smt_fma.rs`).
const PARTS: &str = "decided in parts (vir/smt_fma.rs): the module is the written form for every input on hosts that keep and that flush (z3); the product of two f32s is exact in f64 (z3); the rounding to odd of the double sum, then to nearest f32, is one rounding (z3); special inputs and the legacy guard (z3); TwoSum's exactness (Knuth's theorem) as docs/viper/nuit/corrections-traducteur.md records it; the module agrees with f32::mul_add on every special triple and 2^22 random ones (dxil.rs)";

/// A console MODE and a host, by name.
#[derive(Clone, Copy)]
pub struct At {
    pub name: &'static str,
    pub mode: Mode,
    pub profile: Profile,
}

/// The two instantiations a verdict is of: the console's MODE and a host that treats f32
/// denormals alike, every other host freedom free.
pub const AT: [At; 2] = [
    At { name: "kept", mode: Mode::SPEC, profile: Profile::d3d(Denormals::Preserve) },
    At { name: "flushed", mode: Mode::TITLE, profile: Profile::d3d(Denormals::Flush) },
];

/// Asked where a form has float operations: each host operation flushes or keeps on its
/// own (DXIL's `any`, the translator's modules declaring no mode). Reported, not part of
/// the verdict.
pub const PER_OPERATION: At = At { name: "per operation", mode: Mode::SPEC, profile: Profile::d3d(Denormals::Any) };

/// Asked where a form clamps: MODE's DX10_CLAMP clear, the clamp passing a NaN.
pub const DX10_CLEAR: At = At { name: "DX10_CLAMP clear", mode: Mode { dx10_clamp: false, ..Mode::SPEC }, profile: Profile::d3d(Denormals::Preserve) };

fn strict(at: At) -> At {
    At { profile: Profile::strict(at.profile.denormals), ..at }
}

fn w(name: &str, dst: u32, src: &[u32]) -> Vec<u32> {
    enc::words(name, dst, src, 0)
}

/// VCC from the inputs: lane 0's bit is `v3 > v1`.
fn set_vcc() -> Vec<u32> {
    w("v_cmp_gt_u32", 0, &[v(3), v(1)])
}

/// An SGPR mask from the inputs, by a compare in its VOP3 form.
fn set_mask(sgpr: u32) -> Vec<u32> {
    enc::vop3("v_cmp_gt_u32", sgpr, &[v(3), v(1)], Mods::default())
}

/// SCC from the root constants: `s2 < s3`.
fn set_scc() -> Vec<u32> {
    w("s_cmp_lt_u32", 0, &[2, 3])
}

/// Lane 0's bit of `mask` into `v<dst>`, as 1 or 0.
fn observe_mask(dst: u32, mask: u32) -> Vec<u32> {
    w("v_cndmask_b32", dst, &[k(0), k(1), mask])
}

fn observe_scc() -> Vec<u32> {
    [w("s_cselect_b32", 17, &[k(1), k(0)]), w("v_mov_b32", 9, &[17])].concat()
}

fn reads(e: &Entry, f: fn(&Expr) -> bool) -> bool {
    let mut found = false;
    for x in &e.writes {
        x.value.walk(&mut |y| found |= f(y));
    }
    found
}

impl Form {
    fn new(e: &'static Entry, inst: &[u32], before: &[u32], after: &[u32], floats: [bool; 4]) -> Form {
        let decoded = enc::decode(inst);
        let mut encoding = format!("{:?}", decoded.encoding).to_uppercase();
        if encoding == "VOP3" && e.writes.iter().any(|x| x.dst == Dst::Carry) {
            encoding.push('B');
        }
        let mods = bind_modified(&decoded, false).map(|(_, m)| m).unwrap_or_default();
        Form {
            opcode: e.name,
            encoding,
            form: decoded.text(false),
            body: [before, inst, after].concat(),
            floats,
            reading: None,
            float: e.mode || mods != Modifiers::default(),
            clamp: mods.clamp,
            settings: &[],
            parts: None,
        }
    }

    fn with(mut self, settings: &'static [(&'static str, &'static str)], parts: Written) -> Form {
        self.form = format!("{} [{}]", self.form, settings.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(","));
        self.settings = settings;
        self.parts = Some(parts);
        self
    }

    fn read_as(mut self, name: &'static str, reading: Reading) -> Form {
        self.form = format!("{} [{name}]", self.form);
        self.reading = Some((name, reading));
        self
    }
}

fn lane_forms(e: &'static Entry) -> Vec<Form> {
    let n = e.roles.len();
    let src = &[v(1), v(2), v(3)][..n];
    let before = if reads(e, |x| matches!(x, Expr::Old)) { w("v_mov_b32", 8, &[v(3)]) } else { Vec::new() };
    let floats = [is_float(&e.writes[0].value), false, false, false];
    let scalar = [&[0][..], &src[1..]].concat();
    let mut out = vec![Form::new(e, &w(e.name, 8, src), &before, &[], floats), Form::new(e, &w(e.name, 8, &scalar), &before, &[], floats)];
    if !e.mode || e.name == "v_fma_mix_f32" {
        return out;
    }
    let signs = Mods { neg: 1, abs: if n > 1 { 2 } else { 1 }, ..Mods::default() };
    for m in [signs, Mods { clamp: true, ..Mods::default() }, Mods { omod: 1, ..Mods::default() }, Mods { omod: 3, ..Mods::default() }] {
        let inst = enc::vop3(e.name, 8, src, m);
        if bind_modified(&enc::decode(&inst), false).is_ok() {
            out.push(Form::new(e, &inst, &before, &[], floats));
        }
    }
    out
}

fn compare_forms(e: &'static Entry) -> Vec<Form> {
    let words = [false; 4];
    if e.writes[0].dst == Dst::Exec {
        let after = [w("v_mov_b32", 8, &[k(1)]), w("s_mov_b32", EXEC, &[ONES])].concat();
        return vec![Form::new(e, &w(e.name, 0, &[v(1), v(2)]), &[], &after, words)];
    }
    let mut out = vec![
        Form::new(e, &w(e.name, 0, &[v(1), v(2)]), &[], &observe_mask(8, VCC), words),
        Form::new(e, &enc::vop3(e.name, 20, &[0, v(2)], Mods::default()), &[], &observe_mask(8, 20), words),
    ];
    if e.mode {
        out.push(Form::new(e, &enc::vop3(e.name, 20, &[v(1), v(2)], Mods { neg: 1, abs: 2, ..Mods::default() }), &[], &observe_mask(8, 20), words));
    }
    out
}

fn mask_forms(e: &'static Entry) -> Vec<Form> {
    let words = [false; 4];
    let carry = e.writes.iter().any(|x| x.dst == Dst::Carry);
    let m = Mods::default();
    match (carry, e.roles.last() == Some(&Role::Mask)) {
        (true, true) => vec![
            Form::new(e, &w(e.name, 8, &[v(1), v(2)]), &set_vcc(), &observe_mask(9, VCC), words),
            Form::new(e, &enc::vop3(e.name, 8, &[v(1), v(2), 20], Mods { sdst: Some(22), ..m }), &set_mask(20), &observe_mask(9, 22), words),
        ],
        (true, false) => vec![
            Form::new(e, &enc::vop3(e.name, 8, &[v(1), v(2)], Mods { sdst: Some(VCC), ..m }), &[], &observe_mask(9, VCC), words),
            Form::new(e, &enc::vop3(e.name, 8, &[0, v(2)], Mods { sdst: Some(20), ..m }), &[], &observe_mask(9, 20), words),
        ],
        _ => vec![
            Form::new(e, &w(e.name, 8, &[v(1), v(2)]), &set_vcc(), &[], words),
            Form::new(e, &enc::vop3(e.name, 8, &[v(1), 0, 20], m), &set_mask(20), &[], words),
            Form::new(e, &enc::vop3(e.name, 8, &[v(1), v(2), 20], Mods { neg: 1, abs: 2, ..m }), &set_mask(20), &[], words),
        ],
    }
}

fn scalar_forms(e: &'static Entry) -> Vec<Form> {
    let scc = if reads(e, |x| matches!(x, Expr::Scc)) { set_scc() } else { Vec::new() };
    let old = if reads(e, |x| matches!(x, Expr::Old)) { w("s_mov_b32", 16, &[2]) } else { Vec::new() };
    let inst = w(e.name, 16, &[0, 1][..e.roles.len()]);
    let before = [scc, old].concat();
    let result = e.writes.iter().any(|x| x.dst == Dst::Operand(0)).then(|| w("v_mov_b32", 8, &[16]));
    let flag = e.writes.iter().any(|x| x.dst == Dst::Scc).then(observe_scc);
    let mut out = vec![Form::new(e, &inst, &before, &[result.clone().unwrap_or_default(), flag.clone().unwrap_or_default()].concat(), [false; 4])];
    if let (Some(result), Some(_)) = (result, flag) {
        let mut alone = Form::new(e, &inst, &before, &result, [false; 4]);
        alone.form += " [result alone]";
        out.push(alone);
    }
    out
}

/// The forms the title uses most beside those the table's shapes give: the legacy product
/// by constants and negated, VOP3 multiply-adds with modifiers, the mixed-precision
/// multiply-add, a first-lane read, a masked region, `v_div_fmas_f32` after a compare, and
/// GFX10.3's reading of the legacy multiply-adds (T3/C4).
fn title_forms() -> Vec<Form> {
    let e = |name: &str| super::table::entry(name).unwrap_or_else(|| panic!("no entry {name}"));
    let m = Mods::default();
    let float = [true, false, false, false];
    let words = [false; 4];
    let acc = w("v_mov_b32", 8, &[v(3)]);
    let fused = |c: Expr| Expr::Masked(Box::new(fused_legacy().with_sources(&mut |i| if i == 2 { c.clone() } else { Expr::Src(i) })));
    vec![
        Form::new(e("v_mul_legacy_f32"), &w("v_mul_legacy_f32", 8, &[k(1), v(2)]), &[], &[], float),
        Form::new(e("v_mul_legacy_f32"), &w("v_mul_legacy_f32", 8, &[242, v(2)]), &[], &[], float),
        Form::new(e("v_mul_legacy_f32"), &enc::vop3("v_mul_legacy_f32", 8, &[v(1), v(2)], Mods { neg: 2, ..m }), &[], &[], float),
        Form::new(e("v_fmac_f32"), &enc::vop3("v_fmac_f32", 8, &[v(1), v(2)], Mods { neg: 1, ..m }), &acc, &[], float),
        Form::new(e("v_fma_f32"), &enc::vop3("v_fma_f32", 8, &[v(1), v(2), v(3)], Mods { neg: 4, abs: 1, ..m }), &[], &[], float),
        Form::new(e("v_fma_mix_f32"), &enc::vop3("v_fma_mix_f32", 8, &[v(1), v(2), v(3)], Mods { opsel_hi: 7, ..m }), &[], &[], float),
        Form::new(e("v_fma_mix_f32"), &enc::vop3("v_fma_mix_f32", 8, &[v(1), v(2), v(3)], Mods { opsel_hi: 2, opsel: 2, ..m }), &[], &[], float),
        Form::new(e("v_fma_mix_f32"), &enc::vop3("v_fma_mix_f32", 8, &[v(1), v(2), v(3)], Mods { opsel_hi: 5, opsel: 1, neg_hi: 1, neg: 4, ..m }), &[], &[], float),
        Form::new(e("v_mov_b32"), &enc::vop3("v_mov_b32", 8, &[v(1)], Mods { neg: 1, abs: 1, ..m }), &[], &[], words),
        Form::new(e("v_readfirstlane_b32"), &w("v_readfirstlane_b32", 16, &[v(1)]), &[], &w("v_mov_b32", 8, &[16]), words),
        Form::new(e("s_and_saveexec_b32"), &w("s_and_saveexec_b32", 20, &[VCC]), &set_vcc(), &[w("v_mov_b32", 8, &[v(2)]), w("s_mov_b32", EXEC, &[20])].concat(), words),
        Form::new(e("v_div_fmas_f32"), &w("v_div_fmas_f32", 8, &[v(1), v(2), v(3)]), &set_vcc(), &[], float),
        Form::new(e("v_mac_legacy_f32"), &w("v_mac_legacy_f32", 8, &[v(1), v(2)]), &acc, &[], float).read_as("GFX10.3: v_fmac_legacy_f32, fused", ("v_mac_legacy_f32", fused(Expr::Old))),
        Form::new(e("v_mad_legacy_f32"), &w("v_mad_legacy_f32", 8, &[v(1), v(2), v(3)]), &[], &[], float).read_as("GFX10.3: v_fma_legacy_f32, fused", ("v_mad_legacy_f32", fused(Expr::Src(2)))),
    ]
}

const EXACT_FMA: &[(&str, &str)] = &[("LARP_FMA_FORM", "exact")];
const FUSED_LEGACY: &[(&str, &str)] = &[("LARP_LEGACY_FMA", "fused")];

/// The multiply-adds under the switches that make them exact: `LARP_FMA_FORM=exact` for
/// `v_fma_f32` and `v_fmac_f32`, `LARP_LEGACY_FMA=fused` for GFX10.3's reading of the
/// legacy ones, each decided in parts ([`Form::parts`]).
fn exact_forms() -> Vec<Form> {
    let e = |name: &str| super::table::entry(name).unwrap_or_else(|| panic!("no entry {name}"));
    let float = [true, false, false, false];
    let acc = w("v_mov_b32", 8, &[v(3)]);
    let fused = |c: Expr| Expr::Masked(Box::new(fused_legacy().with_sources(&mut |i| if i == 2 { c.clone() } else { Expr::Src(i) })));
    let fma: Written = |h, x| smt_fp::exact_fma(h, &x[0], &x[1], &x[2]);
    let legacy: Written = |h, x| smt_fp::fused_legacy_exact(h, Guard::MinAbs, &x[0], &x[1], &x[2]);
    vec![
        Form::new(e("v_fma_f32"), &w("v_fma_f32", 8, &[v(1), v(2), v(3)]), &[], &[], float).with(EXACT_FMA, fma),
        Form::new(e("v_fmac_f32"), &w("v_fmac_f32", 8, &[v(1), v(2)]), &acc, &[], float).with(EXACT_FMA, fma),
        Form::new(e("v_mac_legacy_f32"), &w("v_mac_legacy_f32", 8, &[v(1), v(2)]), &acc, &[], float)
            .read_as("GFX10.3: v_fmac_legacy_f32, fused", ("v_mac_legacy_f32", fused(Expr::Old)))
            .with(FUSED_LEGACY, legacy),
        Form::new(e("v_mad_legacy_f32"), &w("v_mad_legacy_f32", 8, &[v(1), v(2), v(3)]), &[], &[], float)
            .read_as("GFX10.3: v_fma_legacy_f32, fused", ("v_mad_legacy_f32", fused(Expr::Src(2))))
            .with(FUSED_LEGACY, legacy),
    ]
}

/// Every form: those the table's entries give by their shapes, then [`title_forms`].
pub fn forms() -> Vec<Form> {
    let mut out = Vec::new();
    for e in entries() {
        let lane_write = matches!(&e.writes[..], [x] if x.class == Class::Lane && x.dst == Dst::Operand(0));
        let values = e.roles.iter().all(|r| *r == Role::Value);
        let forms = match e.domain {
            _ if e.name == "v_div_fmas_f32" || e.name == "v_readfirstlane_b32" => continue,
            Domain::Lane if lane_write && values => lane_forms(e),
            Domain::Lane if e.name.starts_with("v_cmp") => compare_forms(e),
            Domain::Lane if e.roles.contains(&Role::Mask) || e.writes.iter().any(|x| x.dst == Dst::Carry) => mask_forms(e),
            Domain::Wave if values => scalar_forms(e),
            _ => continue,
        };
        out.extend(forms);
    }
    out.extend(title_forms());
    out.extend(exact_forms());
    out
}

/// What one instantiation found.
pub struct Run {
    pub at: At,
    pub checked: Checked,
}

/// What a form was found to be.
pub struct Record {
    pub form: Form,
    /// Why the translator does not take the form, where it does not.
    pub refused: Option<String>,
    pub runs: Vec<Run>,
    pub verdict: &'static str,
    /// The verdict of each instantiation of [`AT`], by its name: `flushed` is the title's.
    pub by_mode: Vec<(&'static str, &'static str, Option<usize>)>,
    /// The run whose counterexample or reason the verdict shows.
    pub shown: Option<usize>,
    pub took: Duration,
}

fn panic_text(e: &(dyn std::any::Any + Send)) -> String {
    e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".into())
}

fn kind(v: &Verdict) -> &'static str {
    match v {
        Verdict::Proved => "proved",
        Verdict::Refuted(_) => "refuted",
        Verdict::Unknown(_) => "unknown",
        Verdict::OutOfDomain(_) => "out_of_domain",
    }
}

/// Whether a counterexample is two NaNs that differ in their bits alone, as floats or, of
/// a form that writes a half (`halves`), as halves in the low bits: DXIL leaves the sign
/// and payload of a NaN result free (`fsub -0, x` of a NaN, for one).
fn nan_only(v: &Verdict, halves: bool) -> bool {
    let half = |x: u32| x & 0x7C00 == 0x7C00 && x & 0x3FF != 0;
    let word = |prefix: &str| v.value_of(prefix).map(|x| x.word());
    let (Some(c), Some(h)) = (word("console"), word("host")) else { return false };
    let floats = f32::from_bits(c).is_nan() && f32::from_bits(h).is_nan();
    floats || halves && c >> 16 == h >> 16 && half(c) && half(h)
}

/// Whether the form's opcode writes a half.
fn writes_half(f: &Form) -> bool {
    super::table::entry(f.opcode).is_some_and(|e| reads(e, |x| matches!(x, Expr::Un(Un::F32ToF16 | Un::F32ToF16Rtz, _))))
}

/// Why a verdict that is not a proof is what it is: the host's freedom by the choices
/// its counterexample shows, else the finding the documentation names.
pub fn class(r: &Record) -> &'static str {
    class_of(r, r.verdict, r.shown)
}

/// Why `verdict` of `r`, shown by run `shown`, is what it is.
fn class_of(r: &Record, verdict: &str, shown: Option<usize>) -> &'static str {
    // (under the title's MODE the translation scales as the console does: what is left of an
    // OMOD form is another finding's)
    let titles = shown.is_some_and(|i| r.runs[i].at.name == "flushed");
    let shown = shown.map(|i| &r.runs[i].checked.verdict);
    let chose = |stem: &str| shown.is_some_and(|v| matches!(v, Verdict::Refuted(values) if values.iter().any(|(n, _)| n.starts_with(stem) && n.contains('!'))));
    match verdict {
        "proved" => "",
        "not_translated" => "the translator refuses the form",
        "out_of_domain" => "outside the one-lane model",
        "unknown" => "the solver did not decide within its limit",
        "host_freedom" if shown.is_some_and(|v| nan_only(v, writes_half(&r.form))) => "allowed host freedom: the sign and payload of a NaN",
        "host_freedom" if chose("fused") => "allowed host freedom: FMad fused or not (the RX 6700 XT does not fuse: inexact there, known L1)",
        "host_freedom" if chose("conversion") => "allowed host freedom: a float out of an integer's range (D3D saturates)",
        "host_freedom" if chose("ulps") => "allowed host freedom: a division within D3D's 2.5 ULP",
        "host_freedom" if chose("zero_sign") => "allowed host freedom: the sign of Saturate's zero",
        "host_freedom" if chose("zero") => "allowed host freedom: which zero FMin and FMax give",
        "host_freedom" if chose("below_one") => "allowed host freedom: Frc's 1",
        "host_freedom" => "allowed host freedom",
        _ => FINDINGS.iter().filter(|f| !(titles && f.1.starts_with("MODE question O1"))).find(|f| r.form.form.contains(f.0)).map_or("unclassified", |f| f.1),
    }
}

/// The refutations the documentation explains, by a part of the form's text.
const FINDINGS: &[(&str, &str)] = &[
    (" mul:", "MODE question O1: the translation scales an f32 result as the title's MODE has it (output denormals flushed: scaled, a zero made +0); with denormals kept the guide and the RDNA 2 captures ignore OMOD"),
    (" div:", "MODE question O1: the translation scales an f32 result as the title's MODE has it (output denormals flushed: scaled, a zero made +0); with denormals kept the guide and the RDNA 2 captures ignore OMOD"),
    ("v_cndmask_b32 v8, -v1", "translator inexactness T5: v_cndmask_b32's source modifiers written as float operations (-0 - x) flush a denormal and may change a NaN's sign; the console moves bits"),
    ("v_fract_f32", "spec question F3: the ISA's text gives 1.0 for a tiny negative input, LLVM and the translator the float below 1 (probe P3)"),
    ("v_div_fmas_f32", "spec question F4: the table scales by 2^32 (AMD, LLVM), the translator by 2^64 or 2^-64 by the exponent of S2; not in the title (probe P4)"),
    ("v_mac_legacy_f32 v8, v1, v2 [GFX10.3", "translator suspect T3/C4: GFX10.3's slot is the fused v_fmac_legacy_f32, the translation rounds twice"),
    ("v_mad_legacy_f32 v8, v1, v2, v3 [GFX10.3", "translator suspect T3/C4: GFX10.3's slot is the fused v_fma_legacy_f32, the translation rounds twice (22 823 instructions of the title)"),
];

fn rank(v: &str) -> usize {
    ["proved", "host_freedom", "unknown", "refuted", "out_of_domain"].iter().position(|x| *x == v).expect("a verdict")
}

/// Validates `form` in every instantiation it calls for and classifies it: the worst of
/// its two matched instantiations, a refutation on a free host that the strict host
/// proves being the host's freedom.
pub fn decide(z3: &Solver, form: &Form) -> Record {
    let start = Instant::now();
    let translated = std::panic::catch_unwind(|| Program::translated(&form.form, form.body.clone(), form.settings));
    let mut p = match translated {
        Ok(p) => p,
        Err(e) => return Record { form: form.clone(), refused: Some(panic_text(&*e)), runs: Vec::new(), verdict: "not_translated", by_mode: Vec::new(), shown: None, took: start.elapsed() },
    };
    (p.floats, p.reading) = (form.floats, form.reading.as_ref().map(|r| r.1.clone()));
    if let Some(written) = form.parts {
        return in_parts(z3, form, &p, written, start);
    }
    let (mut runs, mut verdict, mut shown, mut by_mode) = (Vec::new(), "proved", None, Vec::new());
    for at in AT {
        let free = smt_tv::check(z3, &p, at.mode, at.profile);
        let mut found = (kind(&free.verdict), runs.len());
        let refuted = matches!(free.verdict, Verdict::Refuted(_));
        runs.push(Run { at, checked: free });
        if refuted {
            let s = strict(at);
            let fixed = smt_tv::check(z3, &p, s.mode, s.profile);
            found = match fixed.verdict {
                Verdict::Proved => ("host_freedom", found.1),
                ref v if nan_only(v, writes_half(form)) => ("host_freedom", runs.len()),
                ref v => (kind(v), runs.len()),
            };
            runs.push(Run { at: s, checked: fixed });
        }
        by_mode.push((at.name, found.0, (found.0 != "proved").then_some(found.1)));
        if rank(found.0) > rank(verdict) {
            (verdict, shown) = (found.0, Some(found.1));
        }
    }
    for at in [(form.float, PER_OPERATION), (form.clamp, DX10_CLEAR)].into_iter().filter(|x| x.0).map(|x| x.1) {
        runs.push(Run { at, checked: smt_tv::check(z3, &p, at.mode, at.profile) });
    }
    Record { form: form.clone(), refused: None, runs, verdict, by_mode, shown, took: start.elapsed() }
}

/// [`decide`] of a form decided in parts: in each instantiation, `v8` of its module is
/// the written form, on the fixed host that treats denormals alike.
fn in_parts(z3: &Solver, form: &Form, p: &Program, written: Written, start: Instant) -> Record {
    let (mut runs, mut verdict, mut shown, mut by_mode) = (Vec::new(), "proved", None, Vec::new());
    for at in AT {
        let (v, took) = smt_tv::as_written(z3, p, 0, Profile::fixed(at.profile.denormals), &written);
        let found = kind(&v);
        let at = At { profile: Profile::fixed(at.profile.denormals), ..at };
        runs.push(Run { at, checked: Checked { verdict: v, took, column: Some(0), assumed: vec![PARTS.to_string()] } });
        by_mode.push((at.name, found, (found != "proved").then_some(runs.len() - 1)));
        if rank(found) > rank(verdict) {
            (verdict, shown) = (found, Some(runs.len() - 1));
        }
    }
    Record { form: form.clone(), refused: None, runs, verdict, by_mode, shown, took: start.elapsed() }
}

/// [`decide`] over `forms`, on every core (`LARP_TV_THREADS` threads where set).
pub fn decide_all(z3: &Solver, forms: &[Form]) -> Vec<Record> {
    let next = AtomicUsize::new(0);
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let threads = std::env::var("LARP_TV_THREADS").ok().and_then(|n| n.parse().ok()).unwrap_or(cores);
    let mut done: Vec<(usize, Record)> = std::thread::scope(|s| {
        let work = || {
            let mut mine = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(form) = forms.get(i) else { return mine };
                mine.push((i, decide(z3, form)));
            }
        };
        let workers: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        workers.into_iter().flat_map(|h| h.join().expect("a worker")).collect()
    });
    done.sort_by_key(|d| d.0);
    done.into_iter().map(|d| d.1).collect()
}

fn quote(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn value(v: &Value) -> String {
    match *v {
        Value::Bool(b) => b.to_string(),
        Value::Bits(x, _) => quote(&format!("{x:#010x}")),
        Value::Float(x) => quote(&format!("{x:#010x}")),
    }
}

/// A counterexample as JSON: the column, the inputs, both sides, the host's choices.
fn counterexample(c: &Checked) -> Option<String> {
    let Verdict::Refuted(values) = &c.verdict else { return None };
    let named = |n: &str| smt_tv::INPUTS.contains(&n) || smt_tv::CONSTANTS.contains(&n);
    let pairs = |keep: &dyn Fn(&str) -> bool| values.iter().filter(|(n, _)| keep(n)).map(|(n, v)| format!("{}: {}", quote(n), value(v))).collect::<Vec<_>>().join(", ");
    let side = |prefix: &str| values.iter().find(|(n, _)| n.starts_with(prefix)).map_or("null".to_string(), |(_, v)| value(v));
    let column = c.column.map_or("null".to_string(), |k| quote(&format!("v{}", 8 + k)));
    Some(format!("{{\"column\": {column}, \"inputs\": {{{}}}, \"console\": {}, \"host\": {}, \"host_choices\": {{{}}}}}", pairs(&named), side("console"), side("host"), pairs(&|n| n.contains('!'))))
}

const COMMON: [&str; 5] = [
    "console: lane 0 (thread 0) of a wave32 compute dispatch whose every lane runs; each instruction is its vir table entry (vir/table.rs), never the translator's code",
    "console MODE: rounding to nearest even, DX10_CLAMP set, IEEE clear; f32 denormals kept (`kept`) or flushed on input and output (`flushed`, the title's FLOAT_MODE 0xC0)",
    "host: f32 denormals treated as the console's MODE treats them; every other DXIL freedom free (FMad fused or not, fast-math flags as poison, NaN payloads, FMin/FMax and Saturate zero signs, conversions and shifts out of range, Frc's 1, division within two ULPs)",
    "a float result is compared as a float (any NaN equals any NaN, +0 differs from -0); a word bit for bit",
    "the inputs are every value of v1 to v3 and of the root constants s0 to s3; the translation is the shipped translator's with default settings",
];

fn source(e: &Entry) -> (String, &'static str) {
    let places: Vec<String> = e.cites.iter().map(|c| format!("{} ({})", c.source, c.place)).collect();
    let status = match e.status() {
        Status::Verified => "verified",
        Status::Consistent => "consistent",
        Status::Unverified => "unverified",
        Status::Differs => "differs",
    };
    (format!("vir/table.rs `{}`: {}", e.name, places.join("; ")), status)
}

/// The records of a form as the catalogue reads them (`viper.tv/1`,
/// `apps/viper-lab/src/verify/tv.rs` of `viper/night`): one for each MODE of [`AT`], with
/// that MODE's verdict, counterexample and runs (the runs reported beside the verdict go
/// with `kept`); none for a form the translator refuses ([`refusal`]). `encoding` is the
/// decoder's encoding class, `form` the catalogue's form (`VOP3B` for a carry out),
/// `instruction` the text of the instruction under test.
pub fn json(r: &Record) -> Vec<String> {
    if r.refused.is_some() {
        return Vec::new();
    }
    let e = super::table::entry(r.form.opcode).expect("an entry");
    let (src, status) = source(e);
    let mut assumptions: Vec<String> = COMMON.iter().map(|a| a.to_string()).collect();
    if !r.form.settings.is_empty() {
        let last = assumptions.len() - 1;
        assumptions[last] = assumptions[last].replace("with default settings", &format!("with {}", settings(&r.form)));
    }
    if let Some((name, _)) = &r.form.reading {
        assumptions.push(format!("console: {} read as {name} instead of its entry (smt_fp::fused_legacy)", r.form.opcode));
    }
    for a in r.runs.iter().flat_map(|x| &x.checked.assumed) {
        if !assumptions.contains(a) {
            assumptions.push(a.clone());
        }
    }
    let class = r.form.encoding.trim_end_matches('B');
    let program: Vec<String> = smt_tv::disassembly(&r.form.body).iter().map(|l| quote(l)).collect();
    let variant = if r.form.settings.is_empty() { String::new() } else { format!(", \"settings\": {}", quote(&settings(&r.form))) };
    let common = format!(
        "\"schema\": \"viper.tv/1\", \"opcode\": {}, \"encoding\": {}, \"form\": {}, \"instruction\": {}, \"source\": \"crates/larp-shader/vir/smt_forms.rs::every_form\", \"spec\": {}, \"spec_status\": {}, \"assumptions\": [{}], \"program\": [{}]{variant}",
        quote(r.form.opcode),
        quote(class),
        quote(&r.form.encoding),
        quote(&r.form.form),
        quote(&src),
        quote(status),
        assumptions.iter().map(|a| quote(a)).collect::<Vec<_>>().join(", "),
        program.join(", ")
    );
    let run = |x: &Run| {
        let c = counterexample(&x.checked).map(|c| format!(", \"counterexample\": {c}")).unwrap_or_default();
        format!("{{\"name\": {}, \"console\": {}, \"host\": {}, \"verdict\": {}, \"seconds\": {:.3}{c}}}", quote(x.at.name), quote(&x.at.mode.name()), quote(&x.at.profile.name()), quote(kind(&x.checked.verdict)), x.checked.took.as_secs_f64())
    };
    let matched = |name: &str| AT.iter().any(|a| a.name == name);
    r.by_mode
        .iter()
        .map(|&(mode, verdict, shown)| {
            let at = AT.iter().find(|a| a.name == mode).expect("an instantiation");
            let mine: Vec<&Run> = r.runs.iter().filter(|x| x.at.name == mode || mode == "kept" && !matched(x.at.name)).collect();
            let seconds: f64 = mine.iter().map(|x| x.checked.took.as_secs_f64()).sum();
            let shown_verdict = shown.map(|i| &r.runs[i].checked.verdict);
            let example = shown.and_then(|i| counterexample(&r.runs[i].checked)).map(|c| format!(", \"counterexample\": {c}")).unwrap_or_default();
            let why = match shown_verdict {
                Some(Verdict::Unknown(why) | Verdict::OutOfDomain(why)) => format!(", \"why\": {}", quote(why)),
                _ => String::new(),
            };
            let class = match class_of(r, verdict, shown) {
                "" => String::new(),
                c => format!(", \"class\": {}", quote(c)),
            };
            let runs: Vec<String> = mine.iter().map(|x| run(x)).collect();
            format!(
                "{{{common}, \"mode\": {}, \"profile\": {}, \"verdict\": {}{class}{why}{example}, \"runs\": [{}], \"seconds\": {seconds:.3}}}",
                quote(&at.mode.name()),
                quote(&at.profile.name()),
                quote(verdict),
                runs.join(", ")
            )
        })
        .collect()
}

/// The switches of a form, as `NAME=VALUE` by commas.
fn settings(f: &Form) -> String {
    f.settings.iter().map(|(n, v)| format!("{n}={v}")).collect::<Vec<_>>().join(",")
}

/// A form the translator refuses, as JSON: not a verdict (the catalogue derives what is
/// translated itself), kept beside the verdicts.
pub fn refusal(r: &Record) -> Option<String> {
    let why = r.refused.as_ref()?;
    Some(format!("{{\"opcode\": {}, \"form\": {}, \"instruction\": {}, \"why\": {}}}", quote(r.form.opcode), quote(&r.form.encoding), quote(&r.form.form), quote(why)))
}

/// The counts of `records` by verdict, and the solver's time.
pub fn summary(records: &[Record]) -> String {
    let verdicts = ["proved", "host_freedom", "refuted", "unknown", "out_of_domain", "not_translated"];
    let counts: Vec<String> = verdicts.iter().map(|v| format!("{v} {}", records.iter().filter(|r| r.verdict == *v).count())).collect();
    let solver: Duration = records.iter().flat_map(|r| &r.runs).map(|x| x.checked.took).sum();
    let opcodes: std::collections::BTreeSet<&str> = records.iter().map(|r| r.form.opcode).collect();
    format!("{} forms of {} opcodes: {}; solver {solver:.1?}", records.len(), opcodes.len(), counts.join(", "))
}

fn say(r: &Record) {
    let detail = match r.shown {
        Some(i) => format!(" ({}: {})", r.runs[i].at.name, r.runs[i].checked.verdict),
        None => r.refused.clone().map(|w| format!(" ({w})")).unwrap_or_default(),
    };
    println!("{:<14} {:<6} {:<56} {:>8.2?}{detail}", r.verdict, r.form.encoding, r.form.form, r.took);
}

/// The forms of the quick test, by their text: one or two of each family, none that needs
/// the solver for long (no fused product, no reciprocal).
const QUICK: &[&str] = &[
    "v_add_f32 v8, v1, v2",
    "v_add_f32 v8, -v1, abs(v2)",
    "v_add_f32 v8, v1, v2 clamp",
    "v_add_f32 v8, v1, v2 mul:2",
    "v_mul_legacy_f32 v8, v1, v2",
    "v_mul_legacy_f32 v8, 1, v2",
    "v_mul_legacy_f32 v8, 1.0, v2",
    "v_max_f32 v8, v1, v2",
    "v_cndmask_b32 v8, v1, v2, vcc_lo",
    "v_cvt_u32_f32 v8, v1",
    "v_floor_f32 v8, v1",
    "v_fract_f32 v8, v1",
    "v_mul_hi_u32 v8, v1, v2",
    "v_mul_i32_i24 v8, v1, v2",
    "v_bfi_b32 v8, v1, v2, v3",
    "v_alignbit_b32 v8, v1, v2, v3",
    "v_perm_b32 v8, v1, v2, v3",
    "v_ffbh_i32 v8, v1",
    "v_cvt_pkrtz_f16_f32 v8, v1, v2",
    "v_cmp_lt_f32 vcc_lo, v1, v2",
    "v_cmpx_lt_u32 exec_lo, v1, v2",
    "v_cmp_class_f32 vcc_lo, v1, v2",
    "v_add_co_u32 v8, vcc_lo, v1, v2",
    "v_sub_co_ci_u32 v8, vcc_lo, v1, v2, vcc_lo",
    "s_add_i32 s16, s0, s1 [result alone]",
    "s_subb_u32 s16, s0, s1",
    "s_cmp_lt_i32 s0, s1",
    "s_bfe_i32 s16, s0, s1",
    "s_and_saveexec_b32 s20, vcc_lo",
    "v_readfirstlane_b32 s16, v1",
];

/// The verdict each form must have: proved but where [`NOT_PROVED`] says otherwise.
fn expected(r: &Record) -> bool {
    let named = NOT_PROVED.iter().find(|(f, _)| r.form.form == *f);
    named.map_or(r.verdict == "proved", |(_, v)| *v == r.verdict)
}

/// The quick forms that are not proved, by their text, with their verdict; each is
/// explained in `docs/viper/nuit/validation-traductions.md`.
const NOT_PROVED: &[(&str, &str)] = &[
    ("v_add_f32 v8, v1, v2 clamp", "host_freedom"),
    ("v_add_f32 v8, v1, v2 mul:2", "refuted"),
    ("v_max_f32 v8, v1, v2", "host_freedom"),
    ("v_cvt_u32_f32 v8, v1", "host_freedom"),
    ("v_fract_f32 v8, v1", "refuted"),
];

/// The quick forms (one or two a family) have the verdicts [`expected`] gives them.
#[test]
fn the_quick_forms_are_decided() {
    let Some(z3) = solver("vir::smt_forms::the_quick_forms_are_decided") else { return };
    let forms: Vec<Form> = forms().into_iter().filter(|f| QUICK.contains(&f.form.as_str())).collect();
    let missing: Vec<&&str> = QUICK.iter().filter(|q| forms.iter().all(|f| f.form != **q)).collect();
    assert!(missing.is_empty(), "no form {missing:?}");
    let records = decide_all(z3, &forms);
    for r in &records {
        say(r);
    }
    println!("{}", summary(&records));
    let unexpected: Vec<String> = records.iter().filter(|r| !expected(r)).map(|r| format!("{} {}", r.verdict, r.form.form)).collect();
    assert!(unexpected.is_empty(), "{}", unexpected.join("\n"));
}

/// Every form in every instantiation, written as JSON.
#[test]
#[ignore = "every form (minutes): LARP_TV_JSON names the file, docs/viper/nuit/tv/verdicts.json by default"]
fn every_form() {
    let Some(z3) = solver("vir::smt_forms::every_form") else { return };
    let start = Instant::now();
    let records = decide_all(z3, &forms());
    for r in &records {
        say(r);
    }
    println!("{}", summary(&records));
    println!("wall time {:.1?}", start.elapsed());
    let commit = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let run = format!("{{\"commit\": {}, \"solver\": {}, \"limit_ms\": {}}}", quote(&commit), quote(&z3.version), z3.limit.as_millis());
    let all: Vec<String> = records.iter().flat_map(json).collect();
    let refused: Vec<String> = records.iter().filter_map(refusal).collect();
    let path = std::env::var("LARP_TV_JSON").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/viper/nuit/tv/verdicts.json"));
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
    std::fs::write(&path, format!("{{\"schema\": \"viper.tv/1\", \"run\": {run}, \"not_translated\": [\n{}\n], \"verdicts\": [\n{}\n]}}\n", refused.join(",\n"), all.join(",\n"))).expect("the verdicts");
    println!("written to {}", path.display());
    let folder = std::env::var("LARP_TV_CORPUS").unwrap_or_else(|_| corpus_dir().display().to_string());
    if folder != "none" {
        let kept = keep_counterexamples(&records, std::path::Path::new(&folder));
        println!("{kept} counterexamples written to {folder}");
    }
}

fn corpus_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("difftest/corpus/tv")
}

/// A counterexample of the corpus: a form's program, the instantiation, the inputs and
/// what each side gives there.
struct Kept {
    form: String,
    opcode: String,
    verdict: String,
    at: String,
    strict: bool,
    column: usize,
    floats: [bool; 4],
    inputs: Vec<(String, u32)>,
    console: Option<u32>,
    words: Vec<u32>,
}

impl Kept {
    fn text(&self, note: &str) -> String {
        let mut out = format!("# {note}\nform {}\nopcode {}\nverdict {}\nat {}{}\ncolumn v{}\n", self.form, self.opcode, self.verdict, self.at, if self.strict { " strict" } else { "" }, 8 + self.column);
        let _ = writeln!(out, "floats {}", self.floats.map(|f| u8::from(f).to_string()).join(" "));
        for (n, x) in &self.inputs {
            let _ = writeln!(out, "{n} {x:#010x}");
        }
        if let Some(c) = self.console {
            let _ = writeln!(out, "console {c:#010x}");
        }
        let _ = writeln!(out, "words {}", self.words.iter().map(|w| format!("{w:08x}")).collect::<Vec<_>>().join(" "));
        out + "program\n" + &smt_tv::disassembly(&self.words).join("\n") + "\n"
    }

    fn parse(text: &str) -> Result<Kept, String> {
        let mut k = Kept { form: String::new(), opcode: String::new(), verdict: String::new(), at: String::new(), strict: false, column: 0, floats: [false; 4], inputs: Vec::new(), console: None, words: Vec::new() };
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            if line == "program" {
                break;
            }
            let (key, rest) = line.split_once(' ').ok_or_else(|| format!("a line without a value: {line}"))?;
            let hex = |x: &str| u32::from_str_radix(x.trim_start_matches("0x"), 16).map_err(|e| format!("{line}: {e}"));
            match key {
                "form" => k.form = rest.to_string(),
                "opcode" => k.opcode = rest.to_string(),
                "verdict" => k.verdict = rest.to_string(),
                "at" => (k.at, k.strict) = (rest.trim_end_matches(" strict").to_string(), rest.ends_with(" strict")),
                "column" => k.column = rest.trim_start_matches('v').parse::<usize>().map_err(|e| e.to_string())? - 8,
                "floats" => {
                    let bits: Vec<bool> = rest.split(' ').map(|b| b == "1").collect();
                    k.floats = bits.try_into().map_err(|_| "four floats".to_string())?;
                }
                "console" => k.console = Some(hex(rest)?),
                "words" => k.words = rest.split(' ').map(hex).collect::<Result<_, _>>()?,
                name => k.inputs.push((name.to_string(), hex(rest)?)),
            }
        }
        Ok(k)
    }

    fn at(&self) -> At {
        let at = AT.into_iter().find(|a| a.name == self.at).unwrap_or_else(|| panic!("no instantiation {}", self.at));
        if self.strict { strict(at) } else { at }
    }
}

/// A short name of a class, for the file a counterexample is kept in.
fn slug(class: &str) -> &'static str {
    let names = [("OMOD", "omod"), ("T3/C4", "t3-c4"), ("F3", "f3-fract"), ("F4", "f4-div-fmas"), ("T5", "t5-modifiers"), ("NaN", "freedom-nan"), ("FMad", "freedom-fmad"), ("range", "freedom-conversion"), ("ULP", "freedom-division"), ("Saturate", "freedom-saturate"), ("FMin", "freedom-zeros"), ("Frc", "freedom-frc")];
    names.iter().find(|(k, _)| class.contains(k)).map_or("other", |(_, n)| n)
}

/// Of each opcode and class of a verdict that is not a proof, the first counterexample,
/// written to `folder`; gives how many.
fn keep_counterexamples(records: &[Record], folder: &std::path::Path) -> usize {
    std::fs::create_dir_all(folder).expect("the corpus folder");
    let mut seen = std::collections::BTreeSet::new();
    for r in records.iter().filter(|r| matches!(r.verdict, "refuted" | "host_freedom")) {
        let Some(i) = r.shown else { continue };
        let run = &r.runs[i];
        let Verdict::Refuted(values) = &run.checked.verdict else { continue };
        if !seen.insert((r.form.opcode, slug(class(r)))) {
            continue;
        }
        let inputs = values.iter().filter(|(n, _)| smt_tv::INPUTS.contains(&n.as_str()) || smt_tv::CONSTANTS.contains(&n.as_str())).map(|(n, v)| (n.clone(), v.word())).collect();
        let kept = Kept {
            form: r.form.form.clone(),
            opcode: r.form.opcode.to_string(),
            verdict: r.verdict.to_string(),
            at: run.at.name.to_string(),
            strict: run.at.profile.strict,
            column: run.checked.column.unwrap_or(0),
            floats: r.form.floats,
            inputs,
            console: run.checked.verdict.value_of("console").map(|v| v.word()),
            words: r.form.body.clone(),
        };
        let name = format!("{}-{}.txt", r.form.opcode, slug(class(r)));
        std::fs::write(folder.join(name), kept.text(class(r))).expect("a corpus file");
    }
    seen.len()
}

/// Every program of `difftest/corpus/tv/` keeps its verdict: a refutation is still one at
/// its inputs, the console giving what it gave; a form kept as proved (a fixed finding)
/// is still proved.
#[test]
fn the_counterexamples_are_kept() {
    let Some(z3) = solver("vir::smt_forms::the_counterexamples_are_kept") else { return };
    let mut names: Vec<_> = std::fs::read_dir(corpus_dir()).expect("difftest/corpus/tv").map(|e| e.expect("an entry").path()).filter(|p| p.extension().is_some_and(|x| x == "txt")).collect();
    names.sort();
    assert!(!names.is_empty(), "no counterexample kept");
    for path in names {
        let k = Kept::parse(&std::fs::read_to_string(&path).expect("a corpus file")).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        let e = super::table::entry(&k.opcode).unwrap_or_else(|| panic!("{}: no entry {}", path.display(), k.opcode));
        let form = forms().into_iter().find(|f| f.form == k.form && f.body == k.words);
        let reading = form.and_then(|f| f.reading).map(|r| r.1);
        let (module, shader, _) = super::harness::Built::new(&k.words, false).translate();
        let p = Program { name: k.form.clone(), body: k.words.clone(), module, shader, floats: k.floats, reading };
        let at = k.at();
        let verdict = match k.verdict.as_str() {
            "proved" => smt_tv::check(z3, &p, at.mode, at.profile).verdict,
            _ => smt_tv::at_inputs(z3, &p, at.mode, at.profile, k.column, &k.inputs),
        };
        println!("{} | {} | {} | {verdict}", path.file_name().expect("a name").to_string_lossy(), k.form, k.at);
        match k.verdict.as_str() {
            "proved" => assert_eq!(verdict, Verdict::Proved, "{}", path.display()),
            _ => {
                assert!(matches!(verdict, Verdict::Refuted(_)), "{}: {verdict}", path.display());
                assert_eq!(verdict.value_of("console").map(|v| v.word()), k.console, "{}: the console's value", path.display());
            }
        }
        assert!(e.name == k.opcode);
    }
}
