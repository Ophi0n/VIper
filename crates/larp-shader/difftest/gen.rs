//! Random console compute programs for the differential tests: a program
//! is a tree of statements ([`Stmt`]) made from a seed ([`generate`]) and
//! assembled with [`Asm`] ([`assemble`]) between a fixed start and
//! `s_endpgm`.
//!
//! # What a program may use
//!
//! - `v1` to `v8`: data. The start loads `v1` to `v3` from the input buffer
//!   (a dword a thread each) and sets `v4` to `v6` to the same, `v7` to 0
//!   and `v8` to the thread's number. `v0` (the thread's number) is read
//!   only.
//! - `s16` to `s19`: scalar data, set to the root constants `s0` to `s3`,
//!   which are read only.
//! - VCC and SCC, set by a compare of the start.
//! - the output buffer: columns 0 to 7 for `v1` to `v8`, 8 to 11 for `s16`
//!   to `s19`, and [`SCRATCH`], which [`Stmt::Reload`] reads back.
//!
//! Everything else is the assembler's: a mask saved in `s40` up, a counter
//! in `s48` up or `v16` up, by depth. So every tree [`valid`] accepts is a
//! program the console interpreter runs to its end: no register is read
//! before it is written, every offset is inside its buffer, and a loop
//! runs a count of rounds fixed by the tree.
//!
//! # What the generator looks for
//!
//! Registers are few, so that a value written before a branch is written
//! again inside it and read behind it; a source is often the register just
//! written, the same register as the source before it, or a constant of
//! [`POOL`]; an instruction, a load or a compare is made again further on
//! (what the clean-up passes look for); the flags are read often, as they
//! stand (`v_cndmask_b32`, `s_cselect_b32`, the carries); masked regions nest, with and
//! without the branch that skips them, in the fixtures' shape and in
//! LLVM's; a loop's exit differs by lane.
//!
//! A scalar the console writes under a branch only some lanes take is the
//! wave's, and the translation's is each lane's own (`structure.rs`). The
//! generator keeps count of the scalars (SCC and VCC among them) every lane
//! holds alike and reads no other: but one seed in [`WAVE_SCALARS`] reads
//! them all, for the difference that is known (`fuzz.rs`).
//!
//! One seed in [`KNOWN`] starts with legacy products of factors the
//! translator is certain of something of (`bitcode/proofs.rs`): the other
//! statements meet such a factor too seldom to try what
//! `LARP_LEGACY_MUL_PROOFS` leaves out.
//!
//! # Three generators, by the seed
//!
//! A seed's bits from 32 name the [`Features`] its program may use: below
//! [`FULL`] the classic generator (every program it made before fused
//! products and source modifiers, seed for seed); from [`FULL`] every
//! feature; from [`SWARM`] each feature on or off by a toss of the seed
//! (swarm testing: a feature left out leaves room for the others and no
//! longer hides what they do).
//!
//! The console interpreter has neither fused products nor source modifiers:
//! it runs [`reference`], the same program written with what it has.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use super::asm::*;
use super::{AT, IN, OUT};

/// xorshift64*: every choice of the generator.
#[derive(Clone)]
pub(super) struct Rng(u64);

impl Rng {
    pub(super) fn new(seed: u64) -> Rng {
        // (splitmix64, so that neighbouring seeds part at once and no state is 0)
        let mut z = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        Rng((z ^ z >> 31) | 1)
    }

    pub(super) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n`.
    pub(super) fn below(&mut self, n: u32) -> u32 {
        (((self.next() >> 32) * u64::from(n)) >> 32) as u32
    }

    fn chance(&mut self, percent: u32) -> bool {
        self.below(100) < percent
    }

    pub(super) fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u32) as usize]
    }
}

/// A source: a VGPR, an SGPR, or a dword: an inline constant where the
/// encoding has one (0 to 64, -1 to -16, and the floats 0.5, 1, 2, 4 and
/// their negatives, which a 16-bit float source reads as the f16 of the
/// same value), else the instruction's literal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Src {
    V(u8),
    S(u8),
    Imm(u32),
}

/// One instruction of [`OPS`]: `dst` is the number of the register it
/// writes (0 for a compare).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Inst {
    pub op: &'static str,
    pub dst: u8,
    pub src: Vec<Src>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Stmt {
    Op(Inst),
    /// `dst` from the input buffer: dword `v<index> & 15` of `column`.
    Load { dst: u8, index: u8, column: u8 },
    /// `dst` from the thread's dword of [`SCRATCH`].
    Reload { dst: u8 },
    /// The SGPR `dst` from the input buffer by the scalar unit through its
    /// descriptor (`s_buffer_load_dword`): dword `index` of `column`, the
    /// same for every lane. The spec generator's only.
    Uniform { dst: u8, column: u8, index: u8 },
    /// `src` to the thread's dword of an output column.
    Store { src: Src, column: u8 },
    /// The lanes `cmp` holds in run `then`, the others `els`: EXEC saved
    /// and narrowed ([`Shape`]).
    If { cmp: Inst, shape: Shape, then: Vec<Stmt>, els: Option<Vec<Stmt>> },
    /// The wave runs `then` where the scalar compare holds, else `els`.
    Branch { cmp: Inst, then: Vec<Stmt>, els: Vec<Stmt> },
    /// The wave runs `body` `trips` times (once where 0), counted in an SGPR.
    Repeat { trips: u32, body: Vec<Stmt> },
    /// Each lane runs `body` `v<count> & mask` times, then leaves EXEC: the
    /// test before the body and EXEC narrowed by it (`s_and`). Or, where
    /// `last`, as LLVM writes a loop: the test after the body (so once at
    /// least), the lanes that are done gathered in a mask (`s_or`) that
    /// EXEC loses (`s_andn2`, `s_cbranch_execnz`) and gets back behind the
    /// loop.
    While { count: u8, mask: u32, last: bool, body: Vec<Stmt> },
    /// The lanes the compare holds in leave the loop: in the own list of a
    /// [`Stmt::While`] that tests first only.
    Break(Inst),
}

/// How a masked region is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shape {
    /// `s_and_saveexec`, the first side, `s_andn2` of the saved mask and
    /// EXEC, the other side, `s_mov` of the saved mask to EXEC: no branch.
    Mask,
    /// The same with an `s_cbranch_execz` over each side.
    If,
    /// With the branches, as LLVM writes it: `s_and_saveexec`, `s_xor`
    /// (the other side's lanes in the saved register), the first side,
    /// `s_or_saveexec` and `s_xor` (EXEC the other side's, the first
    /// side's saved), the other side, `s_or` of both into EXEC.
    Flip,
    /// EXEC saved by `s_mov`, then narrowed by a compare to EXEC (`v_cmpx`),
    /// with the branches of [`Shape::If`]; the other side's lanes are the
    /// saved ones it left (`s_andn2`).
    Cmpx,
}

/// What the harness gives one dispatch: the root constants and each
/// thread's `v1` to `v3`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Input {
    pub constants: [u32; 4],
    pub lanes: Vec<[u32; 3]>,
}

/// A program and its dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Case {
    /// The seed the program was made from, and its inputs still are where
    /// `input` gives none.
    pub seed: u64,
    pub wave64: bool,
    pub threads: u32,
    pub body: Vec<Stmt>,
    pub input: Option<Input>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Form {
    Vop2,
    Vop1,
    Vop3,
    Vopc,
    Sop2,
    Sop1,
    Sopc,
    Sopk,
    Vop3p,
}
use Form::*;

/// An instruction the programs use: its name, encoding, opcode (numbers as
/// in `gfx10/opcodes.rs`) and sources; and its source modifiers, a bit a
/// source, `|x|` applied before `-x` (a float operation of [`OPS`] with
/// modifiers is named after it: `v_fma_f32.neg1.abs4`, [`modified`]).
///
/// The spec generator's instructions (`pool.rs`) have more marks, each in
/// the name too ([`Marks`]): the output clamp and modifier, the VOP3 form of
/// a VOP1, VOP2 or VOPC opcode (`e64`: a compare to an SGPR mask, a select
/// or carry that reads one), the SGPR mask a carry goes to, and of
/// `v_fma_mix_f32` the sources that are halves and of those the high ones.
#[derive(Clone, Copy)]
pub(super) struct Op {
    pub name: &'static str,
    pub form: Form,
    code: u32,
    pub sources: usize,
    pub neg: u8,
    pub abs: u8,
    pub clamp: bool,
    pub omod: u8,
    pub e64: bool,
    pub sdst: u8,
    pub half: u8,
    pub high: u8,
    pub guard: bool,
}

const fn op(name: &'static str, form: Form, code: u32, sources: usize) -> Op {
    Op { name, form, code, sources, neg: 0, abs: 0, clamp: false, omod: 0, e64: false, sdst: 0, half: 0, high: 0, guard: false }
}

/// The marks of an instruction's name beyond its base ([`Op`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Marks {
    pub neg: u8,
    pub abs: u8,
    pub clamp: bool,
    pub omod: u8,
    pub half: u8,
    pub high: u8,
    pub sdst: u8,
    pub e64: bool,
    pub guard: bool,
}

impl Marks {
    pub(super) fn of(o: &Op) -> Marks {
        Marks { neg: o.neg, abs: o.abs, clamp: o.clamp, omod: o.omod, half: o.half, high: o.high, sdst: o.sdst, e64: o.e64, guard: o.guard }
    }

    fn parse(marks: &str) -> Option<Marks> {
        marks.split('.').try_fold(Marks::default(), |mut m, mark| {
            let number = |word: &str| mark.strip_prefix(word).and_then(|n| n.parse::<u8>().ok());
            match mark {
                "clamp" => m.clamp = true,
                "e64" => m.e64 = true,
                "guard" => m.guard = true,
                _ if mark.starts_with("neg") => m.neg = number("neg")?,
                _ if mark.starts_with("abs") => m.abs = number("abs")?,
                _ if mark.starts_with("omod") => m.omod = number("omod")?,
                _ if mark.starts_with("hi") => m.half = number("hi")?,
                _ if mark.starts_with("sel") => m.high = number("sel")?,
                _ if mark.starts_with("sdst") => m.sdst = number("sdst")?,
                _ => return None,
            }
            Some(m)
        })
    }

    fn name(&self, base: &str) -> String {
        let mark = |word: &str, bits: u8| if bits == 0 { String::new() } else { format!(".{word}{bits}") };
        let flag = |word: &str, on: bool| if on { format!(".{word}") } else { String::new() };
        let m = self;
        [base.to_string(), mark("neg", m.neg), mark("abs", m.abs), flag("clamp", m.clamp), mark("omod", m.omod), mark("hi", m.half), mark("sel", m.high), mark("sdst", m.sdst), flag("e64", m.e64), flag("guard", m.guard)].concat()
    }
}

/// The spec generator's instruction `name` (`pool.rs`): the generator's own
/// where it has one, in its VOP3 form where `e64`.
pub(super) fn spec_op(name: &'static str, form: Form, code: u32, sources: usize, e64: bool) -> &'static Op {
    let base = interned(name, |name| op(name, form, code, sources));
    match e64 {
        true => marked(base, Marks { e64, ..Marks::default() }),
        false => base,
    }
}

/// The instruction named `name`, made once for the life of the process.
fn interned(name: &str, make: impl FnOnce(&'static str) -> Op) -> &'static Op {
    static MADE: LazyLock<Mutex<HashMap<String, &'static Op>>> = LazyLock::new(Mutex::default);
    if let Some(own) = OPS.iter().find(|p| p.name == name) {
        return own;
    }
    let mut made = MADE.lock().expect("the instructions made");
    if let Some(o) = made.get(name) {
        return o;
    }
    let o: &'static Op = Box::leak(Box::new(make(Box::leak(name.to_string().into_boxed_str()))));
    made.insert(name.to_string(), o);
    o
}

/// Every instruction the console interpreter knows, or knows another form
/// of ([`reference`]), and the translator lowers. Left out: operations whose
/// result the host may choose and the interpreters do not give (a float to
/// an integer out of its range, `v_rcp_f32`, `v_sqrt_f32` and the like),
/// `v_fract_f32` and `v_med3_f32` (their edges are not in the console
/// interpreter), the clamp and the output modifier, 16-bit and 64-bit data,
/// lane moves but `v_readfirstlane_b32`. The fused products are compared
/// unfused where the translation writes them as FMad: the host's FMad may
/// round twice, and `dxil.rs` does.
pub(super) const OPS: &[Op] = &[
    op("v_cndmask_b32", Vop2, 0x01, 2),
    op("v_add_f32", Vop2, 0x03, 2),
    op("v_sub_f32", Vop2, 0x04, 2),
    op("v_subrev_f32", Vop2, 0x05, 2),
    op("v_mul_legacy_f32", Vop2, 0x07, 2),
    op("v_mul_f32", Vop2, 0x08, 2),
    op("v_mul_i32_i24", Vop2, 0x09, 2),
    op("v_mul_u32_u24", Vop2, 0x0B, 2),
    op("v_min_f32", Vop2, 0x0F, 2),
    op("v_max_f32", Vop2, 0x10, 2),
    op("v_min_i32", Vop2, 0x11, 2),
    op("v_max_i32", Vop2, 0x12, 2),
    op("v_min_u32", Vop2, 0x13, 2),
    op("v_max_u32", Vop2, 0x14, 2),
    op("v_lshrrev_b32", Vop2, 0x16, 2),
    op("v_ashrrev_i32", Vop2, 0x18, 2),
    op("v_lshlrev_b32", Vop2, 0x1A, 2),
    op("v_and_b32", Vop2, 0x1B, 2),
    op("v_or_b32", Vop2, 0x1C, 2),
    op("v_xor_b32", Vop2, 0x1D, 2),
    op("v_xnor_b32", Vop2, 0x1E, 2),
    op("v_mac_f32", Vop2, 0x1F, 2),
    op("v_fmac_f32", Vop2, 0x2B, 2),
    op("v_add_nc_u32", Vop2, 0x25, 2),
    op("v_sub_nc_u32", Vop2, 0x26, 2),
    op("v_subrev_nc_u32", Vop2, 0x27, 2),
    op("v_mov_b32", Vop1, 0x01, 1),
    op("v_readfirstlane_b32", Vop1, 0x02, 1),
    op("v_cvt_f32_i32", Vop1, 0x05, 1),
    op("v_cvt_f32_u32", Vop1, 0x06, 1),
    op("v_cvt_f16_f32", Vop1, 0x0A, 1),
    op("v_cvt_f32_f16", Vop1, 0x0B, 1),
    op("v_cvt_f32_ubyte0", Vop1, 0x11, 1),
    op("v_cvt_f32_ubyte1", Vop1, 0x12, 1),
    op("v_cvt_f32_ubyte2", Vop1, 0x13, 1),
    op("v_cvt_f32_ubyte3", Vop1, 0x14, 1),
    op("v_trunc_f32", Vop1, 0x21, 1),
    op("v_ceil_f32", Vop1, 0x22, 1),
    op("v_rndne_f32", Vop1, 0x23, 1),
    op("v_floor_f32", Vop1, 0x24, 1),
    op("v_not_b32", Vop1, 0x37, 1),
    op("v_bfrev_b32", Vop1, 0x38, 1),
    op("v_ffbh_u32", Vop1, 0x39, 1),
    op("v_ffbl_b32", Vop1, 0x3A, 1),
    op("v_ffbh_i32", Vop1, 0x3B, 1),
    op("v_mad_f32", Vop3, 0x141, 3),
    op("v_fma_f32", Vop3, 0x14B, 3),
    op("v_mad_i32_i24", Vop3, 0x142, 3),
    op("v_mad_u32_u24", Vop3, 0x143, 3),
    op("v_bfe_u32", Vop3, 0x148, 3),
    op("v_bfe_i32", Vop3, 0x149, 3),
    op("v_bfi_b32", Vop3, 0x14A, 3),
    op("v_alignbit_b32", Vop3, 0x14E, 3),
    op("v_min3_f32", Vop3, 0x151, 3),
    op("v_min3_i32", Vop3, 0x152, 3),
    op("v_min3_u32", Vop3, 0x153, 3),
    op("v_max3_f32", Vop3, 0x154, 3),
    op("v_max3_i32", Vop3, 0x155, 3),
    op("v_max3_u32", Vop3, 0x156, 3),
    op("v_med3_i32", Vop3, 0x158, 3),
    op("v_med3_u32", Vop3, 0x159, 3),
    op("v_mul_lo_u32", Vop3, 0x169, 2),
    op("v_mul_hi_u32", Vop3, 0x16A, 2),
    op("v_mul_hi_i32", Vop3, 0x16C, 2),
    op("v_xor3_b32", Vop3, 0x178, 3),
    op("v_xad_u32", Vop3, 0x345, 3),
    op("v_lshl_add_u32", Vop3, 0x346, 3),
    op("v_add_lshl_u32", Vop3, 0x347, 3),
    op("v_bcnt_u32_b32", Vop3, 0x364, 2),
    op("v_add3_u32", Vop3, 0x36D, 3),
    op("v_lshl_or_b32", Vop3, 0x36F, 3),
    op("v_and_or_b32", Vop3, 0x371, 3),
    op("v_or3_b32", Vop3, 0x372, 3),
    op("v_cmp_lt_f32", Vopc, 0x01, 2),
    op("v_cmp_eq_f32", Vopc, 0x02, 2),
    op("v_cmp_le_f32", Vopc, 0x03, 2),
    op("v_cmp_gt_f32", Vopc, 0x04, 2),
    op("v_cmp_lg_f32", Vopc, 0x05, 2),
    op("v_cmp_ge_f32", Vopc, 0x06, 2),
    op("v_cmp_o_f32", Vopc, 0x07, 2),
    op("v_cmp_u_f32", Vopc, 0x08, 2),
    op("v_cmp_nge_f32", Vopc, 0x09, 2),
    op("v_cmp_nlg_f32", Vopc, 0x0A, 2),
    op("v_cmp_ngt_f32", Vopc, 0x0B, 2),
    op("v_cmp_nle_f32", Vopc, 0x0C, 2),
    op("v_cmp_neq_f32", Vopc, 0x0D, 2),
    op("v_cmp_nlt_f32", Vopc, 0x0E, 2),
    op("v_cmp_lt_i32", Vopc, 0x81, 2),
    op("v_cmp_eq_i32", Vopc, 0x82, 2),
    op("v_cmp_le_i32", Vopc, 0x83, 2),
    op("v_cmp_gt_i32", Vopc, 0x84, 2),
    op("v_cmp_ne_i32", Vopc, 0x85, 2),
    op("v_cmp_ge_i32", Vopc, 0x86, 2),
    op("v_cmp_lt_u32", Vopc, 0xC1, 2),
    op("v_cmp_eq_u32", Vopc, 0xC2, 2),
    op("v_cmp_le_u32", Vopc, 0xC3, 2),
    op("v_cmp_gt_u32", Vopc, 0xC4, 2),
    op("v_cmp_ne_u32", Vopc, 0xC5, 2),
    op("v_cmp_ge_u32", Vopc, 0xC6, 2),
    op("s_add_u32", Sop2, 0x00, 2),
    op("s_sub_u32", Sop2, 0x01, 2),
    op("s_add_i32", Sop2, 0x02, 2),
    op("s_sub_i32", Sop2, 0x03, 2),
    op("s_addc_u32", Sop2, 0x04, 2),
    op("s_subb_u32", Sop2, 0x05, 2),
    op("s_min_i32", Sop2, 0x06, 2),
    op("s_min_u32", Sop2, 0x07, 2),
    op("s_max_i32", Sop2, 0x08, 2),
    op("s_max_u32", Sop2, 0x09, 2),
    op("s_cselect_b32", Sop2, 0x0A, 2),
    op("s_and_b32", Sop2, 0x0E, 2),
    op("s_or_b32", Sop2, 0x10, 2),
    op("s_xor_b32", Sop2, 0x12, 2),
    op("s_andn2_b32", Sop2, 0x14, 2),
    op("s_orn2_b32", Sop2, 0x16, 2),
    op("s_nand_b32", Sop2, 0x18, 2),
    op("s_nor_b32", Sop2, 0x1A, 2),
    op("s_xnor_b32", Sop2, 0x1C, 2),
    op("s_lshl_b32", Sop2, 0x1E, 2),
    op("s_lshr_b32", Sop2, 0x20, 2),
    op("s_ashr_i32", Sop2, 0x22, 2),
    op("s_bfm_b32", Sop2, 0x24, 2),
    op("s_mul_i32", Sop2, 0x26, 2),
    op("s_bfe_u32", Sop2, 0x27, 2),
    op("s_bfe_i32", Sop2, 0x28, 2),
    op("s_lshl1_add_u32", Sop2, 0x2E, 2),
    op("s_lshl2_add_u32", Sop2, 0x2F, 2),
    op("s_lshl3_add_u32", Sop2, 0x30, 2),
    op("s_lshl4_add_u32", Sop2, 0x31, 2),
    op("s_mul_hi_u32", Sop2, 0x35, 2),
    op("s_mul_hi_i32", Sop2, 0x36, 2),
    op("s_mov_b32", Sop1, 0x03, 1),
    op("s_not_b32", Sop1, 0x07, 1),
    op("s_brev_b32", Sop1, 0x0B, 1),
    op("s_bcnt0_i32_b32", Sop1, 0x0D, 1),
    op("s_bcnt1_i32_b32", Sop1, 0x0F, 1),
    op("s_ff1_i32_b32", Sop1, 0x13, 1),
    op("s_flbit_i32_b32", Sop1, 0x15, 1),
    op("s_flbit_i32", Sop1, 0x17, 1),
    op("s_sext_i32_i8", Sop1, 0x19, 1),
    op("s_sext_i32_i16", Sop1, 0x1A, 1),
    op("s_bitset0_b32", Sop1, 0x1B, 1),
    op("s_bitset1_b32", Sop1, 0x1D, 1),
    op("s_abs_i32", Sop1, 0x34, 1),
    op("s_cmp_eq_i32", Sopc, 0x00, 2),
    op("s_cmp_lg_i32", Sopc, 0x01, 2),
    op("s_cmp_gt_i32", Sopc, 0x02, 2),
    op("s_cmp_ge_i32", Sopc, 0x03, 2),
    op("s_cmp_lt_i32", Sopc, 0x04, 2),
    op("s_cmp_le_i32", Sopc, 0x05, 2),
    op("s_cmp_eq_u32", Sopc, 0x06, 2),
    op("s_cmp_lg_u32", Sopc, 0x07, 2),
    op("s_cmp_gt_u32", Sopc, 0x08, 2),
    op("s_cmp_ge_u32", Sopc, 0x09, 2),
    op("s_cmp_lt_u32", Sopc, 0x0A, 2),
    op("s_cmp_le_u32", Sopc, 0x0B, 2),
    op("s_bitcmp0_b32", Sopc, 0x0C, 2),
    op("s_bitcmp1_b32", Sopc, 0x0D, 2),
    op("s_movk_i32", Sopk, 0x00, 1),
    op("s_addk_i32", Sopk, 0x0F, 1),
    op("s_mulk_i32", Sopk, 0x10, 1),
];

pub(super) fn entry(name: &str) -> Option<&'static Op> {
    let find = |base: &str| OPS.iter().find(|o| o.name == base).or_else(|| spec_base(base));
    let Some((base, marks)) = name.split_once('.') else { return find(name) };
    let o = find(base)?;
    let m = Marks::parse(marks)?;
    (m != Marks::default() && o.allows(m)).then(|| marked(o, m)).filter(|o| o.name == name)
}

/// An instruction of the table that the generator's own list does not have.
fn spec_base(name: &str) -> Option<&'static Op> {
    let pool = super::pool::pool();
    [&pool.vector, &pool.scalar, &pool.compares, &pool.cmpx, &pool.flags].into_iter().flatten().map(|t| t.op).find(|o| o.name == name)
}

/// The instruction without its modifiers.
pub(super) fn base(name: &str) -> &str {
    name.split('.').next().unwrap_or(name)
}

/// `base` with source modifiers, named after them: one entry a name for the
/// life of the process.
pub(super) fn modified(base: &Op, neg: u8, abs: u8) -> &'static Op {
    marked(base, Marks { neg, abs, ..Marks::of(base) })
}

/// `o` with `marks` in place of its own, named after them.
pub(super) fn marked(o: &Op, marks: Marks) -> &'static Op {
    let Marks { neg, abs, clamp, omod, half, high, sdst, e64, guard } = marks;
    interned(&marks.name(base(o.name)), |name| Op { name, neg, abs, clamp, omod, half, high, sdst, e64, guard, ..*o })
}

/// The classes of instructions a [`Features`] turns on or off.
pub(super) const FLOAT: u64 = 1;
pub(super) const LEGACY: u64 = 1 << 1;
pub(super) const FUSED: u64 = 1 << 2;
pub(super) const MIN_MAX: u64 = 1 << 3;
pub(super) const ROUND: u64 = 1 << 4;
pub(super) const CONVERT: u64 = 1 << 5;
pub(super) const HALF: u64 = 1 << 6;
pub(super) const INT: u64 = 1 << 7;
pub(super) const BITS: u64 = 1 << 8;
pub(super) const SELECT: u64 = 1 << 9;
pub(super) const FIRST_LANE: u64 = 1 << 10;
pub(super) const FLOAT_COMPARE: u64 = 1 << 11;
pub(super) const INT_COMPARE: u64 = 1 << 12;
pub(super) const SCALAR: u64 = 1 << 13;
pub(super) const SCALAR_COMPARE: u64 = 1 << 14;
/// The statements and forms a [`Features`] turns on or off: masked regions
/// by [`Shape`] and their other side, uniform branches, uniform loops, loops
/// lanes leave testing first and last, breaks, loads, the scratch column
/// written and read back, statements made again, source modifiers, waves of 64, groups of other
/// than 64 threads, the legacy products of known factors.
pub(super) const MASK: u64 = 1 << 15;
pub(super) const IF: u64 = 1 << 16;
pub(super) const FLIP: u64 = 1 << 17;
pub(super) const ELSE: u64 = 1 << 18;
pub(super) const BRANCH: u64 = 1 << 19;
pub(super) const REPEAT: u64 = 1 << 20;
pub(super) const WHILE: u64 = 1 << 21;
pub(super) const LOOP: u64 = 1 << 22;
pub(super) const BREAK: u64 = 1 << 23;
pub(super) const LOAD: u64 = 1 << 24;
pub(super) const RELOAD: u64 = 1 << 25;
pub(super) const AGAIN: u64 = 1 << 26;
pub(super) const MODIFIERS: u64 = 1 << 27;
pub(super) const WAVE64: u64 = 1 << 28;
pub(super) const PARTIAL: u64 = 1 << 29;
pub(super) const PRODUCTS: u64 = 1 << 30;

/// Every feature by its name, for the campaign's account.
pub(super) const FEATURES: [(&str, u64); 31] = [
    ("float", FLOAT),
    ("legacy", LEGACY),
    ("fused", FUSED),
    ("min-max", MIN_MAX),
    ("round", ROUND),
    ("convert", CONVERT),
    ("half", HALF),
    ("int", INT),
    ("bits", BITS),
    ("select", SELECT),
    ("first-lane", FIRST_LANE),
    ("float-compare", FLOAT_COMPARE),
    ("int-compare", INT_COMPARE),
    ("scalar", SCALAR),
    ("scalar-compare", SCALAR_COMPARE),
    ("mask", MASK),
    ("if", IF),
    ("flip", FLIP),
    ("else", ELSE),
    ("branch", BRANCH),
    ("repeat", REPEAT),
    ("while", WHILE),
    ("loop", LOOP),
    ("break", BREAK),
    ("load", LOAD),
    ("reload", RELOAD),
    ("again", AGAIN),
    ("modifiers", MODIFIERS),
    ("wave64", WAVE64),
    ("partial", PARTIAL),
    ("products", PRODUCTS),
];

/// The vector classes [`Gen::any`] makes an instruction of.
const VECTOR: [u64; 10] = [FLOAT, LEGACY, FUSED, MIN_MAX, ROUND, CONVERT, HALF, INT, BITS, SELECT];

/// What a program may use, a bit a feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Features(pub u64);

impl Features {
    pub(super) const ALL: Features = Features((1 << FEATURES.len()) - 1);
    pub(super) const CLASSIC: Features = Features(Self::ALL.0 & !(FUSED | MODIFIERS));

    /// Each feature on or off by a toss, with a vector class at least.
    fn swarm(seed: u64) -> Features {
        let mut rng = Rng::new(seed ^ 0x5357_4152_4D00_0000);
        let drawn = Features(rng.next() & Self::ALL.0);
        match drawn.makes_instructions() {
            true => drawn,
            false => Features(drawn.0 | rng.pick(&VECTOR)),
        }
    }

    /// Whether a vector class is on: what [`Gen::any`] needs.
    pub(super) fn makes_instructions(self) -> bool {
        VECTOR.iter().any(|&c| self.on(c))
    }

    pub(super) fn on(self, f: u64) -> bool {
        self.0 & f != 0
    }

    /// The names of the features on.
    pub(super) fn names(self) -> Vec<&'static str> {
        FEATURES.iter().filter(|(_, f)| self.on(*f)).map(|(name, _)| *name).collect()
    }
}

/// The first seed of every feature, of a swarm of them ([`Features`]), and
/// of the spec generator: every feature, its instructions drawn from the
/// pool `pool.rs` derives from the vir table.
pub(super) const FULL: u64 = 1 << 32;
pub(super) const SWARM: u64 = 2 << 32;
pub(super) const SPEC: u64 = 3 << 32;

/// The features of the program of `seed`.
pub(super) fn features(seed: u64) -> Features {
    match seed >> 32 {
        0 => Features::CLASSIC,
        1 | 3 => Features::ALL,
        _ => Features::swarm(seed),
    }
}

impl Op {
    /// The register file its destination is of: none for a compare to VCC
    /// or EXEC, `m` for a compare to an SGPR mask ([`MASK_SGPRS`]).
    pub(super) fn dst(&self) -> Option<char> {
        match self.form {
            Vopc if self.e64 => Some('m'),
            Vopc | Sopc => None,
            Vop1 if self.name == "v_readfirstlane_b32" => Some('s'),
            Vop1 | Vop2 | Vop3 | Vop3p => Some('v'),
            Sop1 | Sop2 | Sopk => Some('s'),
        }
    }

    fn scalar(&self) -> bool {
        matches!(self.form, Sop1 | Sop2 | Sopc | Sopk)
    }

    /// Its class ([`Features`]).
    pub(super) fn class(&self) -> u64 {
        static CLASSES: LazyLock<HashMap<&'static str, u64>> = LazyLock::new(|| OPS.iter().map(|o| (o.name, o.classify())).collect());
        CLASSES.get(base(self.name)).copied().unwrap_or_else(|| self.classify())
    }

    /// A compare to EXEC: the head of a [`Shape::Cmpx`] region only.
    pub(super) fn cmpx(&self) -> bool {
        self.name.starts_with("v_cmpx_")
    }

    /// A carry out (`v_add_co_u32`...), and one that also reads a carry in.
    pub(super) fn carries(&self) -> bool {
        base(self.name).contains("_co_")
    }

    fn carries_in(&self) -> bool {
        base(self.name).contains("_co_ci_")
    }

    /// Where it reads a lane mask as a source of its own: the VOP3 form of a
    /// select or of a carry in, from an SGPR mask.
    pub(super) fn mask_source(&self) -> Option<usize> {
        let reads = base(self.name) == "v_cndmask_b32" || self.carries_in();
        (self.e64 && reads).then_some(self.sources)
    }

    /// Whether it reads VCC: a select or carry in of the VOP2 form.
    pub(super) fn reads_vcc(&self) -> bool {
        (base(self.name) == "v_cndmask_b32" || self.carries_in()) && !self.e64
    }

    /// Whether it writes VCC: a compare and a carry of the VOP2 form.
    pub(super) fn writes_vcc(&self) -> bool {
        match self.form {
            Vopc => !self.e64 && !self.cmpx(),
            _ => self.carries() && self.sdst == 0,
        }
    }

    /// Whether the marks `m` are of this instruction: source modifiers on a
    /// float operation's values, output modifiers on a float result, halves
    /// of `v_fma_mix_f32`, an SGPR mask of a carry's or a compare's VOP3 form.
    fn allows(&self, m: Marks) -> bool {
        let all = (1u8 << self.sources) - 1;
        let sources = (m.neg | m.abs | m.half | m.high) & !all == 0 && m.high & !m.half == 0;
        if !self.e64 && m == (Marks { neg: m.neg, abs: m.abs, ..Marks::default() }) && OPS.iter().any(|o| o.name == self.name) {
            return self.takes_modifiers() && m.neg | m.abs != 0 && sources;
        }
        let (source_mods, output_mods) = super::pool::modifiers(base(self.name));
        let wide = matches!(self.form, Vop1 | Vop2 | Vopc) && !self.cmpx();
        let vop3 = m.e64 || matches!(self.form, Vop3 | Vop3p);
        sources
            && (!m.e64 || wide)
            && (m.neg | m.abs == 0 || source_mods && vop3)
            && (!m.clamp && m.omod == 0 || output_mods && vop3)
            && (m.half == 0 || self.form == Vop3p)
            && (m.sdst == 0 || self.carries() && (m.e64 || self.form == Vop3) && MASK_SGPRS.contains(&m.sdst))
            && (!m.guard || GUARDED.iter().any(|g| g.0 == base(self.name)))
    }

    fn classify(&self) -> u64 {
        const LOGIC: [&str; 11] = ["and", "or", "not", "bfrev", "ffb", "bfe", "bfi", "alignbit", "bcnt", "shl", "shr"];
        let name = base(self.name);
        let logic = !name.contains("add") && name.split('_').any(|w| LOGIC.iter().any(|l| w.contains(l)));
        match self.form {
            Vopc if name.ends_with("_f32") => FLOAT_COMPARE,
            Vopc => INT_COMPARE,
            Sopc => SCALAR_COMPARE,
            Sop1 | Sop2 | Sopk => SCALAR,
            _ => match name {
                "v_fma_f32" | "v_fmac_f32" => FUSED,
                "v_mul_legacy_f32" => LEGACY,
                "v_cndmask_b32" => SELECT,
                "v_readfirstlane_b32" => FIRST_LANE,
                "v_cvt_f16_f32" | "v_cvt_f32_f16" => HALF,
                "v_trunc_f32" | "v_ceil_f32" | "v_rndne_f32" | "v_floor_f32" => ROUND,
                _ if name.starts_with("v_cvt_") => CONVERT,
                _ if name.ends_with("_f32") && (name.contains("min") || name.contains("max")) => MIN_MAX,
                _ if name.ends_with("_f32") => FLOAT,
                _ if logic => BITS,
                _ => INT,
            },
        }
    }

    /// A float operation of two or three sources, which source modifiers apply to.
    pub(super) fn takes_modifiers(&self) -> bool {
        matches!(self.form, Vop2 | Vop3) && self.class() & (FLOAT | LEGACY | FUSED | MIN_MAX) != 0
    }

    pub(super) fn reads_scc(&self) -> bool {
        matches!(self.name, "s_cselect_b32" | "s_addc_u32" | "s_subb_u32")
    }

    /// A scalar instruction whose destination is a source too.
    pub(super) fn reads_dst(&self) -> bool {
        matches!(self.name, "s_bitset0_b32" | "s_bitset1_b32" | "s_addk_i32" | "s_mulk_i32")
    }

    /// As AMD's reference has it (and `ir.rs` `writes_scc`).
    pub(super) fn writes_scc(&self) -> bool {
        const KEEP: [&str; 16] = [
            "s_mov_b32", "s_movk_i32", "s_mulk_i32", "s_cselect_b32", "s_mul_i32", "s_mul_hi_u32", "s_mul_hi_i32", "s_bfm_b32", "s_brev_b32",
            "s_ff1_i32_b32", "s_flbit_i32_b32", "s_flbit_i32", "s_sext_i32_i8", "s_sext_i32_i16", "s_bitset0_b32", "s_bitset1_b32",
        ];
        self.scalar() && !KEEP.contains(&self.name)
    }
}

/// The data registers, and the dwords of the output a program may store to.
pub(super) const VGPRS: std::ops::RangeInclusive<u8> = 1..=8;
pub(super) const SGPRS: std::ops::RangeInclusive<u8> = 16..=19;
/// The SGPR masks of the spec generator's compares, selects and carries (a
/// pair each in a wave of 64), set at the start where a statement reads one.
pub(super) const MASK_SGPRS: [u8; 2] = [20, 22];
pub(super) const COLUMNS: usize = 13;
pub(super) const SCRATCH: u8 = 12;
/// Regions inside one another, and the statements a program may run.
const DEPTH: usize = 4;
const RUN: u64 = 1 << 16;

/// The assembler's registers: a VGPR for a scalar on its way to a store and
/// one for a load's offset; by depth, the SGPR pair of a saved EXEC, the
/// SGPR of a [`Stmt::Repeat`]'s count, the VGPRs of a [`Stmt::While`]'s
/// rounds and count.
const TEMP: u8 = 13;
const OFFSET: u8 = 14;
const SAVED: u32 = 40;
const COUNT: u32 = 48;
const ROUNDS: u8 = 16;

/// Bytes between two columns of a buffer (64 threads' dwords).
const COLUMN: u32 = 256;

/// The inline floats, by operand code from 240.
const FLOATS: [u32; 8] = [0x3F00_0000, 0xBF00_0000, 0x3F80_0000, 0xBF80_0000, 0x4000_0000, 0xC000_0000, 0x4080_0000, 0xC080_0000];

/// Whether an instruction's literal must hold `x`.
fn literal(x: u32) -> bool {
    !(x <= 64 || x >= 0xFFFF_FFF0 || FLOATS.contains(&x))
}

/// The operand code of `s`, and the literal it needs.
fn code(s: Src, lit: &mut Option<u32>) -> u32 {
    match s {
        Src::V(n) => v(n.into()),
        Src::S(n) => n.into(),
        Src::Imm(x) if x <= 64 => k(x),
        Src::Imm(x) if x >= 0xFFFF_FFF0 => minus(x.wrapping_neg()),
        Src::Imm(x) => match FLOATS.iter().position(|&f| f == x) {
            Some(at) => 240 + at as u32,
            None => {
                *lit = Some(x);
                LIT
            }
        },
    }
}

pub(super) fn inst(a: &mut Asm, i: &Inst) {
    let o = entry(i.op).expect("an instruction of the generator");
    let dst = u32::from(i.dst);
    if o.guard {
        return guarded(a, o, i);
    }
    if let (Sopk, Src::Imm(x)) = (o.form, i.src[0]) {
        a.sopk(o.code, dst, x as u16);
        return;
    }
    let mut lit = None;
    let c: Vec<u32> = i.src.iter().map(|&s| code(s, &mut lit)).collect();
    let src = |k: usize| c.get(k).copied().unwrap_or(0);
    // (VOP3: `abs` in bits 8 to 10 of the first word, the clamp in bit 15; the output modifier
    // in bits 27 and 28 of the second, `neg` in bits 29 to 31. VOP3B: the carry's SGPR in bits
    // 8 to 14, for `abs`.)
    let (vdst, neg) = (dst | u32::from(o.abs) << 8 | u32::from(o.clamp) << 15, u32::from(o.neg) << 11 | u32::from(o.omod) << 9);
    let carry = |out: u32| dst | out << 8 | u32::from(o.clamp) << 15;
    let mask = |vcc: bool| if vcc { VCC } else { 0 };
    let plain = !o.e64 && o.neg | o.abs == 0 && !o.clamp && o.omod == 0;
    // A second source that is no VGPR, or a modifier, takes the VOP3 encoding of the same opcode.
    match o.form {
        Vop2 if c[1] >= 256 && plain => a.vop2(o.code, dst, c[0], c[1] - 256),
        Vop2 if o.carries() => a.vop3(0x100 + o.code, carry(if o.sdst == 0 { VCC } else { o.sdst.into() }), c[0], c[1], neg | c.get(2).copied().unwrap_or(mask(o.reads_vcc()))),
        Vop2 => a.vop3(0x100 + o.code, vdst, c[0], c[1], neg | c.get(2).copied().unwrap_or(mask(o.reads_vcc()))),
        Vop1 if plain => a.vop1(o.code, dst, c[0]),
        Vop1 => a.vop3(0x180 + o.code, vdst, c[0], 0, neg),
        Vop3 if o.carries() => a.vop3(o.code, carry(if o.sdst == 0 { VCC } else { o.sdst.into() }), c[0], c[1], neg | src(2)),
        Vop3 => a.vop3(o.code, vdst, c[0], c[1], neg | src(2)),
        Vop3p => {
            let first = 0x33 << 26 | o.code << 16 | u32::from(o.clamp) << 15 | u32::from(o.half >> 2 & 1) << 14 | u32::from(o.high) << 11 | u32::from(o.abs) << 8 | dst;
            a.raw(&[first, c[0] | src(1) << 9 | src(2) << 18 | u32::from(o.half & 3) << 27 | u32::from(o.neg) << 29])
        }
        Vopc if c[1] >= 256 && plain => a.vopc(o.code, c[0], c[1] - 256),
        Vopc => a.vop3(o.code, if o.e64 { vdst } else { VCC }, c[0], c[1], neg),
        Sop2 => a.sop2(o.code, dst, c[0], c[1]),
        Sop1 => a.sop1(o.code, dst, c[0]),
        Sopc => a.sopc(o.code, c[0], c[1]),
        Sopk => unreachable!("checked by valid"),
    };
    if let Some(x) = lit {
        a.literal(x);
    }
}

fn plain(op: &'static str, dst: impl Into<u32>, src: &[Src]) -> Inst {
    Inst { op, dst: dst.into() as u8, src: src.to_vec() }
}

/// The opcodes of the mask operations, by wave size.
struct Masks {
    mov: u32,
    and: u32,
    or: u32,
    xor: u32,
    andn2: u32,
    saveexec: u32,
    or_saveexec: u32,
}

const MASKS: [Masks; 2] = [
    Masks { mov: 0x03, and: 0x0E, or: 0x10, xor: 0x12, andn2: 0x14, saveexec: 0x3C, or_saveexec: 0x3D },
    Masks { mov: 0x04, and: 0x0F, or: 0x11, xor: 0x13, andn2: 0x15, saveexec: 0x24, or_saveexec: 0x25 },
];

const V_CMP_LE_U32: u32 = 0xC3;
const S_CBRANCH_EXECNZ: u32 = 0x09;
const S_CBRANCH_SCC0: u32 = 0x04;
const S_CBRANCH_SCC1: u32 = 0x05;

/// A conversion to an integer behind its range guard ([`GUARDED`]): its
/// source brought into the range by `v_max_f32` and `v_min_f32` into its
/// destination, which it converts.
fn guarded(a: &mut Asm, o: &Op, i: &Inst) {
    let &(_, low, high) = GUARDED.iter().find(|g| g.0 == base(o.name)).expect("a guarded conversion");
    let d = Src::V(i.dst);
    inst(a, &plain("v_max_f32", i.dst, &[Src::Imm(low), i.src[0]]));
    inst(a, &plain("v_min_f32", i.dst, &[Src::Imm(high), d]));
    inst(a, &Inst { op: marked(o, Marks { guard: false, ..Marks::of(o) }).name, dst: i.dst, src: vec![d] });
}

/// The mask a region's compare writes: VCC, or the SGPR mask of its VOP3 form.
fn written_mask(cmp: &Inst) -> u32 {
    match entry(cmp.op).is_some_and(|o| o.e64) {
        true => cmp.dst.into(),
        false => VCC,
    }
}

fn block(a: &mut Asm, body: &[Stmt], m: &Masks, depth: usize) {
    for s in body {
        stmt(a, s, m, depth);
    }
}

fn stmt(a: &mut Asm, s: &Stmt, m: &Masks, depth: usize) {
    let d = depth as u32;
    let apart = |body: &[Stmt]| {
        let mut part = Asm::default();
        block(&mut part, body, m, depth + 1);
        part
    };
    match s {
        Stmt::Op(i) => inst(a, i),
        Stmt::Load { dst, index, column } => {
            a.vop2(V_AND_B32, OFFSET.into(), k(60), u32::from(*index));
            a.load((*dst).into(), OFFSET.into(), IN, COLUMN * u32::from(*column));
        }
        Stmt::Reload { dst } => {
            a.load((*dst).into(), AT, OUT, COLUMN * u32::from(SCRATCH));
        }
        Stmt::Uniform { dst, column, index } => {
            a.s_buffer_load_dword((*dst).into(), IN, COLUMN * u32::from(*column) + 4 * u32::from(*index));
        }
        Stmt::Store { src, column } => {
            let reg = match *src {
                Src::V(n) => n,
                src => {
                    inst(a, &plain("v_mov_b32", TEMP, &[src]));
                    TEMP
                }
            };
            a.store(reg.into(), AT, OUT, COLUMN * u32::from(*column));
        }
        Stmt::If { cmp, shape, then, els } => {
            let saved = SAVED + 2 * d;
            let side = |a: &mut Asm, body: &[Stmt]| {
                let body = apart(body);
                if *shape != Shape::Mask {
                    a.skip(S_CBRANCH_EXECZ, body.len() as i32);
                }
                a.append(body);
            };
            match shape {
                Shape::Cmpx => {
                    a.sop1(m.mov, saved, EXEC);
                    inst(a, cmp);
                }
                _ => {
                    inst(a, cmp);
                    a.sop1(m.saveexec, saved, written_mask(cmp));
                }
            }
            if *shape == Shape::Flip {
                a.sop2(m.xor, saved, EXEC, saved);
            }
            side(a, then);
            match (els, shape) {
                (Some(els), Shape::Flip) => {
                    a.sop1(m.or_saveexec, saved, saved).sop2(m.xor, EXEC, EXEC, saved);
                    side(a, els);
                }
                (Some(els), _) => {
                    a.sop2(m.andn2, EXEC, saved, EXEC);
                    side(a, els);
                }
                (None, _) => {}
            }
            match shape {
                Shape::Flip => a.sop2(m.or, EXEC, EXEC, saved),
                _ => a.sop1(m.mov, EXEC, saved),
            };
        }
        Stmt::Branch { cmp, then, els } => {
            let (mut then, els) = (apart(then), apart(els));
            if els.len() > 0 {
                then.skip(S_BRANCH, els.len() as i32);
            }
            inst(a, cmp);
            a.skip(S_CBRANCH_SCC0, then.len() as i32);
            a.append(then).append(els);
        }
        Stmt::Repeat { trips, body } => {
            let count = COUNT + d;
            a.sop1(S_MOV_B32, count, k(0));
            let head = a.len() as i32;
            block(a, body, m, depth + 1);
            inst(a, &plain("s_add_u32", count, &[Src::S(count as u8), Src::Imm(1)]));
            inst(a, &plain("s_cmp_lt_u32", 0u32, &[Src::S(count as u8), Src::Imm(*trips)]));
            a.skip(S_CBRANCH_SCC1, head - a.len() as i32 - 1);
        }
        Stmt::While { count, mask, last: true, body } => {
            let (saved, rounds, counted) = (SAVED + 2 * d, ROUNDS + 2 * depth as u8, ROUNDS + 2 * depth as u8 + 1);
            inst(a, &plain("v_and_b32", rounds, &[Src::Imm(*mask), Src::V(*count)]));
            a.vop1(V_MOV_B32, counted.into(), k(0)).sop1(m.mov, saved, k(0));
            let head = a.len() as i32;
            block(a, body, m, depth + 1);
            a.vop2(V_ADD_NC_U32, counted.into(), k(1), counted.into()).vopc(V_CMP_LE_U32, v(rounds.into()), counted.into());
            a.sop2(m.or, saved, VCC, saved).sop2(m.andn2, EXEC, EXEC, saved);
            a.skip(S_CBRANCH_EXECNZ, head - a.len() as i32 - 1);
            a.sop2(m.or, EXEC, EXEC, saved);
        }
        Stmt::While { count, mask, last: false, body } => {
            let (saved, rounds, counted) = (SAVED + 2 * d, ROUNDS + 2 * depth as u8, ROUNDS + 2 * depth as u8 + 1);
            inst(a, &plain("v_and_b32", rounds, &[Src::Imm(*mask), Src::V(*count)]));
            a.vop1(V_MOV_B32, counted.into(), k(0)).sop1(m.mov, saved, EXEC);
            let mut l = Asm::default();
            l.label("head").vopc(V_CMP_GT_U32, v(rounds.into()), counted.into());
            l.sop2(m.and, EXEC, EXEC, VCC).branch(S_CBRANCH_EXECZ, "done");
            for s in body {
                match s {
                    Stmt::Break(cmp) => {
                        inst(&mut l, cmp);
                        l.sop2(m.andn2, EXEC, EXEC, VCC).branch(S_CBRANCH_EXECZ, "done");
                    }
                    s => stmt(&mut l, s, m, depth + 1),
                }
            }
            l.vop2(V_ADD_NC_U32, counted.into(), k(1), counted.into()).branch(S_BRANCH, "head").label("done");
            a.append(l).sop1(m.mov, EXEC, saved);
        }
        Stmt::Break(_) => unreachable!("checked by valid"),
    }
}

/// The case's whole console program.
pub(super) fn assemble(case: &Case) -> Vec<u8> {
    assemble_with(case, |_| {})
}

/// [`assemble`], with what `tail` writes behind the body.
pub(super) fn assemble_with(case: &Case, tail: impl FnOnce(&mut Asm)) -> Vec<u8> {
    assert!(valid(&case.body), "a program the assembler does not take");
    emit(&case.body, case.wave64, tail)
}

/// The VGPR a modified source is moved to in [`reference`], by its place.
const MODIFIED: u8 = 9;

/// The case's console program as the console interpreter runs it: a fused
/// product rounded once, as the console does, or, not `fused`, as a product
/// rounded then a sum (`v_mad_f32`, `v_mac_f32`: the host's FMad unfused, as
/// `dxil.rs` runs it, a choice the host has where the translation emits
/// FMad); a modified source moved to a
/// VGPR of its own, its sign bit cleared (`|x|`), then flipped (`-x`), or,
/// `by_sub`, `-x` as `-0 - x`: the translation's form (`lower.rs` `fsrc`),
/// the same but for the sign of a NaN. The same code as [`assemble`]'s for
/// a program of neither.
pub(super) fn reference(case: &Case, by_sub: bool, fused: bool) -> Vec<u8> {
    assert!(valid(&case.body), "a program the assembler does not take");
    emit(&plainly(&case.body, by_sub, fused), case.wave64, |_| {})
}

fn plainly(body: &[Stmt], by_sub: bool, fused: bool) -> Vec<Stmt> {
    let list = |l: &[Stmt]| plainly(l, by_sub, fused);
    body.iter()
        .flat_map(|s| match s {
            Stmt::Op(i) => unfused(i, by_sub, fused),
            Stmt::If { cmp, shape, then, els } => vec![Stmt::If { cmp: cmp.clone(), shape: *shape, then: list(then), els: els.as_deref().map(list) }],
            Stmt::Branch { cmp, then, els } => vec![Stmt::Branch { cmp: cmp.clone(), then: list(then), els: list(els) }],
            Stmt::Repeat { trips, body } => vec![Stmt::Repeat { trips: *trips, body: list(body) }],
            Stmt::While { count, mask, last, body } => vec![Stmt::While { count: *count, mask: *mask, last: *last, body: list(body) }],
            s => vec![s.clone()],
        })
        .collect()
}

fn unfused(i: &Inst, by_sub: bool, fused: bool) -> Vec<Stmt> {
    let o = entry(i.op).expect("an instruction of OPS");
    let op = match base(i.op) {
        "v_fma_f32" if !fused => "v_mad_f32",
        "v_fmac_f32" if !fused => "v_mac_f32",
        name => name,
    };
    let mut out = Vec::new();
    let mut src = i.src.clone();
    for (k, s) in src.iter_mut().enumerate().filter(|(k, _)| (o.neg | o.abs) >> k & 1 != 0) {
        let t = MODIFIED + k as u8;
        out.push(Stmt::Op(plain("v_mov_b32", t, &[*s])));
        if o.abs >> k & 1 != 0 {
            out.push(Stmt::Op(plain("v_and_b32", t, &[Src::Imm(0x7FFF_FFFF), Src::V(t)])));
        }
        if o.neg >> k & 1 != 0 {
            out.push(Stmt::Op(plain(if by_sub { "v_sub_f32" } else { "v_xor_b32" }, t, &[Src::Imm(0x8000_0000), Src::V(t)])));
        }
        *s = Src::V(t);
    }
    out.push(Stmt::Op(Inst { op: entry(op).expect("an instruction of OPS").name, dst: i.dst, src }));
    out
}

/// Whether a statement of `body` is a fused product, or has a source negated.
pub(super) fn has(body: &[Stmt], what: impl Fn(&Op) -> bool + Copy) -> bool {
    body.iter().any(|s| match s {
        Stmt::Op(i) => entry(i.op).is_some_and(what),
        Stmt::If { then, els, .. } => has(then, what) || els.as_deref().is_some_and(|l| has(l, what)),
        Stmt::Branch { then, els, .. } => has(then, what) || has(els, what),
        Stmt::Repeat { body, .. } | Stmt::While { body, .. } => has(body, what),
        _ => false,
    })
}

/// Every instruction of `body`, the heads of its regions and loops' exits too.
pub(super) fn instructions(body: &[Stmt]) -> Vec<&Inst> {
    let mut out = Vec::new();
    for s in body {
        match s {
            Stmt::Op(i) | Stmt::Break(i) => out.push(i),
            Stmt::If { cmp, then, els, .. } => {
                out.push(cmp);
                out.extend(instructions(then));
                out.extend(instructions(els.as_deref().unwrap_or(&[])));
            }
            Stmt::Branch { cmp, then, els } => {
                out.push(cmp);
                out.extend(instructions(then));
                out.extend(instructions(els));
            }
            Stmt::Repeat { body, .. } | Stmt::While { body, .. } => out.extend(instructions(body)),
            _ => {}
        }
    }
    out
}

/// Whether `body` has what the spec generator alone makes, which `console.rs`
/// does not run: an instruction of the table it does not know, a mark beyond
/// `neg` and `abs`, a compare to an SGPR mask or to EXEC at a region's head.
pub(super) fn spec_only(body: &[Stmt]) -> bool {
    let beyond = |o: &Op| !OPS.iter().any(|p| p.name == base(o.name)) || Marks::of(o) != Marks { neg: o.neg, abs: o.abs, ..Marks::default() };
    let head = |cmp: &Inst| entry(cmp.op).is_some_and(beyond);
    has(body, beyond)
        || body.iter().any(|s| match s {
            Stmt::If { cmp, shape, then, els } => *shape == Shape::Cmpx || head(cmp) || spec_only(then) || els.as_deref().is_some_and(spec_only),
            Stmt::Branch { cmp, then, els } => head(cmp) || spec_only(then) || spec_only(els),
            Stmt::Repeat { body, .. } | Stmt::While { body, .. } => spec_only(body),
            Stmt::Break(cmp) => head(cmp),
            Stmt::Uniform { .. } => true,
            _ => false,
        })
}

fn emit(body: &[Stmt], wave64: bool, tail: impl FnOnce(&mut Asm)) -> Vec<u8> {
    let m = &MASKS[usize::from(wave64)];
    let mut a = Asm::default();
    // (s5 holds the group id until here; the table's address is s[4:5])
    a.sop1(S_MOV_B32, 5, k(0));
    a.s_load_dwordx4(OUT, 4, 0).s_load_dwordx4(IN, 4, 32);
    a.vop2(V_LSHLREV_B32, AT, k(2), 0);
    for n in 0..3 {
        a.load(1 + n, AT, IN, COLUMN * n).vop1(V_MOV_B32, 4 + n, v(1 + n));
    }
    a.vop1(V_MOV_B32, 7, k(0)).vop1(V_MOV_B32, 8, v(0));
    // The assembler's own VGPRs: a write under a mask keeps the other lanes' dwords.
    for reg in [TEMP, OFFSET].into_iter().chain(ROUNDS..ROUNDS + 2 * DEPTH as u8) {
        a.vop1(V_MOV_B32, reg.into(), k(0));
    }
    for n in 0..4 {
        a.sop1(S_MOV_B32, 16 + n, n);
    }
    a.sopc(entry("s_cmp_lg_u32").expect("in OPS").code, 0, 1).vopc(V_CMP_LT_U32, v(1), 2);
    // The SGPR masks, where a statement reads one.
    if has(body, |o| o.mask_source().is_some()) {
        a.vop3(V_CMP_GT_U32, MASK_SGPRS[0].into(), v(2), v(3), 0).vop3(V_CMP_LT_U32, MASK_SGPRS[1].into(), v(3), v(1), 0);
    }
    block(&mut a, body, m, 0);
    tail(&mut a);
    a.finish()
}

/// Whether `body` is a program of the kind the module's start describes.
pub(super) fn valid(body: &[Stmt]) -> bool {
    listed(body, 0, false) && run(body) <= RUN
}

/// The most statements a lane runs.
fn run(body: &[Stmt]) -> u64 {
    body.iter().fold(0u64, |n, s| {
        n.saturating_add(match s {
            Stmt::If { then, els, .. } => 1 + run(then) + els.as_deref().map_or(0, run),
            Stmt::Branch { then, els, .. } => 1 + run(then).max(run(els)),
            Stmt::Repeat { trips, body } => u64::from(*trips).max(1).saturating_mul(1 + run(body)),
            Stmt::While { mask, body, .. } => (u64::from(*mask) + 1).saturating_mul(1 + run(body)),
            _ => 1,
        })
    })
}

fn listed(body: &[Stmt], depth: usize, in_while: bool) -> bool {
    let inner = |b: &[Stmt]| depth + 1 < DEPTH && listed(b, depth + 1, false);
    body.iter().all(|s| match s {
        Stmt::Op(i) => well_formed(i) && entry(i.op).is_some_and(|o| !o.cmpx()),
        Stmt::Load { dst, index, column } => VGPRS.contains(dst) && *index <= *VGPRS.end() && *column < 3,
        Stmt::Reload { dst } => VGPRS.contains(dst),
        Stmt::Uniform { dst, column, index } => SGPRS.contains(dst) && *column < 3 && *index < 64,
        Stmt::Store { src, column } => source(*src, false) && usize::from(*column) < COLUMNS,
        Stmt::If { cmp, shape, then, els } => compare(cmp, Vopc) && head(cmp, *shape) && inner(then) && els.as_deref().is_none_or(inner),
        Stmt::Branch { cmp, then, els } => compare(cmp, Sopc) && inner(then) && inner(els),
        Stmt::Repeat { body, .. } => inner(body),
        Stmt::While { count, last, body, .. } => *count <= *VGPRS.end() && depth + 1 < DEPTH && listed(body, depth + 1, !last),
        Stmt::Break(cmp) => in_while && compare(cmp, Vopc) && entry(cmp.op).is_some_and(|o| o.writes_vcc()),
    })
}

/// A compare to EXEC heads a [`Shape::Cmpx`] region and no other.
fn head(cmp: &Inst, shape: Shape) -> bool {
    entry(cmp.op).is_some_and(|o| o.cmpx() == (shape == Shape::Cmpx))
}

fn compare(i: &Inst, form: Form) -> bool {
    well_formed(i) && entry(i.op).is_some_and(|o| o.form == form)
}

/// A source the encoding has: a scalar instruction reads no VGPR.
fn source(s: Src, scalar: bool) -> bool {
    match s {
        Src::V(n) => !scalar && n <= *VGPRS.end(),
        Src::S(n) => n < 4 || SGPRS.contains(&n),
        Src::Imm(_) => true,
    }
}

fn well_formed(i: &Inst) -> bool {
    let Some(o) = entry(i.op) else { return false };
    let dst = match o.dst() {
        Some('v') => VGPRS.contains(&i.dst),
        Some('m') => MASK_SGPRS.contains(&i.dst),
        Some(_) => SGPRS.contains(&i.dst),
        None => i.dst == 0,
    };
    // An instruction has one literal.
    let literals: Vec<u32> = i.src.iter().filter_map(|s| match *s {
        Src::Imm(x) if literal(x) => Some(x),
        _ => None,
    }).collect();
    let mask = o.mask_source();
    let at = |k: usize, s: Src| match Some(k) == mask {
        true => matches!(s, Src::S(n) if MASK_SGPRS.contains(&n)),
        false => source(s, o.scalar()),
    };
    // (a compare to EXEC in its VOPC form only; no literal in VOP3P)
    let shape = (!o.cmpx() || matches!(i.src.get(1), Some(Src::V(_)))) && (o.form != Vop3p || literals.is_empty()) && (!o.guard || literals.is_empty());
    let sources = match o.form {
        Sopk => matches!(i.src[..], [Src::Imm(x)] if x <= 0xFFFF),
        _ => i.src.len() == o.sources + usize::from(mask.is_some()) && i.src.iter().enumerate().all(|(k, &s)| at(k, s)) && literals.windows(2).all(|w| w[0] == w[1]) && shape,
    };
    dst && sources
}

/// Dwords an operand is drawn from: counts around a dword's width, the
/// integers' extremes, zeros, infinities, NaNs (quiet, signalling, with a
/// payload), denormals, the least normal, floats at the edges of f16, a
/// bit field (`s_bfe_u32`: 8 bits from bit 4) and patterns.
const POOL: [u32; 40] = [
    0, 1, 2, 3, 4, 7, 8, 16, 24, 31, 32, 33, 63, 64, 0xFFFF_FFFF, 0xFFFF_FFF0, 0x8000_0000, 0x7F80_0000, 0xFF80_0000, 0x7FC0_0000,
    0x7F80_0001, 0xFFC1_2345, 1, 0x007F_FFFF, 0x8000_0001, 0x0080_0000, 0x3F80_0000, 0xBF80_0000, 0x3F00_0000, 0x4000_0000, 0x7F7F_FFFF,
    0x7FFF_FFFF, 0x477F_F000, 0x3300_0000, 0x00FF_FFFF, 0x0001_0000, 0x0008_0004, 0xAAAA_AAAA, 0x1234_5678, 0x0000_FFFF,
];

/// One seed in this many reads scalars the console writes for the wave
/// under a branch only some lanes take.
pub(super) const WAVE_SCALARS: u64 = 8;

/// One seed in this many (those that leave 1, which no file of the corpus
/// has) starts with [`Gen::known_products`].
pub(super) const KNOWN: u64 = 5;

/// The scalars every lane holds alike, as bits: `s16` to `s19`, then SCC,
/// VCC and the SGPR masks.
const SCC: u8 = 1 << 4;
const VCC_BIT: u8 = 1 << 5;
const EVERY: u8 = 0xFF;

/// The bit of SGPR `n` among the scalars every lane holds alike.
fn bit(n: u8) -> u8 {
    match n {
        16..=19 => 1 << (n - 16),
        _ => MASK_SGPRS.iter().position(|&m| m == n).map_or(0, |k| 1 << (6 + k)),
    }
}

/// Which scalars every lane holds alike at a place of a program, in the
/// translation as on the console: the root constants always; one written
/// since the last region some lanes skipped that wrote it (`ok`). `dirty`
/// are those written since the region around the place began.
#[derive(Clone, Copy)]
struct Alike {
    ok: u8,
    dirty: u8,
}

impl Alike {
    fn wrote(&mut self, bits: u8) {
        self.ok |= bits;
        self.dirty |= bits;
    }

    /// A mask operation leaves in SCC whether any lane is left: not each
    /// lane's own answer.
    fn masked(&mut self) {
        self.ok &= !SCC;
        self.dirty |= SCC;
    }

    fn holds(&self, s: Src) -> bool {
        !matches!(s, Src::S(n) if n >= 16 && self.ok & bit(n) == 0)
    }

    /// Takes `i`'s writes; whether what it read was every lane's.
    fn inst(&mut self, i: &Inst) -> bool {
        let o = entry(i.op).expect("an instruction of the generator");
        let fine = i.src.iter().all(|&s| self.holds(s))
            && (!o.reads_scc() || self.ok & SCC != 0)
            && (!o.reads_vcc() || self.ok & VCC_BIT != 0)
            && (!o.reads_dst() || self.holds(Src::S(i.dst)));
        let dst = if matches!(o.dst(), Some('s' | 'm')) { bit(i.dst) } else { 0 };
        self.wrote(dst | bit(o.sdst) | if o.writes_scc() { SCC } else { 0 } | if o.writes_vcc() { VCC_BIT } else { 0 });
        fine
    }

    /// A region some lanes skip: what `inside` writes is not every lane's
    /// behind it.
    fn skipped<T>(&mut self, inside: impl FnOnce(&mut Self) -> T) -> T {
        let (ok, dirty) = (self.ok, std::mem::take(&mut self.dirty));
        let out = inside(self);
        self.ok = ok & !self.dirty;
        self.dirty |= dirty;
        out
    }

    /// Whether every statement of `body` reads only what every lane holds.
    fn list(&mut self, body: &[Stmt]) -> bool {
        let mut fine = true;
        for s in body {
            fine &= match s {
                Stmt::Op(i) => self.inst(i),
                Stmt::Load { .. } | Stmt::Reload { .. } => true,
                Stmt::Uniform { dst, .. } => {
                    self.wrote(bit(*dst));
                    true
                }
                Stmt::Store { src, .. } => self.holds(*src),
                Stmt::If { cmp, shape, then, els } => {
                    let mut fine = self.inst(cmp);
                    for side in std::iter::once(then).chain(els) {
                        self.masked();
                        fine &= if *shape == Shape::Mask { self.list(side) } else { self.skipped(|a| a.list(side)) };
                    }
                    // (the last mask operation's SCC, where it is not `s_mov`)
                    self.masked();
                    fine
                }
                Stmt::Branch { cmp, then, els } => {
                    let fine = self.inst(cmp);
                    let mut other = *self;
                    let fine = fine & self.list(then) & other.list(els);
                    (self.ok, self.dirty) = (self.ok & other.ok, self.dirty | other.dirty);
                    fine
                }
                Stmt::Repeat { body, .. } => {
                    let fine = self.round(|a| a.list(body));
                    self.wrote(SCC);
                    fine
                }
                Stmt::While { last: false, body, .. } => {
                    self.before_while();
                    let fine = self.skipped(|a| a.round(|a| a.list(body)));
                    self.after_while(body);
                    fine
                }
                Stmt::While { last: true, body, .. } => {
                    let fine = self.skipped(|a| {
                        a.round(|a| {
                            let fine = a.list(body);
                            a.after_round();
                            fine
                        })
                    });
                    self.after_loop();
                    fine
                }
                Stmt::Break(cmp) => {
                    let fine = self.inst(cmp);
                    self.masked();
                    fine
                }
            };
        }
        fine
    }

    /// A loop that tests first: the head's compare holds in every lane of
    /// the body.
    fn before_while(&mut self) {
        self.wrote(VCC_BIT);
        self.masked();
    }

    /// Behind it the head's compare holds in no lane: but a lane that left
    /// by a `break` has that compare's bit in the translation, where the
    /// console has the last head's.
    fn after_while(&mut self, body: &[Stmt]) {
        match body.iter().any(|s| matches!(s, Stmt::Break(_))) {
            true => (self.ok, self.dirty) = (self.ok & !VCC_BIT, self.dirty | VCC_BIT),
            false => self.wrote(VCC_BIT),
        }
    }

    /// A loop that tests last: its compare holds in no lane that goes round
    /// again; behind the loop it is the last round's on the console and
    /// each lane's own last in the translation.
    fn after_round(&mut self) {
        self.wrote(VCC_BIT);
        self.masked();
    }

    fn after_loop(&mut self) {
        self.ok &= !VCC_BIT;
        self.dirty |= VCC_BIT;
        self.masked();
    }

    /// A loop's body, from a start whose scalars are every lane's at its
    /// end too: the next round reads them. (The lanes in a loop lanes leave
    /// have all run every round before: what the body writes is not every
    /// lane's only behind the loop, [`Self::skipped`] around this.)
    fn round(&mut self, body: impl Fn(&mut Self) -> bool) -> bool {
        loop {
            let mut after = *self;
            let fine = body(&mut after);
            if self.ok & !after.ok == 0 {
                *self = after;
                return fine;
            }
            self.ok &= after.ok;
        }
    }
}

/// Whether every lane holds alike each scalar the program reads: none is
/// the wave's alone (written under a branch some lanes skipped, or left by
/// a mask operation).
pub(super) fn alike(body: &[Stmt]) -> bool {
    Alike { ok: EVERY, dirty: 0 }.list(body)
}

/// Whether a `branch` of the program has nothing on either side: a
/// conditional branch to the next instruction, which no compiler writes
/// and the generator does not make. The translator made an ill-formed
/// module of one (the corpus has it, mended).
pub(super) fn hollow(body: &[Stmt]) -> bool {
    body.iter().any(|s| match s {
        Stmt::Branch { then, els, .. } => then.is_empty() && els.is_empty() || hollow(then) || hollow(els),
        Stmt::If { then, els, .. } => hollow(then) || els.as_deref().is_some_and(hollow),
        Stmt::Repeat { body, .. } | Stmt::While { body, .. } => hollow(body),
        _ => false,
    })
}

struct Gen {
    rng: Rng,
    features: Features,
    wave_scalars: bool,
    /// Statements still to make.
    left: u32,
    a: Alike,
    /// The VGPR written last.
    last: u8,
    /// The instructions, loads and stores made so far, to make again.
    made: Vec<Stmt>,
    /// The spec generator's: instructions from the pool (`pool.rs`).
    spec: bool,
}

/// The conversions to integers, by the range their source is brought into
/// first (`v_max_f32` then `v_min_f32`): the host may choose the result of a
/// float out of an integer's range (`dxil.rs` makes it undefined, D3D
/// saturates), and its negation stays in range.
const GUARDED: [(&str, u32, u32); 4] =
    [("v_cvt_i32_f32", 0xCEFF_FFFF, 0x4EFF_FFFF), ("v_cvt_flr_i32_f32", 0xCEFF_FFFF, 0x4EFF_FFFF), ("v_cvt_rpi_i32_f32", 0xCEFF_FFFF, 0x4EFF_FFFF), ("v_cvt_u32_f32", 0xBF00_0000, 0x4F7F_FFFF)];

/// What a spec compare writes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum To {
    Vcc,
    Mask,
    Any,
}

impl Gen {
    /// A compare to VCC: what a select, a carry in and a loop's exit read.
    fn vcc_compare(&mut self) -> Inst {
        match self.spec {
            true => self.spec_compare(Vopc, To::Vcc),
            false => self.compare(Vopc),
        }
    }

    fn weighted(&mut self, list: &[&'static super::pool::Template]) -> &'static super::pool::Template {
        let total: u32 = list.iter().map(|t| t.weight).sum();
        let mut at = self.rng.below(total);
        for t in list {
            if at < t.weight {
                return t;
            }
            at -= t.weight;
        }
        list[0]
    }

    /// `o` with modifiers drawn where they apply: source modifiers, the clamp
    /// and the output modifier on a VOP3 form, halves of `v_fma_mix_f32`, the
    /// SGPR mask of a carry's VOP3 form.
    fn spec_marks(&mut self, o: &'static Op) -> &'static Op {
        let (source, output) = super::pool::modifiers(base(o.name));
        let mut m = Marks::of(o);
        if o.carries() && (o.e64 || o.form == Vop3) {
            m.sdst = self.rng.pick(&[0, MASK_SGPRS[0], MASK_SGPRS[1]]);
        }
        m.guard = GUARDED.iter().any(|g| g.0 == base(o.name));
        if o.e64 || matches!(o.form, Vop3 | Vop3p) {
            let all = 1u32 << o.sources;
            // (one kind of modifier at a time most often, as the validated forms have them)
            let kind = self.rng.below(100);
            if source && !(30..90).contains(&kind) {
                (m.neg, m.abs) = (self.rng.below(all) as u8, self.rng.below(all) as u8);
            }
            if base(o.name) == "v_cvt_u32_f32" {
                m.neg = 0;
            }
            m.clamp = output && ((30..45).contains(&kind) || kind >= 95);
            m.omod = if output && ((45..65).contains(&kind) || (90..95).contains(&kind)) { 1 + self.rng.below(3) as u8 } else { 0 };
            if o.form == Vop3p {
                m.half = self.rng.below(all) as u8;
                m.high = m.half & self.rng.below(all) as u8;
            }
        }
        if m == Marks::of(o) { o } else { marked(o, m) }
    }

    /// The sources of a spec instruction: as [`Self::sources`] draws them,
    /// half the constants and some registers made the instruction's special
    /// values (`pool.rs`); a VGPR second source of a VOP2 or VOPC form most
    /// often (of a compare to EXEC always); the SGPR mask it reads.
    fn spec_sources(&mut self, o: &Op, specials: &[u32]) -> Vec<Src> {
        let mut src = self.sources(o);
        // (the validated forms' own shape, a scalar first and registers behind, one time in six)
        if !o.scalar() && self.rng.chance(16) {
            src = (0..o.sources).map(|k| if k == 0 { Src::S(self.sgpr()) } else { Src::V(self.vgpr()) }).collect();
            return self.masked(o, src);
        }
        for s in src.iter_mut() {
            let special = !specials.is_empty() && self.rng.chance(if matches!(s, Src::Imm(_)) { 60 } else { 12 });
            if special {
                *s = Src::Imm(self.rng.pick(specials));
            }
        }
        let natural = !o.e64 && matches!(o.form, Vop2 | Vopc);
        if o.sources > 1 && (o.cmpx() || natural && self.rng.chance(85)) {
            src[1] = Src::V(self.vgpr());
        }
        let mut seen = None;
        for s in src.iter_mut() {
            let Src::Imm(x) = *s else { continue };
            if literal(x) && (o.form == Vop3p || seen.is_some_and(|y| y != x)) {
                *s = Src::Imm(self.rng.below(65));
            } else if literal(x) {
                seen = Some(x);
            }
        }
        self.masked(o, src)
    }

    /// `src` and, of an instruction that reads an SGPR mask, one every lane
    /// holds alike.
    fn masked(&mut self, o: &Op, mut src: Vec<Src>) -> Vec<Src> {
        if o.mask_source().is_some() {
            let ok: Vec<u8> = MASK_SGPRS.into_iter().filter(|&m| self.a.ok & bit(m) != 0).collect();
            src.push(Src::S(self.rng.pick(&ok)));
        }
        src
    }

    /// A compare of the pool to VCC, or (where `vcc` is not asked) to an
    /// SGPR mask; of `Sopc`, a scalar one.
    fn spec_compare(&mut self, form: Form, to: To) -> Inst {
        let pool = super::pool::pool();
        let list: Vec<&'static super::pool::Template> = match form {
            Sopc => pool.flags.iter().collect(),
            _ => pool.compares.iter().filter(|t| match to { To::Vcc => !t.op.e64, To::Mask => t.op.e64, To::Any => true }).collect(),
        };
        let t = self.weighted(&list);
        let o = self.spec_marks(t.op);
        let src = self.spec_sources(o, &t.specials);
        let dst = if o.dst() == Some('m') { self.rng.pick(&MASK_SGPRS) } else { 0 };
        let cmp = Inst { op: o.name, dst, src };
        self.a.inst(&cmp);
        self.made.push(Stmt::Op(cmp.clone()));
        cmp
    }

    /// A compare to EXEC, the head of a [`Shape::Cmpx`] region.
    fn spec_cmpx(&mut self) -> Inst {
        let list: Vec<&'static super::pool::Template> = super::pool::pool().cmpx.iter().collect();
        let t = self.weighted(&list);
        let cmp = Inst { op: t.op.name, dst: 0, src: self.spec_sources(t.op, &t.specials) };
        self.a.inst(&cmp);
        cmp
    }

    /// A masked region of the spec generator: the shapes of the others and
    /// the region a compare to EXEC heads.
    fn spec_region(&mut self, out: &mut Vec<Stmt>, depth: usize) {
        let features = self.features;
        let on = |f: u64| features.on(f);
        let shapes: Vec<Shape> = [(Shape::Mask, MASK), (Shape::If, IF), (Shape::Flip, FLIP), (Shape::Cmpx, IF), (Shape::Cmpx, MASK)].into_iter().filter(|(_, f)| on(*f)).map(|(s, _)| s).collect();
        let shape = self.rng.pick(&shapes);
        let cmp = if shape == Shape::Cmpx { self.spec_cmpx() } else { self.spec_compare(Vopc, To::Any) };
        let then = self.side(depth + 1, shape);
        let els = (self.rng.chance(50) && on(ELSE)).then(|| self.side(depth + 1, shape));
        self.a.masked();
        out.push(Stmt::If { cmp, shape, then, els });
    }

    /// An instruction of the pool by weight: a vector one, or one in five a
    /// scalar one; behind the compare it needs where the flag or mask it
    /// reads is not every lane's. A conversion to an integer carries its
    /// range guard ([`GUARDED`], the mark `guard`).
    fn pooled(&mut self, out: &mut Vec<Stmt>) {
        let pool = super::pool::pool();
        let list: Vec<&'static super::pool::Template> = if self.rng.chance(22) { pool.scalar.iter().collect() } else { pool.vector.iter().collect() };
        let t = self.weighted(&list);
        let o = self.spec_marks(t.op);
        if o.reads_scc() && self.a.ok & SCC == 0 {
            out.push(Stmt::Op(self.spec_compare(Sopc, To::Any)));
        }
        if o.reads_vcc() && self.a.ok & VCC_BIT == 0 {
            out.push(Stmt::Op(self.spec_compare(Vopc, To::Vcc)));
        }
        if o.mask_source().is_some() && MASK_SGPRS.iter().all(|&m| self.a.ok & bit(m) == 0) {
            let cmp = self.spec_compare(Vopc, To::Mask);
            out.push(Stmt::Op(cmp));
        }
        let mut src = self.spec_sources(o, &t.specials);
        let dst = match o.dst() {
            Some('v') => {
                self.last = self.vgpr();
                self.last
            }
            Some(_) => 16 + self.rng.below(4) as u8,
            None => 0,
        };
        if o.guard && matches!(src[0], Src::Imm(x) if literal(x)) {
            src[0] = Src::V(self.vgpr());
        }
        if !self.a.holds(Src::S(dst)) && o.reads_dst() {
            let first = Src::Imm(self.rng.pick(&POOL));
            self.statement(out, Inst { op: "s_mov_b32", dst, src: vec![first] });
        }
        self.statement(out, Inst { op: o.name, dst, src });
    }

    fn vgpr(&mut self) -> u8 {
        if self.rng.chance(30) { self.last } else { 1 + self.rng.below(8) as u8 }
    }

    /// A scalar every lane holds alike: a root constant, or data.
    fn sgpr(&mut self) -> u8 {
        let all: Vec<u8> = (0..4).chain(SGPRS.filter(|&s| self.a.holds(Src::S(s)))).collect();
        self.rng.pick(&all)
    }

    /// The sources of `o`: at most one literal, often a register twice.
    fn sources(&mut self, o: &Op) -> Vec<Src> {
        if o.form == Sopk {
            return vec![Src::Imm(self.rng.pick(&[1, 2, 5, 0x7FFF, 0x8000, 0xFFFF]))];
        }
        let mut src: Vec<Src> = Vec::new();
        for _ in 0..o.sources {
            let s = match (self.rng.below(100), o.scalar()) {
                (0..15, _) if !src.is_empty() => src[0],
                (0..70, true) | (65..78, false) => Src::S(self.sgpr()),
                (0..65, false) => Src::V(self.vgpr()),
                _ => Src::Imm(self.rng.pick(&POOL)),
            };
            let second = matches!(s, Src::Imm(x) if literal(x)) && src.iter().any(|p| matches!(*p, Src::Imm(y) if literal(y)));
            src.push(if second { Src::Imm(0) } else { s });
        }
        src
    }

    /// A compare of `form`: of a class that is on, where one is.
    fn compare(&mut self, form: Form) -> Inst {
        if self.spec {
            return self.spec_compare(form, To::Any);
        }
        let all: Vec<&Op> = OPS.iter().filter(|o| o.form == form).collect();
        let on: Vec<&Op> = all.iter().copied().filter(|o| self.features.on(o.class())).collect();
        let o = self.rng.pick(if on.is_empty() { &all } else { &on });
        let cmp = Inst { op: o.name, dst: 0, src: self.sources(o) };
        self.a.inst(&cmp);
        self.made.push(Stmt::Op(cmp.clone()));
        cmp
    }

    /// A statement made before, once more (into another VGPR, where it
    /// writes one): the same value twice, the same place read twice, a
    /// region's own compare behind its branch. None where it would read a
    /// scalar that is not every lane's here.
    fn again(&mut self) -> Option<Stmt> {
        let mut s = self.made.get(self.rng.below(self.made.len().max(1) as u32) as usize)?.clone();
        match &mut s {
            Stmt::Op(i) => {
                if entry(i.op).and_then(|o| o.dst()) == Some('v') {
                    i.dst = self.vgpr();
                    self.last = i.dst;
                }
                let mut after = self.a;
                if !after.inst(i) {
                    return None;
                }
                self.a = after;
            }
            Stmt::Load { dst, .. } | Stmt::Reload { dst } => {
                *dst = self.vgpr();
                self.last = *dst;
            }
            Stmt::Uniform { dst, .. } => self.a.wrote(bit(*dst)),
            _ => {}
        }
        Some(s)
    }

    /// Any instruction of a class that is on but a first-lane read: one in
    /// five a scalar one, where a scalar class is on; a fused product one
    /// vector instruction in eight, where they are on (as often as in the
    /// title's code: `results/06-opcodes.md`).
    fn any(&mut self) -> &'static Op {
        let scalar = self.rng.chance(22);
        let fused = !scalar && self.features.on(FUSED) && self.rng.chance(12);
        let of = |scalar: bool| -> Vec<&'static Op> {
            let on = |o: &Op| if fused { o.class() == FUSED } else { self.features.on(o.class()) };
            OPS.iter().filter(|o| o.scalar() == scalar && o.name != "v_readfirstlane_b32" && on(o)).collect()
        };
        let ops = match of(scalar) {
            ops if ops.is_empty() => of(!scalar),
            ops => ops,
        };
        self.rng.pick(&ops)
    }

    /// `o` with source modifiers, one at least.
    fn modifiers(&mut self, o: &Op) -> &'static Op {
        let all = 1 << o.sources;
        loop {
            let (neg, abs) = (self.rng.below(all) as u8, self.rng.below(all) as u8);
            if neg | abs != 0 {
                return modified(o, neg, abs);
            }
        }
    }

    /// The instruction `name`, behind the compare it needs where the flag
    /// it reads is not every lane's.
    fn op(&mut self, out: &mut Vec<Stmt>, name: &str) {
        let o = entry(name).expect("an instruction of OPS");
        if o.reads_scc() && self.a.ok & SCC == 0 {
            out.push(Stmt::Op(self.compare(Sopc)));
        }
        if o.reads_vcc() && self.a.ok & VCC_BIT == 0 {
            out.push(Stmt::Op(self.vcc_compare()));
        }
        let src = self.sources(o);
        let o = match self.features.on(MODIFIERS) && o.takes_modifiers() && self.rng.chance(30) {
            true => self.modifiers(o),
            false => o,
        };
        let dst = match o.dst() {
            Some('v') => {
                self.last = self.vgpr();
                self.last
            }
            Some(_) => 16 + self.rng.below(4) as u8,
            None => 0,
        };
        let i = Inst { op: o.name, dst, src };
        // (a destination read that is not every lane's: written first)
        if !self.a.holds(Src::S(dst)) && o.reads_dst() {
            let first = Src::Imm(self.rng.pick(&POOL));
            self.statement(out, Inst { op: "s_mov_b32", dst, src: vec![first] });
        }
        self.statement(out, i);
    }

    fn statement(&mut self, out: &mut Vec<Stmt>, i: Inst) {
        let fine = self.a.inst(&i);
        debug_assert!(fine, "{i:?} reads what is not every lane's");
        self.made.push(Stmt::Op(i.clone()));
        out.push(Stmt::Op(i));
    }

    /// Two to four legacy products, each of two factors ([`Self::factor`]) in
    /// neighbouring registers.
    fn known_products(&mut self, out: &mut Vec<Stmt>) {
        for _ in 0..2 + self.rng.below(3) {
            let first = self.vgpr();
            let src = vec![self.factor(out, first), self.factor(out, first % 8 + 1)];
            self.last = self.vgpr();
            self.statement(out, Inst { op: "v_mul_legacy_f32", dst: self.last, src });
        }
    }

    /// A factor made in `dst`, or one that needs no instruction. Certain of
    /// its sign and finite: a count (an integer made a float); never zero:
    /// a count plus a constant, the larger of a constant and a register (it
    /// may be infinite); nothing certain: a signed count, a register as it
    /// is; and a constant of either sign.
    fn factor(&mut self, out: &mut Vec<Stmt>, dst: u8) -> Src {
        let from = Src::V(self.vgpr());
        let k = Src::Imm(self.rng.pick(&[0x3F00_0000, 0x3F80_0000, 0x4000_0000, 0x4080_0000]));
        let made = match self.rng.below(8) {
            0 => return from,
            1 => return Src::Imm(self.rng.pick(&FLOATS)),
            2 => vec![plain("v_cvt_f32_i32", dst, &[from])],
            3 => vec![plain("v_max_f32", dst, &[k, from])],
            4 => vec![plain("v_cvt_f32_u32", dst, &[from]), plain("v_add_f32", dst, &[k, Src::V(dst)])],
            5 => vec![plain(self.rng.pick(&["v_cvt_f32_ubyte0", "v_cvt_f32_ubyte2"]), dst, &[from])],
            _ => vec![plain("v_cvt_f32_u32", dst, &[from])],
        };
        made.into_iter().for_each(|i| self.statement(out, i));
        Src::V(dst)
    }

    /// A side of a masked region.
    fn side(&mut self, depth: usize, shape: Shape) -> Vec<Stmt> {
        let most = 1 + self.rng.below(5);
        self.a.masked();
        if shape == Shape::Mask {
            return self.list(depth, most, false);
        }
        self.region(|g| g.list(depth, most, false))
    }

    /// [`Alike::skipped`] around what `inside` makes.
    fn region(&mut self, inside: impl FnOnce(&mut Self) -> Vec<Stmt>) -> Vec<Stmt> {
        let (ok, dirty) = (self.a.ok, std::mem::take(&mut self.a.dirty));
        let body = inside(self);
        self.a.ok = ok & !self.a.dirty;
        self.a.dirty |= dirty;
        body
    }

    /// A loop's list ([`Alike::round`]): made again, with fewer scalars to
    /// read, until those it reads at its start are every lane's at its end
    /// (`tested` there, where the loop tests last).
    fn round(&mut self, depth: usize, breaks: bool, tested: bool) -> Vec<Stmt> {
        loop {
            let (rng, left, a, last) = (self.rng.clone(), self.left, self.a, self.last);
            let most = 1 + self.rng.below(5);
            let body = self.list(depth, most, breaks);
            if tested {
                self.a.after_round();
            }
            if a.ok & !self.a.ok == 0 || self.wave_scalars {
                return body;
            }
            (self.rng, self.left, self.a, self.last) = (rng, left, Alike { ok: a.ok & self.a.ok, ..a }, last);
        }
    }

    /// Up to `most` statements, one at least (a branch over nothing is no
    /// code a compiler writes, [`hollow`]); `breaks` in a loop lanes leave.
    fn list(&mut self, depth: usize, most: u32, breaks: bool) -> Vec<Stmt> {
        let mut out = Vec::new();
        for n in 0..most {
            if self.left == 0 && n > 0 {
                break;
            }
            self.left = self.left.saturating_sub(1);
            if self.wave_scalars {
                self.a.ok = EVERY;
            }
            let nest = depth + 1 < DEPTH;
            let features = self.features;
            let on = |f: u64| features.on(f);
            match self.rng.below(100) {
                0..10 if nest && on(MASK | IF | FLIP) && self.spec => self.spec_region(&mut out, depth),
                0..10 if nest && on(MASK | IF | FLIP) => {
                    let cmp = self.compare(Vopc);
                    let shapes: Vec<Shape> = [(Shape::Mask, MASK), (Shape::If, IF), (Shape::If, IF), (Shape::Flip, FLIP), (Shape::Flip, FLIP)]
                        .into_iter()
                        .filter(|(_, f)| on(*f))
                        .map(|(s, _)| s)
                        .collect();
                    let shape = self.rng.pick(&shapes);
                    let then = self.side(depth + 1, shape);
                    let els = (self.rng.chance(50) && on(ELSE)).then(|| self.side(depth + 1, shape));
                    self.a.masked();
                    out.push(Stmt::If { cmp, shape, then, els });
                }
                10..15 if nest && on(BRANCH) => {
                    let cmp = self.compare(Sopc);
                    let (before, most) = (self.a, 1 + self.rng.below(4));
                    let then = self.list(depth + 1, most, false);
                    let after = std::mem::replace(&mut self.a, before);
                    let els = if self.rng.chance(60) { self.list(depth + 1, most, false) } else { Vec::new() };
                    self.a = Alike { ok: self.a.ok & after.ok, dirty: self.a.dirty | after.dirty };
                    out.push(Stmt::Branch { cmp, then, els });
                }
                15..19 if nest && on(REPEAT) => {
                    let body = self.round(depth + 1, false, false);
                    self.a.wrote(SCC);
                    out.push(Stmt::Repeat { trips: 1 + self.rng.below(4), body });
                }
                19..25 if nest && on(WHILE | LOOP) => {
                    let (count, mask, drawn) = (self.vgpr(), self.rng.pick(&[1, 3, 3, 7]), self.rng.chance(45));
                    let last = !on(WHILE) || drawn && on(LOOP);
                    if !last {
                        self.a.before_while();
                    }
                    let body = self.region(|g| g.round(depth + 1, !last, last));
                    match last {
                        true => self.a.after_loop(),
                        false => self.a.after_while(&body),
                    }
                    out.push(Stmt::While { count, mask, last, body });
                }
                38..42 if breaks && on(BREAK) => {
                    let cmp = self.vcc_compare();
                    self.a.masked();
                    out.push(Stmt::Break(cmp));
                }
                25..34 if self.spec && on(LOAD) && self.rng.chance(30) => {
                    let dst = 16 + self.rng.below(4) as u8;
                    let s = Stmt::Uniform { dst, column: self.rng.below(3) as u8, index: self.rng.below(64) as u8 };
                    self.a.wrote(bit(dst));
                    self.made.push(s.clone());
                    out.push(s);
                }
                25..34 if on(LOAD | RELOAD) => {
                    self.last = self.vgpr();
                    let k = self.rng.below(9);
                    let s = match (k, on(LOAD), on(RELOAD)) {
                        (0..4, true, _) | (_, true, false) => Stmt::Load { dst: self.last, index: self.rng.below(9) as u8, column: self.rng.below(3) as u8 },
                        (0..7, ..) => Stmt::Store { src: Src::V(self.last), column: SCRATCH },
                        _ => Stmt::Reload { dst: self.last },
                    };
                    self.made.push(s.clone());
                    out.push(s);
                }
                42..50 if on(AGAIN) => match self.again() {
                    Some(s) => out.push(s),
                    None => self.instruction(&mut out),
                },
                // What reads the flags the others leave: VCC as it stands (a compare's
                // under whatever mask it ran), SCC as it stands (a carry, a result's not
                // being zero).
                50..58 if on(SELECT) => self.op(&mut out, "v_cndmask_b32"),
                58..63 if on(SCALAR) => {
                    let name = self.rng.pick(&["s_cselect_b32", "s_cselect_b32", "s_addc_u32", "s_subb_u32"]);
                    self.op(&mut out, name);
                }
                // (a first-lane read is the wave's by its nature: not with the scalars that are)
                34..38 if !self.wave_scalars && on(FIRST_LANE) => {
                    let i = Inst { op: "v_readfirstlane_b32", dst: 16 + self.rng.below(4) as u8, src: vec![Src::V(self.vgpr())] };
                    self.statement(&mut out, i);
                }
                _ => self.instruction(&mut out),
            }
        }
        out
    }

    /// Any instruction: of the pool for the spec generator ([`Self::pooled`]).
    fn instruction(&mut self, out: &mut Vec<Stmt>) {
        if self.spec {
            return self.pooled(out);
        }
        let o = self.any();
        self.op(out, o.name);
    }
}

/// The program of `seed`: the same for the same seed.
pub(super) fn generate(seed: u64) -> Case {
    generate_with(seed, features(seed))
}

/// The program of `seed` with `features`: the same choices but those a
/// feature that is off leaves out.
pub(super) fn generate_with(seed: u64, features: Features) -> Case {
    let mut rng = Rng::new(seed);
    let wave64 = rng.chance(35) && features.on(WAVE64);
    let threads = if rng.chance(75) || !features.on(PARTIAL) { 64 } else { rng.pick(&[1, 7, 33, 40]) };
    let left = 4 + rng.below(28);
    let wave_scalars = seed % WAVE_SCALARS == WAVE_SCALARS - 1;
    let mut g = Gen { rng, features, wave_scalars, left, a: Alike { ok: EVERY, dirty: 0 }, last: 4, made: Vec::new(), spec: seed >> 32 == SPEC >> 32 };
    let mut body = Vec::new();
    if seed % KNOWN == 1 && features.on(PRODUCTS) {
        g.known_products(&mut body);
    }
    body.extend(g.list(0, u32::MAX, false));
    body.extend(VGPRS.map(|n| Stmt::Store { src: Src::V(n), column: n - 1 }));
    body.extend(SGPRS.filter(|&s| g.wave_scalars || g.a.holds(Src::S(s))).map(|s| Stmt::Store { src: Src::S(s), column: s - 8 }));
    Case { seed, wave64, threads, body, input: None }
}

mod tests {
    use super::*;
    use crate::gfx10;

    /// The table's opcodes are the decoder's: each instruction, assembled
    /// in each encoding it has, is read back by its name.
    #[test]
    fn the_decoder_names_every_instruction_of_the_table() {
        for o in OPS {
            for other in [Src::V(2), Src::Imm(0x1234_5678)] {
                let src = match o.form {
                    Sopk => vec![Src::Imm(5)],
                    _ if o.scalar() => vec![Src::S(1); o.sources],
                    _ => (0..o.sources).map(|n| if n == 1 { other } else { Src::V(1) }).collect(),
                };
                let mut a = Asm::default();
                inst(&mut a, &Inst { op: o.name, dst: if o.dst().is_some() { 16 } else { 0 }, src: src.clone() });
                let code = a.finish();
                let decoded = gfx10::decode(&code).expect("decodes");
                assert_eq!(decoded[0].name(), Some(o.name), "{src:?}");
                assert_eq!(decoded[1].name(), Some("s_endpgm"), "{} with {src:?}", o.name);
                let sources = match decoded[0].fields(false) {
                    gfx10::Fields::Valu(v) => v.src.len() - usize::from(o.name == "v_cndmask_b32"),
                    gfx10::Fields::Sop { src, imm, .. } => if imm.is_some() { 1 } else { src.len() },
                    _ => 0,
                };
                assert_eq!(sources, o.sources, "{}", o.name);
            }
        }
    }

    /// A modified instruction is read back as its instruction with its
    /// modifiers, and its name is its own.
    #[test]
    fn modifiers_are_read_back_by_the_decoder_and_by_name() {
        for o in OPS.iter().filter(|o| o.takes_modifiers()) {
            for (neg, abs) in [(1, 0), (0, 2), (3, 1), ((1 << o.sources) - 1, (1 << o.sources) - 1)] {
                let m = modified(o, neg, abs);
                assert!(std::ptr::eq(entry(m.name).expect("its name"), m), "{}", m.name);
                assert_eq!((base(m.name), m.class()), (o.name, o.class()));
                let mut a = Asm::default();
                inst(&mut a, &Inst { op: m.name, dst: 1, src: (0..o.sources).map(|n| Src::V(n as u8 + 2)).collect() });
                let decoded = gfx10::decode(&a.finish()).expect("decodes");
                let gfx10::Fields::Valu(v) = decoded[0].fields(false) else { panic!("{}: not a vector instruction", m.name) };
                assert_eq!((decoded[0].name(), v.neg, v.abs), (Some(o.name), neg, abs), "{}", m.name);
            }
        }
        for wrong in ["v_add_f32.neg4", "v_add_f32.neg0", "v_add_f32.abs1.neg1", "v_add_nc_u32.neg1", "v_cndmask_b32.abs1", "v_add_f32.", "v_add_f32.sat1"] {
            assert!(entry(wrong).is_none(), "{wrong}");
        }
    }

    /// The console interpreter's program is the program where it has neither
    /// a fused product nor a modifier; where it has, it has none of either.
    #[test]
    fn the_reference_has_no_fused_product_and_no_modifier() {
        for seed in 0..100 {
            let case = generate(seed);
            assert_eq!(reference(&case, false, false), assemble(&case), "seed {seed}");
        }
        let (mut fused, mut modified) = (0, 0);
        for seed in 0..300 {
            let case = generate(FULL | seed);
            fused += usize::from(has(&case.body, |o| o.class() == FUSED));
            modified += usize::from(has(&case.body, |o| o.neg | o.abs != 0));
            for by_sub in [false, true] {
                for i in gfx10::decode(&reference(&case, by_sub, false)).expect("decodes") {
                    assert!(!matches!(i.name(), Some("v_fma_f32" | "v_fmac_f32")), "seed {seed}");
                    if let gfx10::Fields::Valu(v) = i.fields(case.wave64) {
                        assert_eq!((v.neg, v.abs), (0, 0), "seed {seed}: {:?}", i.name());
                    }
                }
            }
        }
        assert!(fused > 120 && modified > 80, "{fused} programs with fused products, {modified} with modifiers");
    }

    /// A swarm seed's program has nothing of a feature that is off, and each
    /// feature is on in about half the seeds.
    #[test]
    fn a_swarm_leaves_out_what_is_off() {
        fn all(body: &[Stmt], out: &mut Vec<Stmt>) {
            for s in body {
                out.push(s.clone());
                match s {
                    Stmt::If { then, els, .. } => {
                        all(then, out);
                        all(els.as_deref().unwrap_or(&[]), out);
                    }
                    Stmt::Branch { then, els, .. } => {
                        all(then, out);
                        all(els, out);
                    }
                    Stmt::Repeat { body, .. } | Stmt::While { body, .. } => all(body, out),
                    _ => {}
                }
            }
        }
        let mut on = [0; FEATURES.len()];
        for seed in 0..1000 {
            let (case, f) = (generate(SWARM | seed), features(SWARM | seed));
            for (k, (_, bit)) in FEATURES.iter().enumerate() {
                on[k] += usize::from(f.on(*bit));
            }
            let mut stmts = Vec::new();
            all(&case.body, &mut stmts);
            let made = |what: &dyn Fn(&Stmt) -> bool| stmts.iter().any(what);
            let op = |what: &dyn Fn(&Op) -> bool| stmts.iter().any(|s| matches!(s, Stmt::Op(i) if entry(i.op).is_some_and(what)));
            let off = |feature: u64| !f.on(feature);
            assert!(!off(FUSED) || !op(&|o| o.class() == FUSED), "seed {seed}");
            assert!(!off(MODIFIERS) || !op(&|o| o.neg | o.abs != 0), "seed {seed}");
            assert!(!off(BRANCH) || !made(&|s| matches!(s, Stmt::Branch { .. })), "seed {seed}");
            assert!(!off(REPEAT) || !made(&|s| matches!(s, Stmt::Repeat { .. })), "seed {seed}");
            assert!(!off(WHILE) || !made(&|s| matches!(s, Stmt::While { last: false, .. })), "seed {seed}");
            assert!(!off(LOOP) || !made(&|s| matches!(s, Stmt::While { last: true, .. })), "seed {seed}");
            assert!(!off(BREAK) || !made(&|s| matches!(s, Stmt::Break(_))), "seed {seed}");
            assert!(!off(ELSE) || !made(&|s| matches!(s, Stmt::If { els: Some(_), .. })), "seed {seed}");
            assert!(!off(LOAD) || !made(&|s| matches!(s, Stmt::Load { .. })), "seed {seed}");
            assert!(!off(RELOAD) || !made(&|s| matches!(s, Stmt::Reload { .. } | Stmt::Store { column: SCRATCH, .. })), "seed {seed}");
            for (shape, feature) in [(Shape::Mask, MASK), (Shape::If, IF), (Shape::Flip, FLIP)] {
                assert!(!off(feature) || !made(&|s| matches!(s, Stmt::If { shape: made, .. } if *made == shape)), "seed {seed}");
            }
            assert!(!off(WAVE64) || !case.wave64, "seed {seed}");
            assert!(!off(PARTIAL) || case.threads == 64, "seed {seed}");
        }
        for (k, (name, _)) in FEATURES.iter().enumerate() {
            assert!((400..600).contains(&on[k]), "{name} is on in {} swarm seeds of 1000", on[k]);
        }
    }

    /// The classic, full and swarm generators make the programs they made
    /// before the spec generator, seed for seed: a digest of the text and the
    /// console code of their first 600 programs each (the corpus's `seed`
    /// lines stay true).
    #[test]
    fn the_generators_make_the_programs_they_made() {
        let digest = |first: u64| {
            (first..first + 600).fold(0xCBF2_9CE4_8422_2325u64, |h, seed| {
                let case = generate(seed);
                let text = format!("{}{:?}", crate::emit::difftest::text::program(&case), assemble(&case));
                text.bytes().fold(h, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3))
            })
        };
        let digests = [digest(0), digest(FULL), digest(SWARM)].map(|d| format!("{d:016x}"));
        assert_eq!(digests, ["ba072ea315ac89cf", "0f3a9be458b1b9fa", "957393578b04552e"]);
    }

    #[test]
    fn a_seed_is_one_program() {
        for seed in 0..200 {
            let case = generate(seed);
            assert!(valid(&case.body), "seed {seed}");
            assert_eq!(case, generate(seed));
            assert_eq!(assemble(&case), assemble(&generate(seed)));
        }
        assert_ne!(generate(1).body, generate(2).body);
    }

    /// Every instruction of the table and every kind of statement is made
    /// by some seed.
    #[test]
    fn every_instruction_and_statement_is_made() {
        fn names(body: &[Stmt], out: &mut std::collections::BTreeSet<String>) {
            for s in body {
                let (name, inner): (String, Vec<&[Stmt]>) = match s {
                    Stmt::Op(i) => (i.op.into(), vec![]),
                    Stmt::Load { .. } => ("load".into(), vec![]),
                    Stmt::Reload { .. } => ("reload".into(), vec![]),
                    Stmt::Uniform { .. } => ("uniform".into(), vec![]),
                    Stmt::Store { .. } => ("store".into(), vec![]),
                    Stmt::Break(cmp) => (format!("break {}", cmp.op), vec![]),
                    Stmt::If { cmp, shape, then, els } => (format!("{shape:?} {} else {}", cmp.op, els.is_some()), vec![then, els.as_deref().unwrap_or(&[])]),
                    Stmt::Branch { cmp, then, els } => (format!("branch {}", cmp.op), vec![then, els]),
                    Stmt::Repeat { body, .. } => ("repeat".into(), vec![body]),
                    Stmt::While { last, body, .. } => (format!("while {last}"), vec![body]),
                };
                out.insert(name);
                inner.into_iter().for_each(|l| names(l, out));
            }
        }
        let mut made = std::collections::BTreeSet::new();
        (0..4000).for_each(|seed| names(&generate(FULL | seed).body, &mut made));
        let missing: Vec<&str> = OPS.iter().map(|o| o.name).filter(|n| !made.iter().any(|m| m.split(' ').any(|word| word == *n))).collect();
        assert!(missing.is_empty(), "never made: {missing:?}");
        for o in OPS.iter().filter(|o| o.takes_modifiers()) {
            assert!(made.iter().any(|m| m.starts_with(&format!("{}.", o.name))), "never made with a modifier: {}", o.name);
        }
        for kind in ["load", "reload", "store", "repeat", "while false", "while true"] {
            assert!(made.contains(kind), "never made: {kind}");
        }
        for shape in ["Mask", "If", "Flip"] {
            for els in [true, false] {
                assert!(made.iter().any(|m| m.starts_with(shape) && m.ends_with(&format!("else {els}"))), "never made: {shape}, else {els}");
            }
        }
        assert!(made.iter().any(|m| m.starts_with("break ")) && made.iter().any(|m| m.starts_with("branch ")));
    }

    /// The generator reads no scalar that is the wave's alone, but in the
    /// seeds that are for that.
    #[test]
    fn the_scalars_read_are_every_lanes() {
        let wave = |seed: u64| seed % WAVE_SCALARS == WAVE_SCALARS - 1;
        let alone: Vec<u64> = (0..2000).filter(|&seed| !alike(&generate(seed).body)).collect();
        assert!(alone.iter().all(|&seed| wave(seed)), "{:?}", alone.iter().find(|&&seed| !wave(seed)));
        assert!(alone.len() > 50, "{} programs read a scalar of the wave", alone.len());
        let of = |text: &str| alike(&crate::emit::difftest::text::File::parse(text).expect("a program").case.body);
        assert!(of("if v_cmp_lt_u32 v1, v2 {\n  s_mov_b32 s16, 1\n  store s16, 8\n}\ns_mov_b32 s17, s0"));
        assert!(!of("if v_cmp_lt_u32 v1, v2 {\n  s_mov_b32 s16, 1\n}\nstore s16, 8"));
        assert!(of("mask v_cmp_lt_u32 v1, v2 {\n  s_mov_b32 s16, 1\n}\nstore s16, 8"));
        assert!(!of("mask v_cmp_lt_u32 v1, v2 {\n  s_cselect_b32 s16, 1, 0\n}"));
        assert!(!of("while v1 & 3 {\n  s_add_u32 s16, s16, 1\n}\ns_bitset1_b32 s16, 8"));
        assert!(!of("repeat 2 {\n  v_mov_b32 v1, s16\n  if v_cmp_lt_u32 v1, v2 {\n    s_mov_b32 s16, 1\n  }\n}"));
        assert!(!of("if v_cmp_lt_u32 v1, v2 {\n  v_cmp_gt_u32 v1, v3\n}\nv_cndmask_b32 v4, v1, v2"));
        assert!(of("while v1 & 3 {\n  reload v2\n}\nv_cndmask_b32 v4, v1, v2"));
        assert!(!of("while v1 & 3 {\n  break v_cmp_gt_u32 v1, v3\n}\nv_cndmask_b32 v4, v1, v2"));
        assert!(!of("loop v1 & 3 {\n  reload v2\n}\nv_cndmask_b32 v4, v1, v2"));
    }
}
