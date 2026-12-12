//! The forms of an instruction whose behaviour differs: each encoding of the
//! specification, with the literal and NSA encodings folded into the one they extend
//! (the same operation, a constant or an address more), and the SDWA and DPP encodings
//! kept apart (sub-dword selects, lane shuffles).

use anyhow::{Result, bail};
use larp_shader::gfx10::Encoding;

use super::spec::{EncodingDef, InstEncoding, InstructionDef, Spec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Form {
    Sop1,
    Sopc,
    Sopp,
    Sopk,
    Sop2,
    Smem,
    Vop1,
    Vopc,
    Vop2,
    Vintrp,
    Vop3,
    /// VOP3 with a scalar destination in bits 8 to 14 (`VOP3_SDST_ENC`).
    Vop3b,
    Vop3p,
    Ds,
    Mubuf,
    Mtbuf,
    Mimg,
    Exp,
    Flat,
    Global,
    Scratch,
    Vop1Sdwa,
    Vop1Dpp8,
    Vop1Dpp16,
    Vop2Sdwa,
    Vop2Dpp8,
    Vop2Dpp16,
    VopcSdwa,
}

/// The source-0 code that announces an extension dword.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extension {
    Sdwa,
    Dpp16,
    Dpp8,
}

impl Extension {
    pub fn src0(self) -> u32 {
        match self {
            Extension::Sdwa => 0xF9,
            Extension::Dpp16 => 0xFA,
            Extension::Dpp8 => 0xE9,
        }
    }
}

impl Form {
    pub fn id(self) -> &'static str {
        match self {
            Form::Sop1 => "SOP1",
            Form::Sopc => "SOPC",
            Form::Sopp => "SOPP",
            Form::Sopk => "SOPK",
            Form::Sop2 => "SOP2",
            Form::Smem => "SMEM",
            Form::Vop1 => "VOP1",
            Form::Vopc => "VOPC",
            Form::Vop2 => "VOP2",
            Form::Vintrp => "VINTRP",
            Form::Vop3 => "VOP3",
            Form::Vop3b => "VOP3B",
            Form::Vop3p => "VOP3P",
            Form::Ds => "DS",
            Form::Mubuf => "MUBUF",
            Form::Mtbuf => "MTBUF",
            Form::Mimg => "MIMG",
            Form::Exp => "EXP",
            Form::Flat => "FLAT",
            Form::Global => "GLOBAL",
            Form::Scratch => "SCRATCH",
            Form::Vop1Sdwa => "VOP1_SDWA",
            Form::Vop1Dpp8 => "VOP1_DPP8",
            Form::Vop1Dpp16 => "VOP1_DPP16",
            Form::Vop2Sdwa => "VOP2_SDWA",
            Form::Vop2Dpp8 => "VOP2_DPP8",
            Form::Vop2Dpp16 => "VOP2_DPP16",
            Form::VopcSdwa => "VOPC_SDWA",
        }
    }

    /// The encoding larp-shader's decoder gives the form.
    pub fn encoding(self) -> Encoding {
        match self {
            Form::Sop1 => Encoding::Sop1,
            Form::Sopc => Encoding::Sopc,
            Form::Sopp => Encoding::Sopp,
            Form::Sopk => Encoding::Sopk,
            Form::Sop2 => Encoding::Sop2,
            Form::Smem => Encoding::Smem,
            Form::Vop1 | Form::Vop1Sdwa | Form::Vop1Dpp8 | Form::Vop1Dpp16 => Encoding::Vop1,
            Form::Vopc | Form::VopcSdwa => Encoding::Vopc,
            Form::Vop2 | Form::Vop2Sdwa | Form::Vop2Dpp8 | Form::Vop2Dpp16 => Encoding::Vop2,
            Form::Vintrp => Encoding::Vintrp,
            Form::Vop3 | Form::Vop3b => Encoding::Vop3,
            Form::Vop3p => Encoding::Vop3p,
            Form::Ds => Encoding::Ds,
            Form::Mubuf => Encoding::Mubuf,
            Form::Mtbuf => Encoding::Mtbuf,
            Form::Mimg => Encoding::Mimg,
            Form::Exp => Encoding::Exp,
            Form::Flat => Encoding::Flat,
            Form::Global => Encoding::Global,
            Form::Scratch => Encoding::Scratch,
        }
    }

    pub fn extension(self) -> Option<Extension> {
        match self {
            Form::Vop1Sdwa | Form::Vop2Sdwa | Form::VopcSdwa => Some(Extension::Sdwa),
            Form::Vop1Dpp16 | Form::Vop2Dpp16 => Some(Extension::Dpp16),
            Form::Vop1Dpp8 | Form::Vop2Dpp8 => Some(Extension::Dpp8),
            _ => None,
        }
    }

    pub fn is_vector_alu(self) -> bool {
        matches!(
            self.encoding(),
            Encoding::Vop1 | Encoding::Vop2 | Encoding::Vopc | Encoding::Vop3 | Encoding::Vop3p
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Variant {
    Base,
    Literal,
    Nsa,
}

/// Every encoding of the RDNA 2 specification: its form and what it adds.
const ENCODINGS: [(&str, Form, Variant); 42] = [
    ("ENC_SOP1", Form::Sop1, Variant::Base),
    ("SOP1_INST_LITERAL", Form::Sop1, Variant::Literal),
    ("ENC_SOPC", Form::Sopc, Variant::Base),
    ("SOPC_INST_LITERAL", Form::Sopc, Variant::Literal),
    ("ENC_SOPP", Form::Sopp, Variant::Base),
    ("ENC_SOPK", Form::Sopk, Variant::Base),
    ("SOPK_INST_LITERAL", Form::Sopk, Variant::Literal),
    ("ENC_SOP2", Form::Sop2, Variant::Base),
    ("SOP2_INST_LITERAL", Form::Sop2, Variant::Literal),
    ("ENC_SMEM", Form::Smem, Variant::Base),
    ("ENC_VOP1", Form::Vop1, Variant::Base),
    ("VOP1_INST_LITERAL", Form::Vop1, Variant::Literal),
    ("ENC_VOPC", Form::Vopc, Variant::Base),
    ("VOPC_INST_LITERAL", Form::Vopc, Variant::Literal),
    ("ENC_VOP2", Form::Vop2, Variant::Base),
    ("VOP2_INST_LITERAL", Form::Vop2, Variant::Literal),
    ("ENC_VINTRP", Form::Vintrp, Variant::Base),
    ("ENC_VOP3", Form::Vop3, Variant::Base),
    ("VOP3_INST_LITERAL", Form::Vop3, Variant::Literal),
    ("VOP3_SDST_ENC", Form::Vop3b, Variant::Base),
    ("VOP3_SDST_ENC_INST_LITERAL", Form::Vop3b, Variant::Literal),
    ("ENC_VOP3P", Form::Vop3p, Variant::Base),
    ("VOP3P_INST_LITERAL", Form::Vop3p, Variant::Literal),
    ("ENC_DS", Form::Ds, Variant::Base),
    ("ENC_MUBUF", Form::Mubuf, Variant::Base),
    ("ENC_MTBUF", Form::Mtbuf, Variant::Base),
    ("ENC_MIMG", Form::Mimg, Variant::Base),
    ("MIMG_NSA1", Form::Mimg, Variant::Nsa),
    ("MIMG_NSA2", Form::Mimg, Variant::Nsa),
    ("MIMG_NSA3", Form::Mimg, Variant::Nsa),
    ("ENC_EXP", Form::Exp, Variant::Base),
    ("ENC_FLAT", Form::Flat, Variant::Base),
    ("ENC_FLAT_GLBL", Form::Global, Variant::Base),
    ("ENC_FLAT_SCRATCH", Form::Scratch, Variant::Base),
    ("VOP1_VOP_SDWA", Form::Vop1Sdwa, Variant::Base),
    ("VOP1_VOP_DPP8", Form::Vop1Dpp8, Variant::Base),
    ("VOP1_VOP_DPP16", Form::Vop1Dpp16, Variant::Base),
    ("VOP2_VOP_SDWA", Form::Vop2Sdwa, Variant::Base),
    ("VOP2_VOP_SDWA_SDST_ENC", Form::Vop2Sdwa, Variant::Base),
    ("VOP2_VOP_DPP8", Form::Vop2Dpp8, Variant::Base),
    ("VOP2_VOP_DPP16", Form::Vop2Dpp16, Variant::Base),
    ("VOPC_VOP_SDWA_SDST_ENC", Form::VopcSdwa, Variant::Base),
];

fn variant_of(encoding: &str) -> Result<(Form, Variant)> {
    match ENCODINGS.iter().find(|e| e.0 == encoding) {
        Some(&(_, form, variant)) => Ok((form, variant)),
        None => bail!("the specification's encoding {encoding} has no form here (forms.rs)"),
    }
}

/// One form of one instruction.
#[derive(Debug, Clone)]
pub struct FormDef<'s> {
    pub inst: &'s InstructionDef,
    pub form: Form,
    pub opcode: u32,
    /// The encoding the form is checked and probed in: the plain one, or the literal one
    /// where the instruction has no other (`v_fmamk_f32`, `s_setreg_imm32_b32`).
    pub base: &'s InstEncoding,
    pub base_encoding: &'s EncodingDef,
    /// Every encoding of the specification folded into the form.
    pub encodings: Vec<(&'s InstEncoding, &'s EncodingDef)>,
}

impl<'s> FormDef<'s> {
    pub fn name(&self) -> String {
        self.inst.name.to_ascii_lowercase()
    }

    pub fn id(&self) -> String {
        format!("{}/{}", self.name(), self.form.id())
    }

    /// The literal encoding folded into the form, if any.
    pub fn literal(&self) -> Option<(&'s InstEncoding, &'s EncodingDef)> {
        let literal =
            |e: &InstEncoding| variant_of(&e.encoding).is_ok_and(|(_, v)| v == Variant::Literal);
        self.encodings
            .iter()
            .copied()
            .find(|(e, _)| literal(e) && !std::ptr::eq(*e, self.base))
    }
}

/// Every form of every instruction of `spec`, in the specification's order.
pub fn forms(spec: &Spec) -> Result<Vec<FormDef<'_>>> {
    let mut all = Vec::new();
    for inst in &spec.instructions {
        let mut mine: Vec<FormDef> = Vec::new();
        for e in &inst.encodings {
            let (form, variant) = variant_of(&e.encoding)?;
            let Some(encoding) = spec.encoding(&e.encoding) else {
                bail!("{}: encoding {} is not defined", inst.name, e.encoding);
            };
            if let Some(f) = mine.iter_mut().find(|f| f.form == form) {
                if f.opcode != e.opcode {
                    bail!(
                        "{}: {} opcodes {} and {}",
                        inst.name,
                        form.id(),
                        f.opcode,
                        e.opcode
                    );
                }
                f.encodings.push((e, encoding));
                if variant == Variant::Base && variant_of(&f.base.encoding)?.1 != Variant::Base {
                    (f.base, f.base_encoding) = (e, encoding);
                }
                continue;
            }
            mine.push(FormDef {
                inst,
                form,
                opcode: e.opcode,
                base: e,
                base_encoding: encoding,
                encodings: vec![(e, encoding)],
            });
        }
        all.extend(mine);
    }
    Ok(all)
}
