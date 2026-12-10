//! GFX10 encodings for the fixtures' console code: the instruction forms
//! by encoding, and the opcodes the fixtures use (numbers as in
//! `gfx10/opcodes.rs`, which the console interpreter reads the names from).

use std::collections::HashMap;

/// Source operand codes: an SGPR is its number.
pub const VCC: u32 = 106;
pub const EXEC: u32 = 126;
/// A VGPR as a source.
pub const fn v(n: u32) -> u32 {
    256 + n
}
/// The inline integer `n` (0 to 64).
pub const fn k(n: u32) -> u32 {
    128 + n
}
/// The inline integer `-n` (-1 to -16).
pub const fn minus(n: u32) -> u32 {
    192 + n
}
/// The inline floats 2.0 and -2.0.
pub const TWO: u32 = 244;
pub const MINUS_TWO: u32 = 245;
/// The dword after the instruction ([`Asm::literal`]).
pub const LIT: u32 = 255;

pub const V_CNDMASK_B32: u32 = 0x01;
pub const V_ADD_F32: u32 = 0x03;
pub const V_SUB_F32: u32 = 0x04;
pub const V_MAC_LEGACY_F32: u32 = 0x06;
pub const V_MUL_LEGACY_F32: u32 = 0x07;
pub const V_MUL_F32: u32 = 0x08;
pub const V_MIN_F32: u32 = 0x0F;
pub const V_MAX_F32: u32 = 0x10;
pub const V_MAX_I32: u32 = 0x12;
pub const V_MIN_U32: u32 = 0x13;
pub const V_LSHRREV_B32: u32 = 0x16;
pub const V_ASHRREV_I32: u32 = 0x18;
pub const V_LSHLREV_B32: u32 = 0x1A;
pub const V_AND_B32: u32 = 0x1B;
pub const V_OR_B32: u32 = 0x1C;
pub const V_XOR_B32: u32 = 0x1D;
pub const V_ADD_NC_U32: u32 = 0x25;
pub const V_SUB_NC_U32: u32 = 0x26;
pub const V_FMAC_F32: u32 = 0x2B;

pub const V_MOV_B32: u32 = 0x01;
pub const V_READFIRSTLANE_B32: u32 = 0x02;
pub const V_CVT_F32_I32: u32 = 0x05;
pub const V_CVT_F32_U32: u32 = 0x06;
pub const V_CVT_F16_F32: u32 = 0x0A;
pub const V_CVT_F32_F16: u32 = 0x0B;
pub const V_CVT_F32_UBYTE0: u32 = 0x11;
pub const V_RCP_F32: u32 = 0x2A;
pub const V_SQRT_F32: u32 = 0x33;

pub const V_CMP_LT_F32: u32 = 0x01;
pub const V_CMP_NEQ_F32: u32 = 0x0D;
pub const V_CMP_LT_U32: u32 = 0xC1;
pub const V_CMP_GT_U32: u32 = 0xC4;

pub const V_MAD_LEGACY_F32: u32 = 0x140;
pub const V_MAD_F32: u32 = 0x141;
pub const V_BFE_U32: u32 = 0x148;
pub const V_BFE_I32: u32 = 0x149;
pub const V_FMA_F32: u32 = 0x14B;
pub const V_MUL_LO_U32: u32 = 0x169;

pub const S_AND_B32: u32 = 0x0E;
pub const S_ANDN2_B32: u32 = 0x14;
pub const S_MOV_B32: u32 = 0x03;
pub const S_AND_SAVEEXEC_B32: u32 = 0x3C;

pub const S_BRANCH: u32 = 0x02;
pub const S_CBRANCH_EXECZ: u32 = 0x08;

const BUFFER_LOAD_DWORD: u32 = 0x0C;
const BUFFER_STORE_DWORD: u32 = 0x1C;

/// Console code under construction; branches name labels.
#[derive(Default)]
pub struct Asm {
    words: Vec<u32>,
    labels: HashMap<&'static str, usize>,
    branches: Vec<(usize, &'static str)>,
}

impl Asm {
    /// `op vdst, src0, v<vsrc1>`.
    pub fn vop2(&mut self, op: u32, vdst: u32, src0: u32, vsrc1: u32) -> &mut Self {
        self.words.push(op << 25 | vdst << 17 | vsrc1 << 9 | src0);
        self
    }
    /// `op vdst, src0` (for `v_readfirstlane_b32`, `vdst` is an SGPR).
    pub fn vop1(&mut self, op: u32, vdst: u32, src0: u32) -> &mut Self {
        self.words.push(0x7E00_0000 | vdst << 17 | op << 9 | src0);
        self
    }
    /// `op vcc, src0, v<vsrc1>`.
    pub fn vopc(&mut self, op: u32, src0: u32, vsrc1: u32) -> &mut Self {
        self.words.push(0x7C00_0000 | op << 17 | vsrc1 << 9 | src0);
        self
    }
    /// `op vdst, src0, src1, src2` (two sources: `src2` 0).
    pub fn vop3(&mut self, op: u32, vdst: u32, src0: u32, src1: u32, src2: u32) -> &mut Self {
        self.words.extend([0x35 << 26 | op << 16 | vdst, src0 | src1 << 9 | src2 << 18]);
        self
    }
    /// `op sdst, src0, src1`.
    pub fn sop2(&mut self, op: u32, sdst: u32, src0: u32, src1: u32) -> &mut Self {
        self.words.push(0x8000_0000 | op << 23 | sdst << 16 | src1 << 8 | src0);
        self
    }
    /// `op sdst, src0`.
    pub fn sop1(&mut self, op: u32, sdst: u32, src0: u32) -> &mut Self {
        self.words.push(0xBE80_0000 | sdst << 16 | op << 8 | src0);
        self
    }
    /// `op src0, src1` (SCC).
    pub fn sopc(&mut self, op: u32, src0: u32, src1: u32) -> &mut Self {
        self.words.push(0xBF00_0000 | op << 16 | src1 << 8 | src0);
        self
    }
    /// `op sdst, imm`.
    pub fn sopk(&mut self, op: u32, sdst: u32, imm: u16) -> &mut Self {
        self.words.push(0xB000_0000 | op << 23 | sdst << 16 | u32::from(imm));
        self
    }
    /// Words as they are: an encoding the others do not write (VOP3P).
    pub fn raw(&mut self, words: &[u32]) -> &mut Self {
        self.words.extend_from_slice(words);
        self
    }
    /// The literal of the instruction before, one of whose sources is [`LIT`].
    pub fn literal(&mut self, x: u32) -> &mut Self {
        self.words.push(x);
        self
    }
    /// A branch `op` over the next `words` words (back, where negative).
    pub fn skip(&mut self, op: u32, words: i32) -> &mut Self {
        self.words.push(0xBF80_0000 | op << 16 | u32::from(words as u16));
        self
    }
    /// The words so far.
    pub fn len(&self) -> usize {
        self.words.len()
    }
    /// Code assembled apart, its labels its own (branches are relative).
    pub fn append(&mut self, mut part: Asm) -> &mut Self {
        part.resolve();
        self.words.append(&mut part.words);
        self
    }
    /// A branch `op` to `label`.
    pub fn branch(&mut self, op: u32, label: &'static str) -> &mut Self {
        self.branches.push((self.words.len(), label));
        self.words.push(0xBF80_0000 | op << 16);
        self
    }
    /// The place of `label`: the next instruction.
    pub fn label(&mut self, label: &'static str) -> &mut Self {
        self.labels.insert(label, self.words.len());
        self
    }
    /// `s_load_dword s<sdst>, s[sbase:sbase+1], offset`.
    pub fn s_load_dword(&mut self, sdst: u32, sbase: u32, offset: u32) -> &mut Self {
        self.words.extend([0x3D << 26 | sdst << 6 | sbase >> 1, 125 << 25 | offset]);
        self
    }
    /// `s_load_dwordx4 s[sdst:sdst+3], s[sbase:sbase+1], offset`.
    pub fn s_load_dwordx4(&mut self, sdst: u32, sbase: u32, offset: u32) -> &mut Self {
        self.words.extend([0x3D << 26 | 0x02 << 18 | sdst << 6 | sbase >> 1, 125 << 25 | offset]);
        self
    }
    /// `s_buffer_load_dword s<sdst>, s[srsrc:srsrc+3], offset`.
    pub fn s_buffer_load_dword(&mut self, sdst: u32, srsrc: u32, offset: u32) -> &mut Self {
        self.words.extend([0x3D << 26 | 0x08 << 18 | sdst << 6 | srsrc >> 1, 125 << 25 | offset]);
        self
    }
    fn mubuf(&mut self, op: u32, vdata: u32, vaddr: u32, srsrc: u32, offset: u32) -> &mut Self {
        self.words.extend([0x38 << 26 | op << 18 | 1 << 12 | offset, 0x80 << 24 | (srsrc >> 2) << 16 | vdata << 8 | vaddr]);
        self
    }
    /// `buffer_load_dword v<vdata>, v<vaddr>, s[srsrc:srsrc+3], 0 offen offset:offset`.
    pub fn load(&mut self, vdata: u32, vaddr: u32, srsrc: u32, offset: u32) -> &mut Self {
        self.mubuf(BUFFER_LOAD_DWORD, vdata, vaddr, srsrc, offset)
    }
    /// `buffer_store_dword`, as [`Self::load`].
    pub fn store(&mut self, vdata: u32, vaddr: u32, srsrc: u32, offset: u32) -> &mut Self {
        self.mubuf(BUFFER_STORE_DWORD, vdata, vaddr, srsrc, offset)
    }
    /// The code, ended by `s_endpgm`, as bytes.
    pub fn finish(&mut self) -> Vec<u8> {
        self.words.push(0xBF81_0000);
        self.resolve();
        self.words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
    fn resolve(&mut self) {
        for (at, label) in std::mem::take(&mut self.branches) {
            let to = *self.labels.get(label).unwrap_or_else(|| panic!("no label {label}"));
            self.words[at] |= (to as i64 - at as i64 - 1) as u16 as u32;
        }
    }
}
