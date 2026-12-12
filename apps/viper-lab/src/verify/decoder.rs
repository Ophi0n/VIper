//! larp-shader's decoder held against the specification: each form's machine words,
//! written from the specification's own field layout, decoded by `gfx10::decode`, and
//! every field the decoder exposes read back.

use larp_shader::gfx10::{self, Dpp, Encoding, Fields, Instruction, Operand, Valu};
use serde::Serialize;

use super::bits;
use super::forms::{Extension, Form, FormDef};
use super::spec::{EncodingDef, OperandDef};

/// What an operand's field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Vgpr,
    Scalar,
    /// A field that must name VCC or EXEC (`OPR_VCC`, `OPR_EXEC`): its code.
    Fixed(u32),
    Label,
    Immediate,
    Attribute,
    Parameter,
    Target,
}

pub const VCC: u32 = 106;
pub const EXEC: u32 = 126;
pub const NULL: u32 = 125;

pub fn slot(kind: &str) -> Option<Slot> {
    Some(match kind {
        "OPR_VGPR" | "OPR_SRC" | "OPR_SRC_NOLDS" | "OPR_SRC_SIMPLE" | "OPR_SRC_VGPR"
        | "OPR_VGPR_OR_LDS" => Slot::Vgpr,
        "OPR_VCC" => Slot::Fixed(VCC),
        "OPR_EXEC" => Slot::Fixed(EXEC),
        "OPR_LABEL" => Slot::Label,
        "OPR_ATTR" => Slot::Attribute,
        "OPR_PARAM" => Slot::Parameter,
        "OPR_TGT" => Slot::Target,
        "OPR_SIMM16" | "OPR_SIMM32" | "OPR_WAITCNT" | "OPR_HWREG" | "OPR_SENDMSG"
        | "OPR_CLAUSE" | "OPR_WAITCNT_DEPCTR" | "OPR_VERSION" => Slot::Immediate,
        k if k.starts_with("OPR_S") => Slot::Scalar,
        _ => return None,
    })
}

/// The operands written in a field of the machine word.
pub fn encoded(operands: &[OperandDef]) -> impl Iterator<Item = (&str, &OperandDef)> {
    operands
        .iter()
        .filter(|o| o.binary && !o.implicit)
        .filter_map(|o| {
            o.field
                .as_deref()
                .filter(|f| *f != "LITERAL")
                .map(|f| (f, o))
        })
}

/// The value of a register field: a 9-bit source names a VGPR from 256 on; SBASE counts
/// register pairs, SRSRC and SSAMP quads.
pub fn register_field(field: &str, width: u32, slot: Slot, reg: u32) -> u32 {
    match (slot, field, width) {
        (Slot::Vgpr, _, 9) => 256 + reg,
        (_, "SBASE", _) => reg >> 1,
        (_, "SRSRC" | "SSAMP", _) => reg >> 2,
        _ => reg,
    }
}

/// Fields no decoder output holds: the encoding's identity, the literal (checked apart),
/// the NSA and segment selectors (the encoding), the SDWA source kinds and the compare
/// destination switch (folded into the operands), `DA` (GFX9's, not read on GFX10).
fn unexposed(field: &str) -> bool {
    matches!(
        field,
        "ENCODING" | "OP" | "LITERAL" | "NSA" | "SEG" | "S0" | "S1" | "SD" | "DA"
    ) || field.starts_with("VADDR") && field.len() == 6
}

/// The fields that name an operand: left alone where the instruction has no such operand.
fn operand_field(field: &str) -> bool {
    matches!(
        field,
        "SRC0"
            | "SRC1"
            | "SRC2"
            | "VSRC"
            | "VSRC0"
            | "VSRC1"
            | "VSRC2"
            | "VSRC3"
            | "VDST"
            | "SDST"
            | "SSRC0"
            | "SSRC1"
            | "SIMM16"
            | "ADDR"
            | "DATA"
            | "DATA0"
            | "DATA1"
            | "VDATA"
            | "VADDR"
            | "SRSRC"
            | "SSAMP"
            | "SBASE"
            | "SDATA"
            | "SOFFSET"
            | "SADDR"
            | "ATTR"
            | "ATTRCHAN"
            | "TGT"
    )
}

/// The words of `enc` with `opcode` and `values` in their fields, the rest zero.
pub fn encode(enc: &EncodingDef, opcode: u32, values: &[(&str, u32)]) -> Vec<u32> {
    let mut words = bits::words_of_hex(&enc.identifier);
    words.resize((enc.bits / 32) as usize, 0);
    let mut set = |name: &str, value: u32| {
        if let Some(f) = enc.field(name) {
            bits::set_field(&mut words, f, value);
        }
    };
    set("OP", opcode);
    for &(name, value) in values {
        set(name, value);
    }
    words
}

/// The one instruction `words` decode to, followed by `s_endpgm`.
pub fn decode(words: &[u32]) -> Result<Instruction, String> {
    let mut all = words.to_vec();
    all.push(0xBF81_0000);
    let bytes: Vec<u8> = all.iter().flat_map(|w| w.to_le_bytes()).collect();
    let code = gfx10::decode(&bytes).map_err(|e| e.to_string())?;
    code.into_iter()
        .find(|i| i.offset == 0)
        .ok_or_else(|| "nothing at offset 0".to_owned())
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldDiff {
    pub field: String,
    pub spec: u32,
    pub decoder: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Decoded {
    /// `agrees`, or the first of `problems`.
    pub status: String,
    pub problems: Vec<String>,
    pub decoder_name: Option<String>,
    /// The sample's words, in hexadecimal.
    pub words: Vec<String>,
    /// Dwords by the specification and by the decoder.
    pub dwords: [usize; 2],
    pub fields_checked: usize,
    pub fields_differ: Vec<FieldDiff>,
    pub fields_unchecked: Vec<String>,
}

impl Decoded {
    pub fn agrees(&self) -> bool {
        self.problems.is_empty()
    }
}

/// The sample values of the operand fields of `f`'s base encoding, and the fields every
/// sample needs set: the extension's source-0 code, the SDWA compare destination switch,
/// EXP's channel enables, GLC for an atomic that returns, no SGPR base for a scratch
/// access through a VGPR.
pub fn sample(f: &FormDef) -> Vec<(String, u32)> {
    let enc = f.base_encoding;
    let (mut vgprs, mut scalars) = (0, 0);
    let mut values = Vec::new();
    for (field, o) in encoded(&f.base.operands) {
        let Some(slot) = slot(&o.kind) else { continue };
        let Some(width) = enc.field(field).map(bits::width) else {
            continue;
        };
        let value = match slot {
            Slot::Vgpr => {
                vgprs += 1;
                register_field(field, width, slot, 0x10 + 0x10 * vgprs)
            }
            Slot::Scalar if f.form == Form::Scratch && field == "SADDR" => NULL,
            Slot::Scalar => {
                scalars += 1;
                register_field(field, width, slot, 0x18 + 0x08 * scalars)
            }
            Slot::Fixed(code) => code,
            Slot::Label => 0,
            Slot::Attribute if field == "ATTRCHAN" => 2,
            Slot::Attribute => 0x15,
            Slot::Parameter => 2,
            Slot::Immediate | Slot::Target => pattern(width),
        };
        values.push((field.to_owned(), value));
    }
    let returns = f
        .base
        .operands
        .iter()
        .any(|o| o.output && o.field.as_deref() == Some("VDST"));
    let fixed = [
        ("SRC0", f.form.extension().map(Extension::src0)),
        ("SD", enc.field("SD").map(|_| 1)),
        ("EN", (f.form == Form::Exp).then_some(0xF)),
        (
            "GLC",
            (returns && f.name().contains("_atomic_")).then_some(1),
        ),
    ];
    values.extend(
        fixed
            .into_iter()
            .filter_map(|(k, v)| Some((k.to_owned(), v?))),
    );
    values
}

/// Alternate bits from bit 0, so that the top bit of an even width is clear.
fn pattern(width: u32) -> u32 {
    0x5555_5555 & u32::MAX.checked_shr(32 - width).unwrap_or(0)
}

fn pairs(values: &[(String, u32)]) -> Vec<(&str, u32)> {
    values.iter().map(|(k, v)| (k.as_str(), *v)).collect()
}

/// `f` decoded by larp-shader and held against the specification.
pub fn check(f: &FormDef) -> Decoded {
    let enc = f.base_encoding;
    let values = sample(f);
    let words = encode(enc, f.opcode, &pairs(&values));
    let mut d = Decoded {
        status: String::new(),
        problems: Vec::new(),
        decoder_name: None,
        words: words.iter().map(|w| format!("{w:#010x}")).collect(),
        dwords: [words.len(), 0],
        fields_checked: 0,
        fields_differ: Vec::new(),
        fields_unchecked: Vec::new(),
    };
    match decode(&words) {
        Err(why) => d.problems.push(format!("error: {why}")),
        Ok(inst) => identity(f, &inst, &mut d),
    }
    if d.agrees() || d.decoder_name.is_some() {
        operand_fields(f, &values, &mut d);
        modifier_fields(f, &values, &mut d);
        phantom_fields(f, &values, &mut d);
        literal(f, &values, &mut d);
    }
    if !d.fields_differ.is_empty() {
        d.problems.push("fields_differ".to_owned());
    }
    d.status = d
        .problems
        .first()
        .map_or("agrees", |p| p.split(':').next().unwrap_or(p))
        .to_owned();
    d
}

fn identity(f: &FormDef, inst: &Instruction, d: &mut Decoded) {
    d.dwords[1] = inst.words.len();
    d.decoder_name = inst.name().map(str::to_owned);
    let want = f.form.encoding();
    if inst.encoding != want {
        d.problems.push(format!(
            "encoding_differs: {:?} where the specification has {want:?}",
            inst.encoding
        ));
        return;
    }
    if u32::from(inst.opcode) != f.opcode {
        d.problems.push(format!(
            "opcode_differs: {} where the specification has {}",
            inst.opcode, f.opcode
        ));
    }
    match inst.name() {
        None => d
            .problems
            .push("no_name: the decoder has no name for the opcode".to_owned()),
        Some(n) if n != f.name() => d
            .problems
            .push(format!("name_differs: the decoder says {n}")),
        Some(_) => {}
    }
    if d.dwords[0] != d.dwords[1] {
        d.problems.push(format!(
            "length_differs: {} dwords where the specification has {}",
            d.dwords[1], d.dwords[0]
        ));
    }
    let extended = match inst.fields(false) {
        Fields::Valu(v) => v.sdwa.is_some() || v.dpp.is_some(),
        _ => false,
    };
    if extended != f.form.extension().is_some() {
        d.problems.push(format!(
            "extension_differs: the decoder reads {} SDWA or DPP",
            if extended { "an" } else { "no" }
        ));
    }
}

fn operand_fields(f: &FormDef, values: &[(String, u32)], d: &mut Decoded) {
    let words = encode(f.base_encoding, f.opcode, &pairs(values));
    let Ok(inst) = decode(&words) else { return };
    let fields = inst.fields(false);
    for (field, value) in values {
        if unexposed(field)
            || f.form.extension().is_some() && field == "SRC0"
            || f.form == Form::Exp && field == "EN"
        {
            continue;
        }
        compare(f, &fields, &inst, field, *value, d);
    }
}

/// The SDWA fields the decoder reads where the specification's encoding has none (the
/// carry forms keep SDST and SD there): each should read as its neutral value.
fn phantom_fields(f: &FormDef, values: &[(String, u32)], d: &mut Decoded) {
    if f.form.extension() != Some(Extension::Sdwa) {
        return;
    }
    let Ok(inst) = decode(&encode(f.base_encoding, f.opcode, &pairs(values))) else {
        return;
    };
    let Fields::Valu(v) = inst.fields(false) else {
        return;
    };
    let Some(s) = v.sdwa else { return };
    let read = [
        ("DST_SEL", s.dst_sel, 6),
        ("DST_UNUSED", s.dst_unused, 0),
        ("CLAMP", v.clamp.into(), 0),
        ("OMOD", v.omod, 0),
    ];
    let phantoms: Vec<String> = read
        .iter()
        .filter(|(field, got, neutral)| f.base_encoding.field(field).is_none() && got != neutral)
        .map(|(field, got, _)| format!("{field}={got}"))
        .collect();
    if !phantoms.is_empty() {
        d.problems.push(format!("phantom_fields: the decoder reads {} from bits the specification gives to other fields", phantoms.join(", ")));
    }
}

fn modifier_fields(f: &FormDef, values: &[(String, u32)], d: &mut Decoded) {
    if f.base.operands.iter().all(|o| o.implicit) {
        return;
    }
    let enc = f.base_encoding;
    let named: Vec<&str> = values.iter().map(|(k, _)| k.as_str()).collect();
    for field in enc
        .fields
        .iter()
        .filter(|x| !named.contains(&x.name.as_str()))
    {
        if unexposed(&field.name) || operand_field(&field.name) {
            continue;
        }
        let value = pattern(bits::width(field));
        let mut set = pairs(values);
        set.push((field.name.as_str(), value));
        let words = encode(enc, f.opcode, &set);
        let Ok(inst) = decode(&words) else {
            d.fields_differ.push(FieldDiff {
                field: field.name.clone(),
                spec: value,
                decoder: None,
            });
            continue;
        };
        compare(f, &inst.fields(false), &inst, &field.name, value, d);
    }
}

fn compare(
    f: &FormDef,
    fields: &Fields,
    inst: &Instruction,
    field: &str,
    value: u32,
    d: &mut Decoded,
) {
    let Some(width) = f.base_encoding.field(field).map(bits::width) else {
        return;
    };
    match observe(f.form, fields, inst, field) {
        Observed::Not => d.fields_unchecked.push(field.to_owned()),
        Observed::Value(got) => {
            d.fields_checked += 1;
            let mask = u32::MAX.checked_shr(32 - width).unwrap_or(0);
            if got & mask != value & mask {
                d.fields_differ.push(FieldDiff {
                    field: field.to_owned(),
                    spec: value,
                    decoder: Some(got & mask),
                });
            }
        }
        Observed::Missing => d.fields_differ.push(FieldDiff {
            field: field.to_owned(),
            spec: value,
            decoder: None,
        }),
    }
}

const LITERAL: u32 = 0x3F80_0001;

/// The literal form: the source the literal takes the place of (where the specification
/// lists it among the operands of its first condition) set to 255 and the literal after
/// the word; or, for an instruction with no other form, the literal it carries.
fn literal(f: &FormDef, values: &[(String, u32)], d: &mut Decoded) {
    let (enc, operands) = match f.literal() {
        Some((e, enc)) => (enc, Some(&e.operands)),
        None if f.base_encoding.field("LITERAL").is_some() => (f.base_encoding, None),
        None => return,
    };
    let mut set = pairs(values);
    set.push(("LITERAL", LITERAL));
    if let Some(operands) = operands {
        let at = operands
            .iter()
            .position(|o| o.field.as_deref() == Some("LITERAL"));
        let replaced = at
            .and_then(|i| f.base.operands.get(i))
            .and_then(|o| o.field.as_deref());
        let Some(field) = replaced else { return };
        set.push((field, 255));
    }
    let words = encode(enc, f.opcode, &set);
    let carried = match decode(&words) {
        Err(why) => Err(why),
        Ok(inst) if inst.words.len() != words.len() => Err(format!(
            "{} dwords where the specification has {}",
            inst.words.len(),
            words.len()
        )),
        Ok(inst) => match inst.fields(false) {
            Fields::Valu(Valu { src, .. }) | Fields::Sop { src, .. }
                if src.contains(&Operand::Literal(LITERAL)) =>
            {
                Ok(())
            }
            _ => Err("the literal is not among the decoded sources".to_owned()),
        },
    };
    if let Err(why) = carried {
        d.problems.push(format!("literal_differs: {why}"));
    }
}

enum Observed {
    Value(u32),
    /// The decoder exposes no value for the field.
    Not,
    /// The decoder should hold the operand and has none.
    Missing,
}

fn code(op: &Operand) -> u32 {
    match *op {
        Operand::Scalar { code, .. } => code.into(),
        Operand::Vector { reg, .. } => 256 + u32::from(reg),
        Operand::Const(c) => c.into(),
        Operand::Literal(_) => 255,
        Operand::Attr { index, chan, high } => {
            u32::from(index) | u32::from(chan) << 6 | u32::from(high) << 8
        }
    }
}

/// An 8-bit register field: a VGPR by its number, a scalar by its code.
fn reg(op: &Operand) -> u32 {
    match *op {
        Operand::Vector { reg, .. } => reg.into(),
        _ => code(op),
    }
}

fn of(op: Option<&Operand>, read: fn(&Operand) -> u32) -> Observed {
    op.map_or(Observed::Missing, |o| Observed::Value(read(o)))
}

fn flag(b: bool) -> Observed {
    Observed::Value(b.into())
}

fn value(v: impl Into<u32>) -> Observed {
    Observed::Value(v.into())
}

fn observe(form: Form, fields: &Fields, inst: &Instruction, field: &str) -> Observed {
    let name = inst.name().unwrap_or("");
    match fields {
        Fields::Valu(v) => valu(form, v, name, field),
        Fields::Sop { dst, src, imm } => match field {
            "SDST" if dst.is_some() => of(dst.as_ref(), code),
            "SDST" => of(src.first(), code),
            "SSRC0" => of(src.first(), code),
            "SSRC1" => of(src.get(1), code),
            "SIMM16" => imm.map_or(Observed::Missing, value),
            _ => Observed::Not,
        },
        Fields::Sopp { imm } => match field {
            "SIMM16" => value(*imm),
            _ => Observed::Not,
        },
        Fields::Smem {
            data,
            base,
            offset,
            soffset,
            cache,
        } => match field {
            "SDATA" => of(data.as_ref(), code),
            "SBASE" => value(code(base) >> 1),
            "OFFSET" => value(*offset as u32),
            "SOFFSET" => value(code(soffset)),
            "GLC" => flag(cache.glc),
            "DLC" => flag(cache.dlc),
            _ => Observed::Not,
        },
        Fields::Vintrp { dst, src, attr } => match (field, attr) {
            ("VDST", _) => value(reg(dst)),
            ("VSRC", _) => value(reg(src)),
            ("ATTR", Operand::Attr { index, .. }) => value(*index),
            ("ATTRCHAN", Operand::Attr { chan, .. }) => value(*chan),
            _ => Observed::Not,
        },
        Fields::Ds {
            dst,
            addr,
            data,
            offset0,
            offset1,
            gds,
        } => match field {
            "VDST" => of(dst.as_ref(), reg),
            "ADDR" => of(addr.as_ref(), reg),
            "DATA0" => of(data.first(), reg),
            "DATA1" => of(data.get(1), reg),
            "OFFSET0" => value(*offset0),
            "OFFSET1" => value(*offset1),
            "GDS" => flag(*gds),
            _ => Observed::Not,
        },
        Fields::Buffer {
            data,
            addr,
            rsrc,
            soffset,
            offset,
            offen,
            idxen,
            format,
            lds,
            tfe,
            cache,
        } => match field {
            "VDATA" => of(data.as_ref(), reg),
            "VADDR" => value(reg(addr)),
            "SRSRC" => value(code(rsrc) >> 2),
            "SOFFSET" => value(code(soffset)),
            "OFFSET" => value(*offset),
            "OFFEN" => flag(*offen),
            "IDXEN" => flag(*idxen),
            "FORMAT" => format.map_or(Observed::Missing, value),
            "LDS" => flag(*lds),
            "TFE" => flag(*tfe),
            "GLC" => flag(cache.glc),
            "SLC" => flag(cache.slc),
            "DLC" => flag(cache.dlc),
            _ => Observed::Not,
        },
        Fields::Image {
            data,
            addr,
            rsrc,
            sampler,
            dmask,
            dim,
            unorm,
            r128,
            a16,
            d16,
            tfe,
            lwe,
            cache,
        } => match field {
            "VDATA" => value(reg(data)),
            "VADDR" => of(addr.first(), reg),
            "SRSRC" => value(code(rsrc) >> 2),
            "SSAMP" => of(sampler.as_ref(), |s| code(s) >> 2),
            "DMASK" => value(*dmask),
            "DIM" => value(*dim),
            "UNORM" => flag(*unorm),
            "R128" => flag(*r128),
            "A16" => flag(*a16),
            "D16" => flag(*d16),
            "TFE" => flag(*tfe),
            "LWE" => flag(*lwe),
            "GLC" => flag(cache.glc),
            "SLC" => flag(cache.slc),
            "DLC" => flag(cache.dlc),
            _ => Observed::Not,
        },
        Fields::Flat {
            dst,
            addr,
            data,
            saddr,
            offset,
            lds,
            cache,
        } => match field {
            "VDST" => of(dst.as_ref(), reg),
            "ADDR" => of(addr.as_ref(), reg),
            "DATA" => of(data.as_ref(), reg),
            "SADDR" => of(saddr.as_ref(), code),
            "OFFSET" => value(*offset as u16 as u32),
            "LDS" => flag(*lds),
            "GLC" => flag(cache.glc),
            "SLC" => flag(cache.slc),
            "DLC" => flag(cache.dlc),
            _ => Observed::Not,
        },
        Fields::Exp {
            target,
            src,
            compr,
            done,
            vm,
        } => match field {
            "TGT" => value(*target),
            "COMPR" => flag(*compr),
            "DONE" => flag(*done),
            "VM" => flag(*vm),
            "VSRC0" => of(src[0].as_ref(), reg),
            "VSRC1" => of(src[1].as_ref(), reg),
            "VSRC2" => of(src[2].as_ref(), reg),
            "VSRC3" => of(src[3].as_ref(), reg),
            _ => Observed::Not,
        },
    }
}

fn valu(form: Form, v: &Valu, name: &str, field: &str) -> Observed {
    let bit = |bits: u8, k: u32| value(bits >> k & 1);
    let mk = name.ends_with("mk_f32") || name.ends_with("mk_f16");
    match (field, v.sdwa, v.dpp) {
        ("VDST", ..) => of(v.dst.as_ref(), reg),
        ("SDST", ..) if form == Form::Vop3b => of(v.carry.as_ref(), code),
        ("SDST", ..) if form == Form::VopcSdwa => of(v.dst.as_ref(), code),
        ("SDST", ..) => of(v.carry.as_ref(), code),
        ("SRC0", ..) => of(v.src.first(), code),
        ("VSRC0", ..) => of(v.src.first(), reg),
        ("VSRC1", ..) => of(v.src.get(if mk { 2 } else { 1 }), reg),
        ("SRC1", ..) => of(v.src.get(1), code),
        ("SRC2", ..) => of(v.src.get(2), code),
        ("ABS", ..) => value(v.abs),
        ("NEG", ..) => value(v.neg),
        ("NEG_HI", ..) => value(v.neg_hi),
        ("OMOD", ..) => value(v.omod),
        ("CLAMP", ..) => flag(v.clamp),
        ("OP_SEL", ..) => value(v.opsel),
        ("OP_SEL_HI", ..) => value(v.opsel_hi & 3),
        ("OP_SEL_HI_2", ..) => value(v.opsel_hi >> 2 & 1),
        ("SRC0_NEG", ..) => bit(v.neg, 0),
        ("SRC1_NEG", ..) => bit(v.neg, 1),
        ("SRC0_ABS", ..) => bit(v.abs, 0),
        ("SRC1_ABS", ..) => bit(v.abs, 1),
        ("DST_SEL", Some(s), _) => value(s.dst_sel),
        ("DST_UNUSED", Some(s), _) => value(s.dst_unused),
        ("SRC0_SEL", Some(s), _) => value(s.src_sel[0]),
        ("SRC1_SEL", Some(s), _) => value(s.src_sel[1]),
        ("SRC0_SEXT", Some(s), _) => bit(s.sext, 0),
        ("SRC1_SEXT", Some(s), _) => bit(s.sext, 1),
        ("DPP_CTRL", _, Some(Dpp::Row { ctrl, .. })) => value(ctrl),
        ("ROW_MASK", _, Some(Dpp::Row { row_mask, .. })) => value(row_mask),
        ("BANK_MASK", _, Some(Dpp::Row { bank_mask, .. })) => value(bank_mask),
        ("BOUND_CTRL", _, Some(Dpp::Row { bound_ctrl, .. })) => flag(bound_ctrl),
        ("FI", _, Some(Dpp::Row { fi, .. })) => flag(fi),
        (lane, _, Some(Dpp::Lanes { sel, .. })) if lane.starts_with("LANE_SEL_") => {
            let k: u32 = lane[9..].parse().unwrap_or(0);
            value(sel >> (3 * k) & 7)
        }
        (_, None, None) if Encoding::Vop3 == form.encoding() || form == Form::Vop3p => {
            Observed::Not
        }
        _ => Observed::Missing,
    }
}
