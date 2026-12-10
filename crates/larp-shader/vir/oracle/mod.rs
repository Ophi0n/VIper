//! Oracles from outside VIper's lineage, held against it: tests and data only.
//!
//! - [`hardware`]: AMD rocjitsu's vectors captured on an RX 6800 XT (gfx1030) and an RX 5700 XT
//!   (gfx1010), `rocjitsu.toml`, against the derived interpreter, the hand-written one and the
//!   translation on the DXIL interpreter;
//! - [`llvm`]: a corpus of encodings for every opcode of the decoder and of AMD's RDNA 2 XML,
//!   the decoder's names against the XML, and the decoder against LLVM's disassembler
//!   (`llvm-mc` in CI Linux, LLVM's own disassembler tests on the Mac);
//! - [`arith`]: the exchange files of the rj-arith oracle (`scripts/oracles/rj_arith`, CI
//!   Linux) against the derived interpreter;
//! - [`register`]: the register of disagreements between references,
//!   `docs/viper/nuit/desaccords`.
//!
//! `docs/viper/nuit/oracles.md` says what each checks and what they found.

mod arith;
mod hardware;
mod llvm;
mod register;

use crate::gfx10::{Encoding, Instruction};

/// Every encoding the decoder knows.
const ENCODINGS: [Encoding; 20] = {
    use Encoding::*;
    [Sop2, Sopk, Sop1, Sopc, Sopp, Smem, Vop2, Vop1, Vopc, Vop3, Vop3p, Vintrp, Ds, Mubuf, Mtbuf, Mimg, Exp, Flat, Global, Scratch]
};

/// The decoder's tables: every (encoding, opcode) it names, VOP3 forms of VOP1, VOP2 and
/// VOPC opcodes included.
fn decoder_names() -> Vec<(Encoding, u16, &'static str)> {
    let name = |encoding, opcode| Instruction { offset: 0, encoding, opcode, words: Vec::new() }.name();
    let range = |encoding| if encoding == Encoding::Exp { 0..1 } else { 0..0x400 };
    ENCODINGS.into_iter().flat_map(|e| range(e).filter_map(move |op| name(e, op).map(|n| (e, op, n)))).collect()
}

/// A `0x`-prefixed hexadecimal number.
fn hex(text: &str) -> Option<u64> {
    u64::from_str_radix(text.strip_prefix("0x")?, 16).ok()
}

/// The text of `key` in `table`, empty where absent.
fn text<'a>(table: &'a toml::Table, key: &str) -> &'a str {
    table.get(key).and_then(toml::Value::as_str).unwrap_or("")
}
