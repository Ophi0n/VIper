//! Machine words of instructions by the decoder's own names, so that no tool of `vir` can
//! name an opcode the decoder does not know.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::gfx10::{Encoding, Instruction};

/// Source operand codes: an SGPR is its number.
pub const VCC: u32 = 106;
pub const EXEC: u32 = 126;
pub const NULL: u32 = 125;
/// The source code that takes the instruction's literal.
pub const LIT: u32 = 255;
pub const fn v(n: u32) -> u32 {
    256 + n
}
/// The inline integer `n` (0 to 64).
pub const fn k(n: u32) -> u32 {
    128 + n
}
/// The inline integer -1.
pub const ONES: u32 = 193;

/// The decoder's identity of the opcode it names `name`, in its own encoding.
pub fn opcode(name: &str) -> Option<(Encoding, u16)> {
    static NAMES: OnceLock<HashMap<&'static str, (Encoding, u16)>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        use Encoding::*;
        let mut names = HashMap::new();
        for encoding in [Sop2, Sop1, Sopp, Smem, Vop2, Vop1, Vopc, Vop3, Mubuf] {
            for opcode in 0..0x400 {
                if let Some(name) = (Instruction { offset: 0, encoding, opcode, words: Vec::new() }).name() {
                    names.entry(name).or_insert((encoding, opcode));
                }
            }
        }
        names
    });
    names.get(name).copied()
}

/// `name dst, src..`: a source [`LIT`] takes `literal`. A VOP2, VOP1 or VOPC opcode whose
/// operands its own encoding cannot hold (a third source, a second source that is no
/// VGPR) is given in its VOP3 form; there bits 8 to 14 of `dst` are the second destination.
pub fn words(name: &str, dst: u32, src: &[u32], literal: u32) -> Vec<u32> {
    let (encoding, op) = opcode(name).unwrap_or_else(|| panic!("the decoder knows no {name}"));
    let op = u32::from(op);
    let s = |i: usize| src.get(i).copied().unwrap_or(k(0));
    let vop3 = |op: u32| vec![0x35 << 26 | op << 16 | dst, s(0) | s(1) << 9 | s(2) << 18];
    let fits = src.len() <= 2 && src.get(1).is_none_or(|&x| x >= 256);
    let mut w = match encoding {
        Encoding::Vop2 if fits => vec![op << 25 | dst << 17 | (s(1) - 256) << 9 | s(0)],
        Encoding::Vop2 => vop3(0x100 + op),
        Encoding::Vop1 => vec![0x7E00_0000 | dst << 17 | op << 9 | s(0)],
        Encoding::Vopc if fits => vec![0x7C00_0000 | op << 17 | (s(1) - 256) << 9 | s(0)],
        Encoding::Vopc | Encoding::Vop3 => vop3(op),
        Encoding::Sop2 => vec![0x8000_0000 | op << 23 | dst << 16 | s(1) << 8 | s(0)],
        Encoding::Sop1 => vec![0xBE80_0000 | dst << 16 | op << 8 | s(0)],
        _ => panic!("{name}: an encoding `words` does not write"),
    };
    if src.contains(&LIT) {
        w.push(literal);
    }
    w
}

/// SMEM `name s<sdst>.., s[sbase..], offset` with no offset register.
pub fn smem(name: &str, sdst: u32, sbase: u32, offset: u32) -> Vec<u32> {
    let (_, op) = opcode(name).unwrap_or_else(|| panic!("the decoder knows no {name}"));
    vec![0x3D << 26 | u32::from(op) << 18 | sdst << 6 | sbase >> 1, NULL << 25 | offset]
}

/// SOPP `name` with a branch offset in dwords from the next instruction.
pub fn sopp(name: &str, offset: i16) -> u32 {
    let (_, op) = opcode(name).unwrap_or_else(|| panic!("the decoder knows no {name}"));
    0xBF80_0000 | u32::from(op) << 16 | u32::from(offset as u16)
}

/// MUBUF `name v<vdata>, v<vaddr>, s[srsrc..], 0 offen offset:offset`.
pub fn mubuf(name: &str, vdata: u32, vaddr: u32, srsrc: u32, offset: u32) -> Vec<u32> {
    let (_, op) = opcode(name).unwrap_or_else(|| panic!("the decoder knows no {name}"));
    vec![0x38 << 26 | u32::from(op) << 18 | 1 << 12 | offset, 0x80 << 24 | (srsrc >> 2) << 16 | vdata << 8 | vaddr]
}

pub fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The one instruction `words` are.
pub fn decode(words: &[u32]) -> Instruction {
    let mut all = words.to_vec();
    all.push(sopp("s_endpgm", 0));
    crate::gfx10::decode(&bytes(&all)).expect("one instruction").swap_remove(0)
}
