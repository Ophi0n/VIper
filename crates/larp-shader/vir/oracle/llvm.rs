//! The decoder against LLVM's disassembler.
//!
//! [`corpus`] makes encodings for every opcode of the decoder's tables and of AMD's RDNA 2 XML
//! (`rdna2_opcodes.tsv`, from `scripts/oracles/mrisa_opcodes.py`), with representative operands
//! and modifiers. [`judge`] holds the decoder's reading of each against what
//! `llvm-mc -triple=amdgcn -mcpu=gfx1030 -disassemble` prints for the same bytes, once both
//! are put in one spelling ([`canonical`]). Each sample gets a [`Verdict`]; the differences
//! `llvm_known.toml` explains are expected, any other is a regression. `llvm-mc` runs in CI
//! Linux (`.github/workflows/oracles.yml`, [`llvm_mc_agrees_with_the_decoder`]); on the Mac
//! the same judge runs on LLVM's own disassembler tests where a copy is at hand
//! ([`llvm_tests_agree_with_the_decoder`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::gfx10::{self, Encoding, Fields, Instruction};

use super::{decoder_names, text};

const XML: &str = include_str!("rdna2_opcodes.tsv");
const KNOWN: &str = include_str!("llvm_known.toml");

/// Names of the encodings in the TSV and in the corpus keys.
const LABELS: [(Encoding, &str); 20] = {
    use Encoding::*;
    [
        (Sop2, "SOP2"),
        (Sopk, "SOPK"),
        (Sop1, "SOP1"),
        (Sopc, "SOPC"),
        (Sopp, "SOPP"),
        (Smem, "SMEM"),
        (Vop2, "VOP2"),
        (Vop1, "VOP1"),
        (Vopc, "VOPC"),
        (Vop3, "VOP3"),
        (Vop3p, "VOP3P"),
        (Vintrp, "VINTRP"),
        (Ds, "DS"),
        (Mubuf, "MUBUF"),
        (Mtbuf, "MTBUF"),
        (Mimg, "MIMG"),
        (Exp, "EXP"),
        (Flat, "FLAT"),
        (Global, "GLOBAL"),
        (Scratch, "SCRATCH"),
    ]
};

fn label(e: Encoding) -> &'static str {
    LABELS.iter().find(|(x, _)| *x == e).map(|(_, l)| *l).expect("a label")
}

fn encoding(label: &str) -> Encoding {
    LABELS.iter().find(|(_, l)| *l == label).map(|(e, _)| *e).expect("an encoding")
}

/// The static label of a TSV encoding name.
fn known_label(name: &str) -> Option<&'static str> {
    LABELS.iter().find(|(_, l)| *l == name).map(|(_, l)| *l)
}

/// An opcode of AMD's RDNA 2 XML: its forms (`lit`, `sdwa`, `dpp8`, `dpp16`, `sdst`, `nsa`)
/// and the operand fields of its base form with their types; `None` where the XML gives none
/// (an opcode of the decoder alone, or one whose only form is the literal one), and every
/// field is then taken as present.
#[derive(Debug, Clone, Default)]
struct Shape {
    name: String,
    forms: BTreeSet<String>,
    fields: Option<Vec<(String, String)>>,
}

fn xml() -> BTreeMap<(&'static str, u16), Shape> {
    let rows = XML.lines().filter(|l| !l.starts_with('#') && !l.is_empty());
    rows.filter_map(|row| {
        let [enc, opcode, name, forms, operands] = row.split('\t').collect::<Vec<_>>()[..] else { return None };
        let fields = (operands.split(','))
            .filter_map(|o| o.split_once(':').map(|(f, rest)| (f.to_owned(), rest.split(':').next().unwrap_or("").to_owned())))
            .collect();
        let forms: BTreeSet<String> = forms.split(',').filter(|f| *f != "-").map(str::to_owned).collect();
        let fields = (operands != "-" || forms.is_empty()).then_some(fields);
        Some(((known_label(enc)?, opcode.parse().ok()?), Shape { name: name.to_owned(), forms, fields }))
    })
    .collect()
}

/// How a sample varies from the plain form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Plain,
    Literal,
    /// `neg` on a float first source (VOP3).
    Modifiers,
    /// `clamp` and `mul:2` (float VOP3 that are not compares).
    Output,
    Sdwa,
    Dpp16,
    Dpp8,
}

impl Variant {
    fn name(self) -> &'static str {
        match self {
            Variant::Plain => "plain",
            Variant::Literal => "lit",
            Variant::Modifiers => "mods",
            Variant::Output => "clamp-omod",
            Variant::Sdwa => "sdwa",
            Variant::Dpp16 => "dpp16",
            Variant::Dpp8 => "dpp8",
        }
    }
}

/// One encoding of the corpus, `<encoding>:<opcode>:<variant>`.
#[derive(Debug, Clone)]
pub(super) struct Sample {
    pub key: String,
    pub words: Vec<u32>,
}

const LITERAL: u32 = 0x1234_5678;
const SRC: [u32; 3] = [8, 12, 16];

fn kind<'a>(shape: &'a Shape, field: &str) -> Option<&'a str> {
    shape.fields.as_ref()?.iter().find(|(f, _)| f == field).map(|(_, t)| t.as_str())
}

/// Operand codes: a VGPR, or the SGPR of the same number where the field takes no VGPR.
fn source(shape: &Shape, field: &str, n: u32) -> u32 {
    match kind(shape, field) {
        Some(t) if t.starts_with("OPR_SREG") || t.starts_with("OPR_SSRC") || t == "OPR_SDST" => n,
        Some("OPR_ATTR") => 1,
        Some("OPR_PARAM") => 2,
        _ => 256 + n,
    }
}

fn has(shape: &Shape, field: &str) -> bool {
    shape.fields.as_ref().is_none_or(|fields| fields.iter().any(|(f, _)| f == field))
}

/// `value` where the form has `field`, else 0.
fn field(shape: &Shape, field: &str, value: u32) -> u32 {
    if has(shape, field) { value } else { 0 }
}

/// The first source is a float: the last type of the name is.
fn float_source(name: &str) -> bool {
    matches!(name.rsplit('_').next(), Some("f16" | "f32" | "f64"))
}

/// Every type of the name (`f32`, `u8`...) is a float.
fn all_float(name: &str) -> bool {
    let types: Vec<&str> = name.split('_').filter(|t| t.len() > 1 && t[1..].parse::<u8>().is_ok()).collect();
    !types.is_empty() && types.iter().all(|t| t.starts_with('f'))
}

/// The field takes a literal: a source of any kind, not a register class alone or an
/// attribute (unknown fields are taken to).
fn takes_literal(shape: &Shape, field: &str) -> bool {
    kind(shape, field).is_none_or(|t| matches!(t, "OPR_SRC" | "OPR_SRC_NOLDS" | "OPR_SSRC" | "OPR_SSRC_NOLDS"))
}

/// The VALU source fields of a form, in order.
fn sources(shape: &Shape) -> u32 {
    ["SRC0", "SRC1", "SRC2"].iter().filter(|f| has(shape, f)).count() as u32
}

fn vop3(op: u16, shape: &Shape, variant: Variant, vop3p: bool) -> Vec<u32> {
    let n = sources(shape);
    let src = |i: usize| if (i as u32) < n { source(shape, ["SRC0", "SRC1", "SRC2"][i], SRC[i]) } else { 0 };
    let vdst = match kind(shape, "VDST") {
        Some("OPR_EXEC") => 126,
        _ => field(shape, "VDST", 4),
    };
    let sdst = if shape.forms.contains("sdst") { 106 << 8 } else { 0 };
    let src0 = if variant == Variant::Literal { 255 } else { src(0) };
    let mut w0 = (if vop3p { 0x33 } else { 0x35 }) << 26 | u32::from(op) << 16 | sdst | vdst;
    let mut w1 = src0 | src(1) << 9 | src(2) << 18;
    if vop3p {
        w0 |= 1 << 14;
        w1 |= 3 << 27;
    }
    match variant {
        Variant::Modifiers => w1 |= 1 << 29,
        Variant::Output => {
            w0 |= 1 << 15;
            w1 |= 1 << 27;
        }
        _ => {}
    }
    let mut words = vec![w0, w1];
    if variant == Variant::Literal {
        words.push(LITERAL);
    }
    words
}

/// VOP1, VOP2 and VOPC in their own encodings: `v4 = op(v8, v12)`.
fn vop(encoding: Encoding, op: u16, shape: &Shape, variant: Variant) -> Vec<u32> {
    let op = u32::from(op);
    let src0 = match variant {
        Variant::Literal => 255,
        Variant::Sdwa => 0xF9,
        Variant::Dpp16 => 0xFA,
        Variant::Dpp8 => 0xE9,
        _ => source(shape, "SRC0", SRC[0]),
    };
    let w0 = match encoding {
        Encoding::Vop1 => 0x3F << 25 | field(shape, "VDST", 4) << 17 | op << 9 | field(shape, "SRC0", src0),
        Encoding::Vopc => 0x3E << 25 | op << 17 | SRC[1] << 9 | src0,
        _ => op << 25 | 4 << 17 | SRC[1] << 9 | src0,
    };
    let ext = match variant {
        Variant::Literal => LITERAL,
        // dst_sel:WORD_0 dst_unused:UNUSED_PRESERVE src0_sel:WORD_1 src1_sel:BYTE_2; a
        // compare writes s4 instead (`v_cmpx` writes EXEC only).
        Variant::Sdwa if encoding == Encoding::Vopc && shape.name.starts_with("v_cmpx") => SRC[0] | 5 << 16 | 2 << 24,
        Variant::Sdwa if encoding == Encoding::Vopc => SRC[0] | (1 << 15 | 4 << 8) | 5 << 16 | 2 << 24,
        Variant::Sdwa if encoding == Encoding::Vop1 => SRC[0] | 4 << 8 | 2 << 11 | 5 << 16,
        Variant::Sdwa => SRC[0] | 4 << 8 | 2 << 11 | 5 << 16 | 2 << 24,
        // quad_perm:[1,0,3,2] row_mask:0xf bank_mask:0xf.
        Variant::Dpp16 => SRC[0] | 0xB1 << 8 | 0xF << 24 | 0xF << 28,
        // dpp8:[7,6,5,4,3,2,1,0].
        Variant::Dpp8 => SRC[0] | (0..8).fold(0, |s, i| s | (7 - i) << (3 * i)) << 8,
        _ if mk(&shape.name) => LITERAL,
        _ => return vec![w0],
    };
    vec![w0, ext]
}

/// `v_madmk_*`, `v_madak_*`, `v_fmamk_*`, `v_fmaak_*`: a literal is their third operand.
fn mk(name: &str) -> bool {
    ["mk_f32", "ak_f32", "mk_f16", "ak_f16"].iter().any(|s| name.ends_with(s))
}

fn scalar(encoding: Encoding, op: u16, shape: &Shape, variant: Variant) -> Vec<u32> {
    let op = u32::from(op);
    let ssrc0 = if variant == Variant::Literal { 255 } else { field(shape, "SSRC0", 8) };
    let sdst = field(shape, "SDST", 4);
    let simm = match kind(shape, "SIMM16") {
        Some("OPR_LABEL") => 0,
        Some("OPR_HWREG") => 1 | 31 << 11,
        Some("OPR_WAITCNT") => 0x3F71,
        Some("OPR_SENDMSG") => 3,
        _ => 0x12,
    };
    let mut words = match encoding {
        Encoding::Sop2 => vec![0b10 << 30 | op << 23 | sdst << 16 | 12 << 8 | ssrc0],
        Encoding::Sop1 => vec![0x17D << 23 | sdst << 16 | op << 8 | ssrc0],
        Encoding::Sopc => vec![0x17E << 23 | op << 16 | 12 << 8 | ssrc0],
        Encoding::Sopk => vec![0b1011 << 28 | op << 23 | sdst << 16 | field(shape, "SIMM16", simm)],
        _ => vec![0x17F << 23 | op << 16 | field(shape, "SIMM16", simm)],
    };
    let imm32 = shape.name == "s_setreg_imm32_b32";
    if variant == Variant::Literal || imm32 {
        words.push(LITERAL);
    }
    words
}

fn memory(encoding: Encoding, op: u16, shape: &Shape) -> Vec<u32> {
    let op = u32::from(op);
    let field = |f: &str, value: u32| field(shape, f, value);
    match encoding {
        Encoding::Smem => vec![0x3D << 26 | op << 18 | field("SDATA", 16) << 6 | field("SBASE", 4 >> 1), field("SOFFSET", 125 << 25 | 0x10)],
        Encoding::Vintrp => vec![0x32 << 26 | 4 << 18 | op << 16 | 1 << 10 | 2 << 8 | (source(shape, "VSRC", SRC[0]) % 256)],
        Encoding::Ds => {
            // `ds_nop` has no offset; GWS and ordered counts go to GDS (LLVM refuses them without).
            let offset = if shape.name == "ds_nop" { 0 } else { 0x10 };
            let gds = u32::from(shape.name.starts_with("ds_gws") || shape.name == "ds_ordered_count");
            vec![0x36 << 26 | op << 18 | gds << 17 | offset, field("VDST", 4) << 24 | field("DATA1", SRC[2]) << 16 | field("DATA0", SRC[1]) << 8 | field("ADDR", SRC[0])]
        }
        Encoding::Mubuf => {
            // `buffer_gl0_inv`, `buffer_gl1_inv`: no operand, every field zero.
            let addressed = field("VADDR", 1 << 12 | 0x10);
            vec![0x38 << 26 | (op >> 7) << 25 | (op & 0x7F) << 18 | addressed, field("SOFFSET", 2) << 24 | field("SRSRC", 8 >> 2) << 16 | field("VDATA", 4) << 8 | field("VADDR", SRC[0])]
        }
        Encoding::Mtbuf => vec![0x3A << 26 | 22 << 19 | (op & 7) << 16 | 1 << 12 | 0x10, 2 << 24 | (op >> 3) << 21 | (8 >> 2) << 16 | 4 << 8 | SRC[0]],
        // A ray: dmask 0xf, unorm, a 128-bit descriptor, no dimension (LLVM's gfx1030 tests).
        Encoding::Mimg if shape.name.contains("_bvh") => vec![0x3C << 26 | (op & 0x7F) << 18 | 1 << 15 | 1 << 12 | 0xF << 8 | op >> 7, (8 >> 2) << 16 | 4 << 8 | SRC[0]],
        Encoding::Mimg => vec![0x3C << 26 | (op & 0x7F) << 18 | 1 << 8 | 1 << 3 | op >> 7, field("SSAMP", 12 >> 2) << 21 | (8 >> 2) << 16 | 4 << 8 | SRC[0]],
        Encoding::Exp => vec![0x3E << 26 | 1 << 11 | 0xF, SRC[2] << 24 | SRC[1] << 16 | SRC[0] << 8 | 4],
        _ => {
            let segment = match encoding {
                Encoding::Scratch => 1,
                Encoding::Global => 2,
                _ => 0,
            };
            // `off`: FLAT takes no SGPR base either, and LLVM refuses another value there.
            vec![0x37 << 26 | op << 18 | segment << 14 | 0x10, field("VDST", 4) << 24 | 125 << 16 | field("DATA", SRC[1]) << 8 | SRC[0]]
        }
    }
}

fn words(encoding: Encoding, op: u16, shape: &Shape, variant: Variant) -> Vec<u32> {
    match encoding {
        Encoding::Vop3 => vop3(op, shape, variant, false),
        Encoding::Vop3p => vop3(op, shape, variant, true),
        Encoding::Vop1 | Encoding::Vop2 | Encoding::Vopc => vop(encoding, op, shape, variant),
        Encoding::Sop2 | Encoding::Sop1 | Encoding::Sopc | Encoding::Sopk | Encoding::Sopp => scalar(encoding, op, shape, variant),
        _ => memory(encoding, op, shape),
    }
}

/// The variants a form is sampled in.
fn variants(encoding: Encoding, shape: &Shape) -> Vec<Variant> {
    let mut out = vec![Variant::Plain];
    let form = |f: &str| shape.forms.contains(f);
    let salu = matches!(encoding, Encoding::Sop1 | Encoding::Sop2 | Encoding::Sopc) && has(shape, "SSRC0") && takes_literal(shape, "SSRC0");
    let valu = form("lit") && has(shape, "SRC0") && takes_literal(shape, "SRC0") && !mk(&shape.name);
    if salu || valu && !matches!(encoding, Encoding::Sopk) {
        out.push(Variant::Literal);
    }
    let attr = kind(shape, "SRC0") == Some("OPR_ATTR");
    if encoding == Encoding::Vop3 && float_source(&shape.name) && has(shape, "SRC0") && !attr {
        out.push(Variant::Modifiers);
    }
    if encoding == Encoding::Vop3 && all_float(&shape.name) && !shape.name.starts_with("v_cmp") && !form("sdst") && !attr {
        out.push(Variant::Output);
    }
    for (f, v) in [("sdwa", Variant::Sdwa), ("dpp16", Variant::Dpp16), ("dpp8", Variant::Dpp8)] {
        if form(f) {
            out.push(v);
        }
    }
    out
}

/// Every (encoding, opcode) of the decoder's tables and of the XML, with the XML's shape
/// where it has one. The decoder's VOP3 forms of VOP1, VOP2 and VOPC opcodes count as its
/// VOP3 opcodes.
fn opcodes() -> BTreeMap<(&'static str, u16), Shape> {
    let mut all = xml();
    for (encoding, opcode, name) in decoder_names() {
        all.entry((label(encoding), opcode)).or_insert_with(|| Shape { name: name.to_owned(), ..Shape::default() });
    }
    all
}

pub(super) fn corpus() -> Vec<Sample> {
    let mut out = Vec::new();
    for ((name, opcode), shape) in opcodes() {
        let encoding = encoding(name);
        for variant in variants(encoding, &shape) {
            let key = format!("{name}:{opcode:03x}:{}", variant.name());
            out.push(Sample { key, words: words(encoding, opcode, &shape, variant) });
        }
    }
    out
}

/// What became of a sample.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Verdict {
    Agree,
    /// Both decode it, under different names.
    Name,
    /// Same name, different operands or modifiers.
    Operands,
    /// The decoder has no name for it, or reads another length.
    ViperCannot,
    /// LLVM refuses it, or reads another length.
    LlvmCannot,
    /// Neither decodes it.
    Neither,
}

impl Verdict {
    fn tag(&self) -> &'static str {
        match self {
            Verdict::Agree => "agree",
            Verdict::Name => "name",
            Verdict::Operands => "operands",
            Verdict::ViperCannot => "viper-cannot",
            Verdict::LlvmCannot => "llvm-cannot",
            Verdict::Neither => "neither",
        }
    }
}

/// Opcodes whose immediate is a branch target or ignored: it is not compared.
const UNCOMPARED: [&str; 11] = [
    "s_branch",
    "s_call_b64",
    "s_endpgm",
    "s_endpgm_saved",
    "s_endpgm_ordered_ps_done",
    "s_code_end",
    "s_barrier",
    "s_wakeup",
    "s_icache_inv",
    "s_ttracedata",
    "s_wait_idle",
];

fn uncompared(name: &str) -> bool {
    UNCOMPARED.contains(&name) || name.starts_with("s_cbranch_")
}

/// `s_waitcnt`'s counters (`vmcnt(n)`, `expcnt(n)`, `lgkmcnt(n)`, `&` between them, or a
/// number) as the immediate they encode on GFX10.
fn waitcnt(ops: &[String]) -> Vec<String> {
    let mut imm: i64 = 0xFF7F;
    for op in ops {
        let count = |p: &str| op.strip_prefix(p).and_then(|r| r.strip_suffix(')')).and_then(number);
        if let Some(n) = number(op) {
            imm = n;
        } else if let Some(n) = count("vmcnt(") {
            imm = imm & !0xC00F | n & 0xF | (n >> 4) << 14;
        } else if let Some(n) = count("expcnt(") {
            imm = imm & !0x70 | (n & 7) << 4;
        } else if let Some(n) = count("lgkmcnt(") {
            imm = imm & !0x3F00 | (n & 0x3F) << 8;
        }
    }
    vec![imm.to_string()]
}

/// Splits at commas and blanks outside brackets and parentheses; blanks inside go.
fn tokens(rest: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
    for c in rest.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 && (c == ',' || c.is_whitespace()) {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        } else if !c.is_whitespace() {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn number(token: &str) -> Option<i64> {
    let (negative, digits) = token.strip_prefix('-').map_or((false, token), |d| (true, d));
    let value = match digits.strip_prefix("0x") {
        Some(hex) => i64::from_str_radix(hex, 16).ok()?,
        None => digits.parse::<i64>().ok()?,
    };
    Some(if negative { -value } else { value })
}

/// One spelling of a token: numbers in decimal, `abs(x)` as `|x|`, `lit(x)` as `x`.
fn spelled(token: &str) -> String {
    let token = token.to_lowercase().replace("inst_offset:", "offset:");
    if let Some(inner) = token.strip_prefix("lit(").and_then(|t| t.strip_suffix(')')) {
        return spelled(inner);
    }
    if let Some((neg, inner)) = token.split_once("abs(").filter(|(n, _)| n.is_empty() || *n == "-") {
        return format!("{neg}|{}|", inner.strip_suffix(')').unwrap_or(inner));
    }
    if let Some(args) = token.strip_prefix("hwreg(").and_then(|t| t.strip_suffix(')')) {
        return hwreg(args);
    }
    if let Some(args) = token.strip_prefix("sendmsg(").and_then(|t| t.strip_suffix(')')) {
        return sendmsg(args);
    }
    if let Some(n) = token.strip_prefix("format:[").and_then(|t| t.strip_suffix(']')).and_then(number) {
        return format!("format:{n}");
    }
    if let Some(n) = number(&token) {
        return n.to_string();
    }
    if let Some((key, value)) = token.split_once(':')
        && let Some(n) = number(value)
    {
        return format!("{key}:{n}");
    }
    token
}

/// Hardware registers by LLVM's names for GFX10 and the decoder's.
const HWREGS: [(&str, u32); 21] = [
    ("hw_reg_mode", 1),
    ("hw_reg_status", 2),
    ("hw_reg_trapsts", 3),
    ("hw_reg_hw_id", 4),
    ("hw_reg_gpr_alloc", 5),
    ("hw_reg_lds_alloc", 6),
    ("hw_reg_ib_sts", 7),
    ("hw_reg_sh_mem_bases", 15),
    ("hw_reg_tba_lo", 16),
    ("hw_reg_tba_hi", 17),
    ("hw_reg_tma_lo", 18),
    ("hw_reg_tma_hi", 19),
    ("hw_reg_flat_scr_lo", 20),
    ("hw_reg_flat_scr_hi", 21),
    ("hw_reg_shader_flat_scratch_lo", 20),
    ("hw_reg_shader_flat_scratch_hi", 21),
    ("hw_reg_xnack_mask", 22),
    ("hw_reg_hw_id1", 23),
    ("hw_reg_hw_id2", 24),
    ("hw_reg_pops_packer", 25),
    ("hw_reg_shader_cycles", 29),
];

/// `hwreg(id, offset, size)` with the register by number and the defaults written out.
fn hwreg(args: &str) -> String {
    let mut parts = args.split(',');
    let id = parts.next().unwrap_or("");
    let id = HWREGS.iter().find(|(n, _)| *n == id).map_or_else(|| number(id).unwrap_or(-1), |(_, i)| i64::from(*i));
    let offset = parts.next().and_then(number).unwrap_or(0);
    let size = parts.next().and_then(number).unwrap_or(32);
    format!("hwreg({id},{offset},{size})")
}

/// Messages and GS operations by the names either side gives them.
const MESSAGES: [(&str, i64); 18] = [
    ("msg_interrupt", 1),
    ("msg_gs", 2),
    ("msg_gs_done", 3),
    ("msg_savewave", 4),
    ("msg_stall_wave_gen", 5),
    ("msg_halt_waves", 6),
    ("msg_ordered_ps_done", 7),
    ("msg_early_prim_dealloc", 8),
    ("msg_gs_alloc_req", 9),
    ("msg_get_doorbell", 10),
    ("msg_get_ddid", 11),
    ("msg_sysmsg", 15),
    ("gs_op_nop", 0),
    ("gs_op_cut", 1),
    ("gs_op_emit", 2),
    ("gs_op_emit_cut", 3),
    ("sysmsg_op_ecc_err_interrupt", 1),
    ("sysmsg_op_reg_rd", 2),
];

/// `sendmsg(message, operation, stream)` as the immediate it encodes.
fn sendmsg(args: &str) -> String {
    let value = |part: &str| MESSAGES.iter().find(|(n, _)| *n == part).map_or_else(|| number(part).unwrap_or(0), |(_, v)| *v);
    let parts: Vec<i64> = args.split(',').map(value).collect();
    let field = |i: usize| parts.get(i).copied().unwrap_or(0);
    (field(0) | field(1) << 4 | field(2) << 8).to_string()
}

/// A modifier, as opposed to a positional operand: compared as a set.
fn modifier(token: &str) -> bool {
    const FLAGS: [&str; 16] = ["glc", "slc", "dlc", "lds", "tfe", "lwe", "d16", "a16", "r128", "unorm", "gds", "offen", "idxen", "clamp", "done", "compr"];
    FLAGS.contains(&token) || token == "vm" || token == "high" || token.split_once(':').is_some_and(|(k, _)| !k.contains('[') && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// Modifiers both sides may leave out (the decoder writes no `dmask:1`, LLVM no `dmask:0`).
const DEFAULTS: [&str; 12] = [
    "dst_sel:dword",
    "dst_unused:unused_pad",
    "src0_sel:dword",
    "src1_sel:dword",
    "row_mask:15",
    "bank_mask:15",
    "bound_ctrl:0",
    "fi:0",
    "offset:0",
    "dmask:0",
    "dmask:1",
    "format:[buf_fmt_8_unorm]",
];

/// An `op_sel`, `neg_lo` or `neg_hi` of zeros, or an `op_sel_hi` of ones.
fn default_array(token: &str) -> bool {
    let Some((key, list)) = token.split_once(":[") else { return false };
    let want = match key {
        "op_sel" | "neg_lo" | "neg_hi" => '0',
        "op_sel_hi" => '1',
        _ => return false,
    };
    list.trim_end_matches(']').split(',').all(|b| b.len() == 1 && b.starts_with(want))
}

/// `(name, operands)` in one spelling, from either side's text.
pub(super) fn canonical(line: &str) -> (String, Vec<String>) {
    let line = line.trim().to_lowercase();
    let (name, rest) = line.split_once(char::is_whitespace).unwrap_or((&line, ""));
    let mut name = name.to_owned();
    for suffix in ["_e32", "_e64", "_sdwa", "_dpp8", "_dpp16", "_dpp"] {
        if let Some(n) = name.strip_suffix(suffix) {
            name = n.to_owned();
        }
    }
    let flat = ["flat_", "global_", "scratch_"].iter().any(|p| name.starts_with(p));
    let mut ops: Vec<String> = (tokens(rest).iter())
        .map(|t| spelled(t))
        .map(|t| if flat && t == "null" { "off".to_owned() } else { t })
        .filter(|t| !DEFAULTS.contains(&t.as_str()) && !default_array(t))
        .collect();
    if uncompared(&name) {
        ops.retain(|t| !t.starts_with("label_") && number(t).is_none());
    }
    if name == "s_waitcnt" {
        ops = waitcnt(&ops);
    }
    // A ray's dmask, dimension, descriptor size and unorm are fixed: LLVM writes none of them.
    if name.contains("_bvh") {
        ops.retain(|t| !t.starts_with("dmask:") && !t.starts_with("dim:") && t != "r128" && t != "unorm");
    }
    let (mut modifiers, mut positional): (Vec<String>, Vec<String>) = ops.into_iter().partition(|t| modifier(t));
    modifiers.sort();
    positional.extend(modifiers);
    (name, positional)
}

/// Two operands are the same, or the decoder's 32-bit literal carries LLVM's 16-bit one.
fn same(viper: &str, llvm: &str) -> bool {
    viper == llvm || matches!((number(viper), number(llvm)), (Some(v), Some(l)) if (0..=0xFFFF).contains(&l) && v & 0xFFFF == l)
}

/// The decoder's reading of `words` in its own text, or why it has none. A branch whose
/// target falls outside the bytes is read with offset 0 (the decoder follows control flow;
/// the target is not compared).
fn viper(words: &[u32]) -> Result<String, &'static str> {
    let decode = |words: &[u32]| {
        let mut all = words.to_vec();
        all.push(0xBF81_0000);
        gfx10::decode(&all.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>())
    };
    let branchless = || [&[words[0] & !0xFFFF][..], &words[1..]].concat();
    let sopp_or_sopk = words[0] >> 23 == 0x17F || words[0] >> 28 == 0xB;
    let insts = decode(words).or_else(|e| if sopp_or_sopk { decode(&branchless()) } else { Err(e) }).map_err(|_| "the decoder refuses it")?;
    let first = insts.first().ok_or("nothing decoded")?;
    if first.words.len() != words.len() {
        return Err("another length");
    }
    if first.name().is_none() {
        return Err("no name");
    }
    Ok(spoken(first))
}

/// The decoder's text, with what only its printer says otherwise put as LLVM says it: the
/// `exec` destination of `v_cmpx` left out, an unused MUBUF address as `off`, VOP1's SDWA
/// `src1_sel` dropped, `op_sel` and the packed modifiers as arrays.
fn spoken(inst: &Instruction) -> String {
    let name = inst.name().unwrap_or("?");
    let mut text = inst.text(false);
    match inst.fields(false) {
        Fields::Valu(v) if inst.encoding == Encoding::Vop3p => return packed(name, &v),
        Fields::Valu(v) => {
            if name.starts_with("v_cmpx") {
                text = text.replacen(" exec_lo,", "", 1);
            }
            if inst.encoding == Encoding::Vop1 {
                text = without(&text, " src1_sel:");
            }
            if name.starts_with("v_permlane") {
                text = without(&without(&text, " fi:1"), " bound_ctrl:1");
                if v.opsel & 3 != 0 {
                    let _ = write!(text, " op_sel:[{},{}]", v.opsel & 1, v.opsel >> 1 & 1);
                }
            } else if inst.encoding == Encoding::Vop3 && v.opsel != 0 {
                text = unwrapped(&text);
                let n = v.src.len();
                let mask = v.opsel & ((1 << n) - 1) | (v.opsel >> 3 & 1) << n;
                let _ = write!(text, " op_sel:[{}]", bits(mask, n + 1));
            }
        }
        Fields::Buffer { addr, offen: false, idxen: false, .. } => text = text.replacen(&format!(", {addr},"), ", off,", 1),
        _ => {}
    }
    text
}

/// `text` without the token that starts with `start`.
fn without(text: &str, start: &str) -> String {
    let Some(at) = text.find(start) else { return text.to_owned() };
    let end = text[at + 1..].find(' ').map_or(text.len(), |e| at + 1 + e);
    format!("{}{}", &text[..at], &text[end..])
}

/// `text` without the decoder's `sel_hi(...)`, `sel_lo(...)` and `sel_hi_lo(...)` wrappers.
fn unwrapped(text: &str) -> String {
    let mut out = text.to_owned();
    for wrapper in ["sel_hi_lo(", "sel_hi(", "sel_lo("] {
        while let Some(at) = out.find(wrapper) {
            let close = out[at..].find(')').map_or(out.len(), |c| at + c);
            out = format!("{}{}{}", &out[..at], &out[at + wrapper.len()..close], &out[(close + 1).min(out.len())..]);
        }
    }
    out
}

fn bits(mask: u8, count: usize) -> String {
    (0..count).map(|i| (mask >> i & 1).to_string()).collect::<Vec<_>>().join(",")
}

/// A VOP3P instruction as LLVM writes it, from the decoder's fields.
fn packed(name: &str, v: &gfx10::Valu) -> String {
    let mix = name.starts_with("v_fma_mix");
    let n = v.src.len();
    let source = |i: usize| {
        let s = v.src[i].to_string();
        let s = if mix && v.neg_hi >> i & 1 != 0 { format!("|{s}|") } else { s };
        if mix && v.neg >> i & 1 != 0 { format!("-{s}") } else { s }
    };
    let operands: Vec<String> = v.dst.iter().map(ToString::to_string).chain((0..n).map(source)).collect();
    let mut out = format!("{name} {}", operands.join(", "));
    let all = [("op_sel", v.opsel), ("op_sel_hi", v.opsel_hi), ("neg_lo", v.neg), ("neg_hi", v.neg_hi)];
    for (key, mask) in &all[..if mix { 2 } else { 4 }] {
        let _ = write!(out, " {key}:[{}]", bits(*mask, n));
    }
    if v.clamp {
        out.push_str(" clamp");
    }
    out
}

/// The verdict on a sample from the decoder's text and LLVM's (`Err` where one has none).
pub(super) fn judge(viper: Result<&str, &str>, llvm: Result<&str, &str>) -> Verdict {
    let (v, l) = match (viper, llvm) {
        (Err(_), Err(_)) => return Verdict::Neither,
        (Err(_), Ok(_)) => return Verdict::ViperCannot,
        (Ok(_), Err(_)) => return Verdict::LlvmCannot,
        (Ok(v), Ok(l)) => (canonical(v), canonical(l)),
    };
    if v.0 != l.0 {
        Verdict::Name
    } else if v.1.len() != l.1.len() || v.1.iter().zip(&l.1).any(|(a, b)| !same(a, b)) {
        Verdict::Operands
    } else {
        Verdict::Agree
    }
}

/// What `llvm-mc` prints for `words` as one instruction, or why it does not.
fn llvm_mc(tool: &str, words: &[u32]) -> Result<String, String> {
    let bytes: Vec<String> = words.iter().flat_map(|w| w.to_le_bytes()).map(|b| format!("0x{b:02x}")).collect();
    let mut child = Command::new(tool)
        .args(["-triple=amdgcn", "-mcpu=gfx1030", "-disassemble", "-show-encoding"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{tool}: {e}"));
    std::io::Write::write_all(child.stdin.as_mut().expect("stdin"), bytes.join(",").as_bytes()).expect("llvm-mc input");
    let out = child.wait_with_output().expect("llvm-mc runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let lines: Vec<&str> = (stdout.lines())
        .map(|l| l.split(" ; ").next().unwrap_or("").split(';').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty() && !l.starts_with('.'))
        .collect();
    let stderr = String::from_utf8_lossy(&out.stderr);
    match lines[..] {
        [one] if !stderr.contains("invalid instruction") => Ok(one.to_owned()),
        [] => Err("invalid instruction encoding".into()),
        _ => Err(format!("another length: {}", lines.join(" | "))),
    }
}

/// A known difference: keys `<encoding>:<opcode>` (or a whole key), the verdict, and why.
struct Known {
    keys: Vec<String>,
    verdict: String,
}

fn known() -> Vec<Known> {
    let doc: toml::Table = KNOWN.parse().expect("llvm_known.toml parses");
    let list = doc.get("known").and_then(toml::Value::as_array).cloned().unwrap_or_default();
    (list.iter().filter_map(toml::Value::as_table))
        .map(|t| Known {
            keys: (t.get("keys").and_then(toml::Value::as_array).into_iter().flatten()).filter_map(|k| k.as_str().map(str::to_owned)).collect(),
            verdict: text(t, "verdict").to_owned(),
        })
        .collect()
}

fn explained(known: &[Known], key: &str, verdict: &Verdict) -> bool {
    known.iter().any(|k| k.verdict == verdict.tag() && k.keys.iter().any(|p| key == p || key.starts_with(&format!("{p}:"))))
}

/// One line of the report.
struct Row {
    key: String,
    verdict: Verdict,
    viper: String,
    llvm: String,
}

fn rows(samples: &[Sample], tool: &str) -> Vec<Row> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = samples.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (samples.chunks(chunk))
            .map(|part| {
                scope.spawn(move || {
                    (part.iter())
                        .map(|s| {
                            let (v, l) = (viper(&s.words), llvm_mc(tool, &s.words));
                            let verdict = judge(v.as_deref().map_err(|e| *e), l.as_deref().map_err(String::as_str));
                            let show = |r: Result<String, String>| r.unwrap_or_else(|e| format!("({e})"));
                            Row { key: s.key.clone(), verdict, viper: show(v.map_err(str::to_owned)), llvm: show(l) }
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("a worker")).collect()
    })
}

fn hex_words(words: &[u32]) -> String {
    words.iter().map(|w| format!("{w:08x}")).collect::<Vec<_>>().join(" ")
}

/// The report: a count per verdict, then every sample that is not an agreement, marked
/// `NEW` where `llvm_known.toml` does not explain it.
fn report(samples: &[Sample], rows: &[Row], known: &[Known]) -> (String, usize) {
    let words: BTreeMap<&str, &[u32]> = samples.iter().map(|s| (s.key.as_str(), s.words.as_slice())).collect();
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut body, mut new) = (String::new(), 0);
    for r in rows {
        *counts.entry(r.verdict.tag()).or_default() += 1;
        if r.verdict == Verdict::Agree {
            continue;
        }
        let fresh = !explained(known, &r.key, &r.verdict);
        new += usize::from(fresh);
        let mark = if fresh { "NEW  " } else { "known" };
        let _ = writeln!(body, "{mark} {:12} {:24} [{}]\n      viper: {}\n      llvm:  {}", r.verdict.tag(), r.key, hex_words(words[r.key.as_str()]), r.viper, r.llvm);
    }
    let mut head = format!("Decoder against llvm-mc -mcpu=gfx1030: {} samples\n", rows.len());
    for (tag, n) in counts {
        let _ = writeln!(head, "  {tag}: {n}");
    }
    let _ = writeln!(head, "  differences not in llvm_known.toml: {new}\n");
    (head + &body, new)
}

fn report_path(name: &str) -> PathBuf {
    std::env::var_os("VIPER_ORACLE_REPORT").map_or_else(|| std::env::temp_dir().join(name), PathBuf::from)
}

#[test]
fn the_corpus_covers_every_opcode_of_the_decoder_and_of_the_xml() {
    let samples = corpus();
    let keys: BTreeSet<String> = samples.iter().map(|s| s.key.rsplit_once(':').expect("a key").0.to_owned()).collect();
    for (encoding, opcode, name) in decoder_names() {
        assert!(keys.contains(&format!("{}:{opcode:03x}", label(encoding))), "{name}");
    }
    for ((name, opcode), shape) in xml() {
        assert!(keys.contains(&format!("{name}:{opcode:03x}")), "{}", shape.name);
    }
    assert!(xml().len() > 1400, "{} XML opcodes", xml().len());
    let unique: BTreeSet<&str> = samples.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(unique.len(), samples.len(), "a key twice");
}

/// The decoder's names against AMD's XML for every (encoding, opcode) of either, as
/// `(key, verdict, decoder's name, XML's name)`: `llvm-cannot` where the XML lacks the opcode
/// (LLVM follows the XML on GFX10.3, `references-isa.md` 2.1), `viper-cannot` where the
/// decoder does.
fn against_the_xml() -> Vec<(String, Verdict, String, String)> {
    let names: BTreeMap<(&str, u16), &str> = decoder_names().into_iter().map(|(e, op, n)| ((label(e), op), n)).collect();
    let xml = xml();
    let keys: BTreeSet<(&str, u16)> = names.keys().chain(xml.keys()).copied().collect();
    (keys.into_iter())
        .map(|k| {
            let (v, x) = (names.get(&k).copied(), xml.get(&k).map(|s| s.name.as_str()));
            let verdict = match (v, x) {
                (Some(v), Some(x)) if v == x => Verdict::Agree,
                (Some(_), Some(_)) => Verdict::Name,
                (Some(_), None) => Verdict::LlvmCannot,
                _ => Verdict::ViperCannot,
            };
            (format!("{}:{:03x}:xml", k.0, k.1), verdict, v.unwrap_or("-").to_owned(), x.unwrap_or("-").to_owned())
        })
        .collect()
}

/// Every difference between the decoder's names and the XML's is one `llvm_known.toml`
/// explains: the XML is the document LLVM's gfx1030 tables agree with, so these are the
/// differences `llvm-mc` is expected to show.
#[test]
fn the_decoder_names_what_the_xml_names_but_the_known_differences() {
    let known = known();
    let fresh: Vec<String> = (against_the_xml().into_iter())
        .filter(|(key, verdict, ..)| *verdict != Verdict::Agree && !explained(&known, key, verdict))
        .map(|(key, verdict, v, x)| format!("{key} {} decoder {v} xml {x}", verdict.tag()))
        .collect();
    assert!(fresh.is_empty(), "{} differences not in llvm_known.toml:\n{}", fresh.len(), fresh.join("\n"));
}

#[test]
fn every_plain_sample_decodes_to_its_own_length_or_says_why() {
    let decoded = corpus().iter().filter(|s| viper(&s.words).is_ok()).count();
    assert!(decoded > 2000, "{decoded} samples decode");
}

#[test]
fn the_judge_reads_both_spellings() {
    let cases = [
        ("v_add_f32 v4, v8, v12", "v_add_f32_e32 v4, v8, v12", Verdict::Agree),
        ("v_add_f32 v4, -v8, abs(v12) mul:2 clamp", "v_add_f32_e64 v4, -v8, |v12| clamp mul:2", Verdict::Agree),
        ("v_add_f32 v4, -v8, abs(v12) mul:2", "v_add_f32_e64 v4, -v8, |v12| clamp mul:2", Verdict::Operands),
        ("v_add_f32 v4, -v8, abs(v12)", "v_add_f32_e64 v4, -v8, |v12|", Verdict::Agree),
        ("v_mov_b32 v4, lit(0x12345678)", "v_mov_b32_e32 v4, 0x12345678", Verdict::Agree),
        ("v_mac_legacy_f32 v4, v8, v12", "v_fmac_legacy_f32_e32 v4, v8, v12", Verdict::Name),
        ("global_load_dword v4, v[8:9], null inst_offset:16", "global_load_dword v4, v[8:9], off offset:16", Verdict::Agree),
        ("s_branch label_0004", "s_branch 0", Verdict::Agree),
        ("s_nop 0x0000", "s_nop 0", Verdict::Agree),
        ("s_getreg_b32 s0, hwreg(17, 7, 25)", "s_getreg_b32 s0, hwreg(HW_REG_TBA_HI, 7, 25)", Verdict::Agree),
        ("v_add_nc_i16 v5, v1, lit(0xffffcdab)", "v_add_nc_i16 v5, v1, 0xcdab", Verdict::Agree),
        ("v_pk_add_f16 v1, v2, v3 neg_lo:[0,0,1]", "v_pk_add_f16 v1, v2, v3", Verdict::Operands),
        ("v_add_f32 v4, v8, v12 dst_sel:WORD_0", "v_add_f32_sdwa v4, v8, v12 dst_sel:WORD_0 dst_unused:UNUSED_PAD src0_sel:DWORD src1_sel:DWORD", Verdict::Agree),
    ];
    for (v, l, want) in cases {
        assert_eq!(judge(Ok(v), Ok(l)), want, "{v} | {l}");
    }
    assert_eq!(viper(&[0x7C24_1908]).as_deref(), Ok("v_cmpx_eq_f32 v8, v12"));
    assert_eq!(judge(Err("no name"), Ok("v_dot2_f32_f16 v4, v8, v12, v16")), Verdict::ViperCannot);
    assert_eq!(judge(Ok("v_mac_f32 v4, v8, v12"), Err("invalid")), Verdict::LlvmCannot);
}

/// Decoder bugs `llvm-mc` found, kept as found with the words and LLVM 18's reading
/// (`difftest/mod.rs`'s rule): they pass once the decoder is fixed, and the entry of
/// `llvm_known.toml` goes then.
fn agrees_with_llvm(words: &[u32], llvm: &str) {
    let ours = viper(words);
    assert_eq!(judge(ours.as_deref().map_err(|e| *e), Ok(llvm)), Verdict::Agree, "decoder: {ours:?}, llvm-mc 18: {llvm}");
}

#[test]
#[ignore = "known: the decoder counts the derivatives of image_sample_*_g16 as one dword each; _g16 packs them two by two (oracles.yml run archived, MIMG:0a2 and MIMG:0e8)"]
fn image_sample_g16_derivatives_are_packed() {
    agrees_with_llvm(&[0xF088_0109, 0x0062_0408], "image_sample_d_g16 v4, v[8:11], s[8:15], s[12:15] dmask:0x1 dim:SQ_RSRC_IMG_2D");
    agrees_with_llvm(&[0xF1A0_0109, 0x0062_0408], "image_sample_cd_g16 v4, v[8:11], s[8:15], s[12:15] dmask:0x1 dim:SQ_RSRC_IMG_2D");
}

#[test]
#[ignore = "known: the decoder takes a VOP3 interpolation's attribute field 0xFF (attr63.w) for a literal and reads a third dword (oracles.yml run archived, VOP3:200)"]
fn a_vop3_interpolation_from_attr63_w_has_no_literal() {
    agrees_with_llvm(&[0xD600_0004, 0x0002_18FF], "v_interp_p1_f32_e64 v4, v12, attr63.w");
}

#[test]
fn every_known_difference_says_why() {
    let doc: toml::Table = KNOWN.parse().expect("llvm_known.toml parses");
    let tags = ["name", "operands", "viper-cannot", "llvm-cannot", "neither"];
    for k in doc.get("known").and_then(toml::Value::as_array).into_iter().flatten() {
        let t = k.as_table().expect("a table");
        assert!(tags.contains(&text(t, "verdict")), "{t:?}");
        assert!(!text(t, "why").is_empty(), "{t:?}");
        assert!(t.get("keys").and_then(toml::Value::as_array).is_some_and(|k| !k.is_empty()), "{t:?}");
    }
}

/// The corpus through `llvm-mc` (`LLVM_MC`, default `llvm-mc-18`): writes the report to
/// `VIPER_ORACLE_REPORT` and fails on a difference `llvm_known.toml` does not explain.
#[test]
#[ignore = "needs llvm-mc (CI Linux: .github/workflows/oracles.yml)"]
fn llvm_mc_agrees_with_the_decoder() {
    let tool = std::env::var("LLVM_MC").unwrap_or_else(|_| "llvm-mc-18".into());
    let samples = corpus();
    let rows = rows(&samples, &tool);
    let (text, new) = report(&samples, &rows, &known());
    let path = report_path("llvm-mc-report.txt");
    std::fs::write(&path, &text).expect("the report");
    println!("{}", text.lines().take(12).collect::<Vec<_>>().join("\n"));
    assert_eq!(new, 0, "{new} differences not in llvm_known.toml, see {}", path.display());
}

/// The corpus as `llvm-mc -disassemble` input, one sample a line with its key and the
/// decoder's reading as a comment, to `VIPER_ORACLE_REPORT` (by hand, or for triage).
#[test]
#[ignore = "writes a file"]
fn dump_the_corpus() {
    let mut out = String::new();
    for s in corpus() {
        let bytes: Vec<String> = s.words.iter().flat_map(|w| w.to_le_bytes()).map(|b| format!("0x{b:02x}")).collect();
        let reading = viper(&s.words).unwrap_or_else(|e| format!("({e})"));
        let _ = writeln!(out, "{} # {} {}", bytes.join(","), s.key, reading);
    }
    std::fs::write(report_path("corpus.txt"), out).expect("the corpus");
}

/// One vector of LLVM's disassembler tests: the bytes and the first check line's text.
fn llvm_vectors(path: &Path) -> Vec<(Vec<u32>, String)> {
    let body = std::fs::read_to_string(path).unwrap_or_default();
    let mut out = Vec::new();
    let mut lines = body.lines().peekable();
    while let Some(line) = lines.next() {
        let bytes: Option<Vec<u8>> = line.trim().starts_with("0x").then(|| line.split(',').filter_map(|b| u8::from_str_radix(b.trim().trim_start_matches("0x"), 16).ok()).collect());
        let Some(bytes) = bytes.filter(|b| b.len() % 4 == 0 && !b.is_empty()) else { continue };
        while let Some(check) = lines.peek().map(|l| l.trim()) {
            if !check.starts_with('#') && !check.starts_with("//") {
                break;
            }
            lines.next();
            let Some((prefix, text)) = check.trim_start_matches(['#', '/', ' ']).split_once(": ") else { continue };
            if prefix.starts_with("W64") || !(prefix.starts_with("GFX10") || prefix.starts_with("W32")) || text.contains("warning:") {
                continue;
            }
            let words = bytes.chunks(4).map(|c| u32::from_le_bytes(c.try_into().expect("4 bytes"))).collect();
            out.push((words, text.split(" ; ").next().unwrap_or(text).trim().to_owned()));
            break;
        }
    }
    out
}

/// The judge on LLVM's own disassembler tests for GFX10 (`LLVM_DISASM_TESTS`, a copy of
/// llvm/test/MC/Disassembler/AMDGPU): what calibrated [`canonical`] on the Mac. Prints a count
/// per verdict and the first differences of each kind; fails on none.
#[test]
#[ignore = "needs a copy of LLVM's disassembler tests (LLVM_DISASM_TESTS)"]
fn llvm_tests_agree_with_the_decoder() {
    let dir = PathBuf::from(std::env::var("LLVM_DISASM_TESTS").expect("LLVM_DISASM_TESTS"));
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).expect("the folder").map(|e| e.expect("an entry").path()).collect();
    files.retain(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("gfx10")));
    files.sort();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut shown: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in &files {
        for (words, expected) in llvm_vectors(file) {
            let verdict = judge(viper(&words).as_deref().map_err(|e| *e), Ok(&expected));
            let tag = format!("{}/{}", file.file_name().expect("a name").to_string_lossy(), verdict.tag());
            *counts.entry(verdict.tag().to_owned()).or_default() += 1;
            let examples = shown.entry(tag).or_default();
            if verdict != Verdict::Agree && examples.len() < 6 {
                examples.push(format!("{} | viper: {} | llvm: {}", hex_words(&words), viper(&words).unwrap_or_else(|e| e.to_owned()), expected));
            }
        }
    }
    let mut out = format!("{counts:?}\n");
    for (tag, examples) in shown.iter().filter(|(_, e)| !e.is_empty()) {
        let _ = writeln!(out, "{tag}:\n  {}", examples.join("\n  "));
    }
    std::fs::write(report_path("llvm-tests-report.txt"), &out).expect("the report");
    println!("{out}");
}
