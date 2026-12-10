//! Each form run through the shipped translator and larp-shader's IR: a compute program
//! that computes its operands, runs the form once, stores what it wrote, then the same
//! program with one modifier set. Accepted, refused (and why), or the translation the
//! same bytes with the modifier as without it: the modifier was not read.

use std::panic::{self, AssertUnwindSafe};

use larp_shader::ShaderError;
use larp_shader::emit::{self, HostModel, Options};
use larp_shader::ir::{self, Reg};
use serde::Serialize;

use super::bits;
use super::decoder::{NULL, Slot, VCC, encode, encoded, register_field, slot};
use super::forms::{Extension, Form, FormDef};
use super::spec::{OperandDef, Spec};

const M0: u32 = 124;
const SCC_OUT: u32 = 22;
const SMEM_OUT: u32 = 32;
const OUT: u32 = 4;
const ADDRESS: u32 = 5;
const INPUTS: [u32; 3] = [1, 2, 3];
const SCALARS: [u32; 2] = [0, 2];

fn inline(n: u32) -> u32 {
    128 + n
}
fn s_mov_b32(sdst: u32, src0: u32) -> u32 {
    0xBE80_0300 | sdst << 16 | src0
}
fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src0
}
fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
    op << 25 | vdst << 17 | (vsrc1 & 0xFF) << 9 | src0
}
fn vop3(op: u32, vdst: u32, src: [u32; 3]) -> [u32; 2] {
    [
        0x35 << 26 | op << 16 | vdst,
        src[0] | src[1] << 9 | src[2] << 18,
    ]
}

const V_MOV_B32: u32 = 0x01;
const V_XOR_B32: u32 = 0x1D;
const V_LSHLREV_B32: u32 = 0x1A;
const V_CNDMASK_B32_E64: u32 = 0x101;
const V: u32 = 256;

/// The group id to s21, the UAV's descriptor to s[8:11], M0 zero, `v1` to `v3` and the
/// output `v4` numbers the translator cannot know (a root constant xor the thread id),
/// `v5` the thread's byte offset, VCC a per-lane mask, SCC set by a compare.
fn setup() -> Vec<u32> {
    let load = [0x3D << 26 | 0x02 << 18 | 8 << 6 | 4 >> 1, NULL << 25];
    let mut w = vec![s_mov_b32(21, 5), s_mov_b32(5, inline(0)), load[0], load[1]];
    w.push(s_mov_b32(M0, inline(0)));
    for (k, v) in INPUTS.into_iter().chain([OUT]).enumerate() {
        w.push(vop2(V_XOR_B32, v, k as u32, V));
    }
    w.push(vop2(V_LSHLREV_B32, ADDRESS, inline(2), V));
    w.push(0x7C00_0000 | 0xC4 << 17 | inline(2));
    w.push(0xBF00_0000 | 0x06 << 16 | 1 << 8);
    w
}

/// `buffer_store_dword v4, v5, s[8:11], 0 offen`, `s_endpgm`.
fn tail() -> Vec<u32> {
    vec![
        vop2(V_LSHLREV_B32, ADDRESS, inline(2), V),
        0xE000_0000 | 0x1C << 18 | 1 << 12,
        0x80 << 24 | (8 >> 2) << 16 | OUT << 8 | ADDRESS,
        0xBF81_0000,
    ]
}

/// What the form writes that the store then takes, the first that holds: a VGPR (`v4`
/// itself), an SGPR, VCC, SCC.
fn sink(f: &FormDef) -> Vec<u32> {
    let outputs: Vec<&OperandDef> = f.base.operands.iter().filter(|o| o.output).collect();
    let field = |o: &&&OperandDef| o.field.is_some() && o.binary && !o.implicit;
    if outputs
        .iter()
        .filter(field)
        .any(|o| slot(&o.kind) == Some(Slot::Vgpr))
    {
        return Vec::new();
    }
    if let Some(o) = outputs
        .iter()
        .filter(field)
        .find(|o| slot(&o.kind) == Some(Slot::Scalar))
    {
        let code = if o.field.as_deref() == Some("SDATA") {
            SMEM_OUT
        } else {
            SCC_OUT
        };
        return vec![vop1(V_MOV_B32, OUT, code)];
    }
    if outputs
        .iter()
        .any(|o| o.kind == "OPR_VCC" || o.kind == "OPR_SREG" && o.format == "FMT_NUM_M64")
    {
        return vop3(V_CNDMASK_B32_E64, OUT, [inline(0), inline(1), VCC]).to_vec();
    }
    if outputs.iter().any(|o| o.kind == "OPR_SSRC_SPECIAL_SCC") {
        return vec![
            0x8000_0000 | 0x0A << 23 | SCC_OUT << 16 | inline(0) << 8 | inline(1),
            vop1(V_MOV_B32, OUT, SCC_OUT),
        ];
    }
    Vec::new()
}

/// The operand values of the probe: inputs from `v1`..`v3` and root constants, outputs to
/// `v4`, `s22` or `s32`, addresses from `v5` and the loaded descriptors.
fn operands(f: &FormDef) -> Vec<(String, u32)> {
    let enc = f.base_encoding;
    let (mut vgprs, mut scalars) = (0, 0);
    let mut values = Vec::new();
    for (field, o) in encoded(&f.base.operands) {
        let Some(slot) = slot(&o.kind) else { continue };
        let Some(width) = enc.field(field).map(bits::width) else {
            continue;
        };
        let reg = match (slot, field) {
            (Slot::Fixed(code), _) => code,
            (Slot::Vgpr, "ADDR" | "VADDR") if f.form != Form::Mimg => ADDRESS,
            (Slot::Vgpr, _) if o.output && !o.input => OUT,
            (Slot::Vgpr, _) => {
                vgprs += 1;
                INPUTS[(vgprs - 1) % INPUTS.len()]
            }
            (Slot::Scalar, "SBASE") if o.format == "FMT_RSRC_SCALAR" => 8,
            (Slot::Scalar, "SBASE") => 4,
            (Slot::Scalar, "SRSRC") => 8,
            (Slot::Scalar, "SSAMP") => 12,
            (Slot::Scalar, "SOFFSET") if f.form == Form::Smem => NULL,
            (Slot::Scalar, "SOFFSET") => inline(0),
            (Slot::Scalar, "SADDR") if f.form == Form::Global => 4,
            (Slot::Scalar, "SADDR") => NULL,
            (Slot::Scalar, "SDATA") => SMEM_OUT,
            (Slot::Scalar, _) if o.output && !o.input => SCC_OUT,
            (Slot::Scalar, _) => {
                scalars += 1;
                SCALARS[(scalars - 1) % SCALARS.len()]
            }
            _ => 0,
        };
        values.push((field.to_owned(), register_field(field, width, slot, reg)));
    }
    values.extend(neutral(f));
    values
}

/// The fields a probe needs beside its operands: the extension's source-0 code and its
/// identity selects and lanes, OFFEN for an address in a VGPR, a 32-bit float format.
fn neutral(f: &FormDef) -> Vec<(String, u32)> {
    let mut v: Vec<(&str, u32)> = match f.form.extension() {
        Some(Extension::Sdwa) => vec![("DST_SEL", 6), ("SRC0_SEL", 6), ("SRC1_SEL", 6), ("SD", 1)],
        Some(Extension::Dpp16) => vec![("DPP_CTRL", 0xE4), ("ROW_MASK", 0xF), ("BANK_MASK", 0xF)],
        Some(Extension::Dpp8) => (0..8).map(|k| (LANES[k], k as u32)).collect(),
        None => Vec::new(),
    };
    if let Some(ext) = f.form.extension() {
        v.push(("SRC0", ext.src0()));
    }
    if matches!(f.form, Form::Mubuf | Form::Mtbuf) {
        v.push(("OFFEN", 1));
    }
    if f.form == Form::Mtbuf {
        v.push(("FORMAT", 22));
    }
    if f.form == Form::Mimg {
        v.extend([("DMASK", 1), ("R128", 1)]);
    }
    v.into_iter().map(|(k, x)| (k.to_owned(), x)).collect()
}

const LANES: [&str; 8] = [
    "LANE_SEL_0",
    "LANE_SEL_1",
    "LANE_SEL_2",
    "LANE_SEL_3",
    "LANE_SEL_4",
    "LANE_SEL_5",
    "LANE_SEL_6",
    "LANE_SEL_7",
];

/// A modifier, the value the probe gives it, and the fields it only matters beside (a
/// sign extension of a byte select, a bound control of a row shift): the modifier's probe
/// is held against the probe of those alone.
type Modifier = (&'static str, u32, &'static [(&'static str, u32)]);

const SDWA: [Modifier; 9] = [
    ("SRC0_SEL", 1, &[]),
    ("SRC1_SEL", 5, &[]),
    ("DST_SEL", 5, &[]),
    ("DST_UNUSED", 2, &[("DST_SEL", 5)]),
    ("SRC0_SEXT", 1, &[("SRC0_SEL", 1)]),
    ("SRC0_NEG", 1, &[]),
    ("SRC0_ABS", 1, &[]),
    ("CLAMP", 1, &[]),
    ("OMOD", 1, &[]),
];
const DPP16: [Modifier; 7] = [
    ("DPP_CTRL", 0x111, &[]),
    ("ROW_MASK", 0x5, &[]),
    ("BANK_MASK", 0x5, &[]),
    ("BOUND_CTRL", 1, &[("DPP_CTRL", 0x111)]),
    ("FI", 1, &[("DPP_CTRL", 0x111)]),
    ("SRC0_NEG", 1, &[]),
    ("SRC0_ABS", 1, &[]),
];
const DPP8: [Modifier; 1] = [("LANE_SEL_0", 7, &[])];
const VOP3: [Modifier; 5] = [
    ("ABS", 1, &[]),
    ("NEG", 1, &[]),
    ("OMOD", 1, &[]),
    ("CLAMP", 1, &[]),
    ("OP_SEL", 1, &[]),
];
/// OP_SEL beside OP_SEL_HI: the high half of a source it marks as 16-bit (`v_fma_mix*`)
/// or of the low result's first source (`v_pk_*`).
const VOP3P: [Modifier; 5] = [
    ("NEG", 1, &[]),
    ("NEG_HI", 1, &[]),
    ("OP_SEL", 1, &[("OP_SEL_HI", 1)]),
    ("OP_SEL_HI", 1, &[]),
    ("CLAMP", 1, &[]),
];

fn modifiers(spec: &Spec, f: &FormDef) -> Vec<Modifier> {
    let all: &[Modifier] = match (f.form, f.form.extension()) {
        (_, Some(Extension::Sdwa)) => &SDWA,
        (_, Some(Extension::Dpp16)) => &DPP16,
        (_, Some(Extension::Dpp8)) => &DPP8,
        (Form::Vop3 | Form::Vop3b, None) => &VOP3,
        (Form::Vop3p, None) => &VOP3P,
        _ => &[],
    };
    let op_sel = |m: Modifier| match (f.form, m.0) {
        (Form::Vop3, "OP_SEL") if kinds(spec, f, true).iter().any(|k| k.ends_with("16")) => {
            ("OP_SEL", 8, m.2)
        }
        _ => m,
    };
    all.iter()
        .copied()
        .filter(|(field, ..)| f.base_encoding.field(field).is_some())
        .map(op_sel)
        .collect()
}

#[derive(Debug, Clone, Serialize)]
pub struct Probe {
    /// `accepted`, `refused` (the translator's reason), `failed` (an error not about the
    /// form, or a panic).
    pub outcome: String,
    pub reason: Option<String>,
    /// The reason is the opcode's own name: the translator has no lowering for it.
    pub refused_by_name: bool,
    /// A buffer access refused with its offset in a VGPR and accepted without: the
    /// refusal of the first.
    pub refused_with_offen: Option<String>,
    pub ir: Ir,
    pub modifiers: Vec<ModifierProbe>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModifierProbe {
    pub field: String,
    /// `honoured` (the translation changes), `ignored` (the same bytes), `refused`.
    pub outcome: String,
    pub reason: Option<String>,
    /// Whether the modifier means anything for this operation (ABS, NEG and OMOD for
    /// floats, CLAMP for numbers, OP_SEL for 16-bit data; the extensions' always).
    pub applies: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Ir {
    /// `modelled`, `dropped` (scheduling only), `refused`, `failed`.
    pub status: String,
    pub reason: Option<String>,
    pub reads: Vec<String>,
    pub writes: Vec<String>,
    /// Where the IR's implicit registers and the specification's differ.
    pub differences: Vec<String>,
}

/// The probe program of `f`, with `extra` fields set; the offset of the form in it.
fn program(f: &FormDef, extra: &[(&str, u32)]) -> (Vec<u32>, usize) {
    let mut values = operands(f);
    values.extend(extra.iter().map(|(k, v)| ((*k).to_owned(), *v)));
    let set: Vec<(&str, u32)> = values.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let mut code = setup();
    let at = 4 * code.len();
    code.extend(encode(f.base_encoding, f.opcode, &set));
    code.extend(sink(f));
    code.extend(tail());
    (code, at)
}

/// The translation of `code` under default options and a host that says nothing of itself.
fn translate(code: &[u32]) -> Result<blake3::Hash, String> {
    let container = crate::container::container_with_lds(code, 1);
    let options = Options::from_vars(|_| None, HostModel::default());
    let made = panic::catch_unwind(AssertUnwindSafe(|| {
        emit::with_options(&options, || emit::translate(&container))
    }));
    match made {
        Ok(Ok(shader)) => Ok(blake3::hash(&shader.dxil)),
        Ok(Err(e)) => Err(why(&e)),
        Err(p) => Err(format!(
            "panic: {}",
            p.downcast_ref::<String>()
                .map(String::as_str)
                .or(p.downcast_ref::<&str>().copied())
                .unwrap_or("?")
        )),
    }
}

fn why(e: &ShaderError) -> String {
    match e {
        ShaderError::Unsupported { what, .. } => format!("unsupported: {what}"),
        other => other.to_string(),
    }
}

/// `f` through the translator and the IR, alone and with each modifier; a buffer access
/// refused with its offset in a VGPR again without.
pub fn probe(spec: &Spec, f: &FormDef) -> Probe {
    let (code, at) = program(f, &[]);
    let name = f.name();
    let mut translated = translate(&code);
    let mut refused_with_offen = None;
    if let Err(first) = &translated
        && matches!(f.form, Form::Mubuf | Form::Mtbuf)
        && let Ok(h) = translate(&program(f, &[("OFFEN", 0)]).0)
    {
        refused_with_offen = Some(first.trim_start_matches("unsupported: ").to_owned());
        translated = Ok(h);
    }
    let (outcome, reason) = match &translated {
        Ok(_) => ("accepted", None),
        Err(r) if r.starts_with("unsupported: ") => {
            ("refused", Some(r["unsupported: ".len()..].to_owned()))
        }
        Err(r) => ("failed", Some(r.clone())),
    };
    let modifiers = match translated {
        Ok(base) => modifiers(spec, f)
            .into_iter()
            .map(|m| modifier(spec, f, base, m))
            .collect(),
        Err(_) => Vec::new(),
    };
    Probe {
        outcome: outcome.to_owned(),
        refused_by_name: reason.as_deref() == Some(name.as_str()),
        reason,
        refused_with_offen,
        ir: ir_effects(f, &code, at),
        modifiers,
    }
}

fn modifier(
    spec: &Spec,
    f: &FormDef,
    base: blake3::Hash,
    (field, value, context): Modifier,
) -> ModifierProbe {
    let against = match context {
        [] => Ok(base),
        _ => translate(&program(f, context).0),
    };
    let mut set = context.to_vec();
    set.push((field, value));
    let (outcome, reason) = match (against, translate(&program(f, &set).0)) {
        (Err(r), _) => ("refused", Some(format!("without it: {r}"))),
        (Ok(a), Ok(h)) if h == a => ("ignored", None),
        (Ok(_), Ok(_)) => ("honoured", None),
        (Ok(_), Err(r)) => ("refused", Some(r)),
    };
    ModifierProbe {
        field: field.to_owned(),
        outcome: outcome.to_owned(),
        reason,
        applies: applies(spec, f, field),
    }
}

/// Formats by kind: what the form reads and writes.
fn kinds(spec: &Spec, f: &FormDef, output: bool) -> Vec<String> {
    f.base
        .operands
        .iter()
        .filter(|o| o.output == output && !o.implicit && o.field.is_some())
        .map(|o| {
            spec.format(&o.format)
                .map_or(o.format.clone(), |d| format!("{}{}", d.kind, d.bits))
        })
        .collect()
}

/// Whether `field` means anything for `f` in the probe: ABS, NEG and OMOD for floats,
/// CLAMP for float results and integer arithmetic, OP_SEL for 16-bit data, the second
/// source's select for two sources; nothing for a compare that is always false or true;
/// FI never, every lane of the probe being active.
fn applies(spec: &Spec, f: &FormDef, field: &str) -> bool {
    let name = f.name();
    let constant = ["_f_", "_t_", "_tru_"]
        .iter()
        .any(|c| name.starts_with("v_cmp") && name.contains(c));
    if field == "FI" || constant {
        return false;
    }
    if field.starts_with("SRC1_") && f.base_encoding.field("VSRC1").is_none() {
        return false;
    }
    if f.form.extension().is_some() && !matches!(field, "SRC0_NEG" | "SRC0_ABS" | "CLAMP" | "OMOD")
    {
        return true;
    }
    let (ins, outs) = (kinds(spec, f, false), kinds(spec, f, true));
    let float = |k: &String| k.starts_with("float");
    let half = |k: &String| k.ends_with("16");
    match field {
        "ABS" | "NEG" | "SRC0_NEG" | "SRC0_ABS" | "NEG_HI" => ins.iter().any(float),
        "OMOD" => outs.iter().any(float),
        "CLAMP" => {
            outs.iter().any(float)
                || ["add", "sub", "mad", "mul", "dot", "sad"]
                    .iter()
                    .any(|t| name.contains(t))
        }
        "OP_SEL" | "OP_SEL_HI" => ins.iter().chain(&outs).any(half) || f.form == Form::Vop3p,
        _ => true,
    }
}

/// The registers of the IR's instruction at byte `at` of `code`, against the implicit
/// registers the specification lists (SCC, VCC, EXEC written, M0).
fn ir_effects(f: &FormDef, code: &[u32], at: usize) -> Ir {
    let bytes: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
    let built = panic::catch_unwind(|| ir::build(&bytes, false, 8));
    let program = match built {
        Ok(Ok(p)) => p,
        Ok(Err(ShaderError::Unsupported { what, .. })) => {
            return Ir {
                status: "refused".into(),
                reason: Some(what.to_owned()),
                ..Ir::default()
            };
        }
        Ok(Err(e)) => {
            return Ir {
                status: "failed".into(),
                reason: Some(e.to_string()),
                ..Ir::default()
            };
        }
        Err(_) => {
            return Ir {
                status: "failed".into(),
                reason: Some("panic".into()),
                ..Ir::default()
            };
        }
    };
    let found = program
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .find(|i| i.machine.offset == at);
    let Some(inst) = found else {
        return Ir {
            status: "dropped".into(),
            ..Ir::default()
        };
    };
    let names = |regs: &[(Reg, ir::Value)]| -> Vec<String> {
        let mut v: Vec<String> = regs
            .iter()
            .filter_map(|(r, _)| special(*r))
            .map(str::to_owned)
            .collect();
        v.dedup();
        v
    };
    let (reads, writes) = (names(&inst.reads), names(&inst.writes));
    Ir {
        status: "modelled".into(),
        reason: None,
        differences: differences(f, &reads, &writes),
        reads,
        writes,
    }
}

fn special(r: Reg) -> Option<&'static str> {
    match r {
        Reg::Scc => Some("SCC"),
        Reg::S(106 | 107) => Some("VCC"),
        Reg::S(124) => Some("M0"),
        Reg::S(126 | 127) => Some("EXEC"),
        _ => None,
    }
}

/// The special registers the specification says the form reads and writes, implicit or
/// fixed: VCC, EXEC, SCC, M0.
pub fn spec_specials(f: &FormDef) -> (Vec<&'static str>, Vec<&'static str>) {
    let (mut reads, mut writes) = (Vec::new(), Vec::new());
    for o in &f.base.operands {
        let explicit = o.field.is_some()
            && o.binary
            && !o.implicit
            && !matches!(o.kind.as_str(), "OPR_VCC" | "OPR_EXEC");
        let reg = match o.kind.as_str() {
            "OPR_VCC" => "VCC",
            "OPR_EXEC" | "OPR_SDST_EXEC" => "EXEC",
            "OPR_SSRC_SPECIAL_SCC" => "SCC",
            "OPR_SDST_M0" | "OPR_SREG_M0_INL" => "M0",
            _ => continue,
        };
        if explicit {
            continue;
        }
        for (holds, list) in [(o.input, &mut reads), (o.output, &mut writes)] {
            if holds && !list.contains(&reg) {
                list.push(reg);
            }
        }
    }
    (reads, writes)
}

/// The M0 a memory access reads for its LDS form only (`LDS` set), which the probe leaves
/// clear, is left out.
fn differences(f: &FormDef, reads: &[String], writes: &[String]) -> Vec<String> {
    let (mut spec_reads, spec_writes) = spec_specials(f);
    if f.base_encoding.field("LDS").is_some() {
        spec_reads.retain(|r| *r != "M0");
    }
    let mut out = Vec::new();
    let has = |list: &[String], reg: &str| list.iter().any(|r| r == reg);
    for reg in &spec_writes {
        if !has(writes, reg) {
            out.push(format!("the specification writes {reg}, the IR does not"));
        }
    }
    for reg in &spec_reads {
        if !has(reads, reg) {
            out.push(format!("the specification reads {reg}, the IR does not"));
        }
    }
    let explicit = |reg: &str| {
        f.base.operands.iter().any(|o| {
            o.field.is_some()
                && matches!(
                    (reg, o.kind.as_str()),
                    ("VCC", "OPR_VCC") | ("EXEC", "OPR_EXEC")
                )
        })
    };
    for reg in writes
        .iter()
        .filter(|r| !spec_writes.contains(&r.as_str()) && !explicit(r))
    {
        out.push(format!(
            "the IR writes {reg}, the specification does not say so"
        ));
    }
    let vector = f.form.is_vector_alu()
        || matches!(
            f.form,
            Form::Vintrp
                | Form::Ds
                | Form::Mubuf
                | Form::Mtbuf
                | Form::Mimg
                | Form::Flat
                | Form::Global
                | Form::Scratch
                | Form::Exp
        );
    for reg in reads
        .iter()
        .filter(|r| !spec_reads.contains(&r.as_str()) && !explicit(r))
    {
        if reg == "EXEC" && vector || reg == "VCC" && uses_vcc_operand(f) {
            continue;
        }
        out.push(format!(
            "the IR reads {reg}, the specification does not say so"
        ));
    }
    out
}

/// The probe passes VCC as an operand only where the specification names it.
fn uses_vcc_operand(f: &FormDef) -> bool {
    f.base.operands.iter().any(|o| o.kind == "OPR_VCC")
}

/// The translator and IR probe of `forms`, on `jobs` threads; the panic message of a
/// probe that panics is kept, not printed.
pub fn all(spec: &Spec, forms: &[FormDef], jobs: usize) -> Vec<Probe> {
    let hook = panic::take_hook();
    panic::set_hook(Box::new(|_| {}));
    let probes = crate::each(forms, jobs, |f| probe(spec, f));
    panic::set_hook(hook);
    probes
}
