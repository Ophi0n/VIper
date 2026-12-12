//! A reference interpreter for console compute code, for tests: the GFX10
//! instructions as the decoder gives them (`crate::gfx10`, not the IR the
//! translator builds from them), run a wave of 32 or 64 lanes at a time.
//! A VGPR holds a dword per lane, an SGPR one per wave; EXEC says which
//! lanes a vector instruction writes; compares write a lane mask (VCC, or
//! EXEC for `v_cmpx`); scalar operations set SCC.
//!
//! Only what the fixtures and the generated programs (`gen.rs`) use is known
//! ([`Wave::step`]); anything else panics with the instruction's name, and so
//! does an operand modifier (`neg`, `abs`, `clamp`, an output modifier, SDWA,
//! DPP).
//!
//! Semantics follow AMD's RDNA ISA reference, with these choices stated:
//!
//! - floats are IEEE binary32 with denormals kept and the NaN rule of the
//!   DXIL interpreter (`nan_of`); a console whose MODE flushes f32
//!   denormals differs there;
//! - `v_mul_legacy_f32` gives +0 when either source is a zero;
//! - `v_min_f32`/`v_max_f32` give the other source where one is a NaN (MODE
//!   without IEEE) and order -0 below +0; `v_min3_f32`/`v_max3_f32` are two
//!   of them; `v_mad_f32`/`v_mac_f32` round the product before the sum;
//!   `v_fma_f32`/`v_fmac_f32` round once (`f32::mul_add`), and of NaNs give
//!   the one the product then the sum would (no source fixes which);
//! - a scalar shift or bit field takes the low five bits of its count; a
//!   field of 32 bits or more (`s_bfe_*`, seven bits of width) is the whole
//!   shifted source;
//! - `v_bfe_u32`/`v_bfe_i32` take the low five bits of the offset and of
//!   the width, as the reference writes them (`S2[4:0]`); a signed field
//!   that runs past bit 31 extends from bit 31 (as LLVM folds the
//!   instruction);
//! - the sum of a buffer access's offsets must stay below 2^32 (whether the
//!   hardware wraps it is not known here: such an access panics);
//! - `v_cvt_f16_f32` rounds to nearest even and writes the low half of the
//!   destination only (GFX10 writes 16-bit results partially);
//! - an inline float constant (operand codes 240 to 247) read by a 16-bit
//!   source (`v_cvt_f32_f16`) is the f16 of its value in the low half, not
//!   the f32's low half (0): as `lower.rs` `f16_operand` has it from the
//!   encodings, and as LLVM takes them (`isInlinableLiteral16`). The
//!   random programs found the two interpreters apart on it;
//! - `v_readfirstlane_b32` reads lane 0 when EXEC is empty;
//! - a raw buffer access (stride 0, no index) outside `num_records` bytes
//!   reads zero or is dropped.

use std::collections::HashMap;

use crate::emit::bitcode::interp::{half_to_f32, nan_of};
use crate::gfx10::{self, Fields, Instruction, NULL, Operand, Valu};

const VCC: usize = 106;
const EXEC: usize = 126;
/// The instructions after which a wave is taken not to end.
const BUDGET: usize = 1 << 24;

/// What a thread group runs against.
pub(super) struct Console {
    pub wave64: bool,
    /// Threads of the group (x; y and z are 1).
    pub threads: u32,
    /// The SGPRs the hardware sets before a wave runs, from s0.
    pub sgprs: Vec<u32>,
    /// Title memory scalar loads read: an address and the bytes there.
    pub memory: (u64, Vec<u8>),
    /// Buffers by the address in their descriptors: buffer `k` is at
    /// `(k + 1) * BUFFER_SPACING`.
    pub buffers: Vec<Vec<u8>>,
    /// Each thread is a wave of its own: the program as one lane runs it,
    /// which is what the translator makes of it (`structure.rs`).
    pub alone: bool,
    /// Lanes of a wave where not the console's (0): a partition of the group in
    /// narrower waves.
    pub width: usize,
    /// The thread at each place of the group, waves taking the places in order; in
    /// order where empty.
    pub order: Vec<u32>,
    /// Set where a float operation read or made a denormal in a lane of
    /// EXEC: a console whose MODE flushes them stores something else.
    pub denormals: bool,
    /// Set where a `v_readfirstlane_b32` ran with EXEC empty, and read lane 0.
    pub no_first_lane: bool,
}

fn denormal(bits: u32) -> bool {
    bits & 0x7F80_0000 == 0 && bits & 0x007F_FFFF != 0
}

/// The hardware's maximum or minimum: the other source where one is a NaN,
/// -0 below +0.
fn min_max(max: bool, a: u32, b: u32) -> u32 {
    let (x, y) = (f32::from_bits(a), f32::from_bits(b));
    match (x.is_nan(), y.is_nan()) {
        (true, true) => nan_of(f32::NAN, &[x, y]),
        (true, false) => b,
        (false, true) => a,
        // (equal floats are the same bits, but the zeros)
        _ if x == y => {
            if max {
                a & b
            } else {
                a | b
            }
        }
        _ if (x > y) == max => a,
        _ => b,
    }
}

/// The place from the top of the first bit that differs from the sign; -1 for none.
fn sign_bits(x: u32) -> u32 {
    match x ^ ((x as i32) >> 31) as u32 {
        0 => u32::MAX,
        y => y.leading_zeros(),
    }
}

/// Bytes between the addresses of two buffers of [`Console::buffers`].
pub(super) const BUFFER_SPACING: u64 = 1 << 28;

struct Wave<'a> {
    world: &'a mut Console,
    lanes: usize,
    v: Vec<[u32; 64]>,
    s: [u32; 128],
    scc: bool,
}

/// f32 bits to f16 bits, to nearest even; a NaN keeps the top of its
/// payload, quieted.
fn f32_to_half(bits: u32) -> u16 {
    let (sign, abs) = ((bits >> 16 & 0x8000) as u16, bits & 0x7FFF_FFFF);
    if abs > 0x7F80_0000 {
        return sign | 0x7E00 | (abs >> 13 & 0x3FF) as u16;
    }
    let exp = (abs >> 23) as i32 - 127;
    if exp >= 16 {
        return sign | 0x7C00;
    }
    // Below the least f16 denormal's half (an f32 denormal too): zero.
    if exp < -25 {
        return sign;
    }
    let mant = abs & 0x7F_FFFF | 0x80_0000;
    let drop = if exp >= -14 { 13 } else { (13 - 14 - exp) as u32 };
    let (kept, rest, half) = (mant >> drop, mant & ((1 << drop) - 1), 1 << (drop - 1));
    let kept = kept + u32::from(rest > half || (rest == half && kept & 1 == 1));
    if exp < -14 {
        return sign | kept as u16;
    }
    // A carry out of the significand goes into the exponent, up to infinity.
    sign | ((((exp + 15) as u32) << 10) + kept - 0x400) as u16
}

fn inline(code: u8) -> u32 {
    match code {
        128..=192 => u32::from(code) - 128,
        193..=208 => (192 - i32::from(code)) as u32,
        240 => 0.5f32.to_bits(),
        241 => (-0.5f32).to_bits(),
        242 => 1.0f32.to_bits(),
        243 => (-1.0f32).to_bits(),
        244 => 2.0f32.to_bits(),
        245 => (-2.0f32).to_bits(),
        246 => 4.0f32.to_bits(),
        247 => (-4.0f32).to_bits(),
        _ => panic!("inline constant {code} is not supported"),
    }
}

/// A float compare by its name's condition; `None` for another name.
fn float_holds(cond: &str, a: f32, b: f32) -> Option<bool> {
    let unordered = a.is_nan() || b.is_nan();
    Some(match cond {
        "lt" => a < b,
        "eq" => a == b,
        "le" => a <= b,
        "gt" => a > b,
        "lg" => a < b || a > b,
        "ge" => a >= b,
        "o" => !unordered,
        "u" => unordered,
        "nge" => !(a >= b),
        "nlg" => !(a < b || a > b),
        "ngt" => !(a > b),
        "nle" => !(a <= b),
        "neq" => a != b,
        "nlt" => !(a < b),
        _ => return None,
    })
}

fn int_holds<T: Ord>(cond: &str, a: T, b: T) -> Option<bool> {
    Some(match cond {
        "lt" => a < b,
        "eq" => a == b,
        "le" => a <= b,
        "gt" => a > b,
        "ne" => a != b,
        "ge" => a >= b,
        _ => return None,
    })
}

impl Console {
    /// Runs `code` for the group, wave by wave.
    pub(super) fn run(&mut self, code: &[u8]) {
        let insts = gfx10::decode(code).expect("console code");
        let at: HashMap<usize, usize> = insts.iter().enumerate().map(|(n, i)| (i.offset, n)).collect();
        let size = if self.alone { 1 } else if self.width != 0 { self.width } else if self.wave64 { 64 } else { 32 };
        for first in (0..self.threads).step_by(size) {
            let lanes = size.min((self.threads - first) as usize);
            let ids: Vec<u32> = (first..first + lanes as u32).map(|at| self.order.get(at as usize).copied().unwrap_or(at)).collect();
            let mut wave = Wave { lanes, v: vec![[0; 64]; 256], s: [0; 128], scc: false, world: self };
            wave.s[..wave.world.sgprs.len()].copy_from_slice(&wave.world.sgprs);
            let live = if lanes == 64 { !0 } else { (1u64 << lanes) - 1 };
            wave.set64(EXEC, live);
            // The thread id in the group, x in v0 (y and z, both 0, in v1 and v2).
            wave.v[0][..lanes].copy_from_slice(&ids);
            let mut pc = 0;
            for step in 0.. {
                assert!(step < BUDGET, "the console code does not end within {BUDGET} instructions");
                let inst = &insts[at[&pc]];
                match wave.step(inst) {
                    Flow::Next => pc += 4 * inst.words.len(),
                    Flow::Jump(to) => pc = to,
                    Flow::End => break,
                }
            }
        }
    }
}

enum Flow {
    Next,
    Jump(usize),
    End,
}

impl Wave<'_> {
    fn get64(&self, code: usize) -> u64 {
        u64::from(self.s[code]) | u64::from(self.s[code + 1]) << 32
    }

    fn set64(&mut self, code: usize, v: u64) {
        (self.s[code], self.s[code + 1]) = (v as u32, (v >> 32) as u32);
    }

    fn exec(&self) -> u64 {
        self.get64(EXEC) & if self.world.wave64 { !0 } else { 0xFFFF_FFFF }
    }

    /// A scalar source of `dwords` dwords (a constant sign-extends).
    fn scalar(&self, op: Operand, dwords: u8) -> u64 {
        match op {
            Operand::Scalar { code: NULL, .. } => 0,
            Operand::Scalar { code, .. } if dwords == 2 => self.get64(code.into()),
            Operand::Scalar { code, .. } => self.s[usize::from(code)].into(),
            Operand::Const(c) if dwords == 2 => inline(c) as i32 as u64,
            Operand::Const(c) => inline(c).into(),
            Operand::Literal(x) => x.into(),
            _ => panic!("{op:?} is not a scalar source"),
        }
    }

    /// A vector instruction's source in `lane`.
    fn vector(&self, op: Operand, lane: usize) -> u32 {
        match op {
            Operand::Vector { reg, .. } => self.v[usize::from(reg)][lane],
            _ => self.scalar(op, 1) as u32,
        }
    }

    fn step(&mut self, inst: &Instruction) -> Flow {
        let name = inst.name().unwrap_or_else(|| panic!("an instruction without a name at {:#x}", inst.offset));
        let wave64 = self.world.wave64;
        match inst.fields(wave64) {
            Fields::Sopp { imm } => {
                let target = (inst.offset as i64 + 4 + 4 * i64::from(imm as i16)) as usize;
                let (vcc, exec) = (self.get64(VCC) & if wave64 { !0 } else { 0xFFFF_FFFF }, self.exec());
                let taken = match name {
                    "s_endpgm" => return Flow::End,
                    "s_nop" => false,
                    "s_branch" => true,
                    "s_cbranch_scc0" => !self.scc,
                    "s_cbranch_scc1" => self.scc,
                    "s_cbranch_vccz" => vcc == 0,
                    "s_cbranch_vccnz" => vcc != 0,
                    "s_cbranch_execz" => exec == 0,
                    "s_cbranch_execnz" => exec != 0,
                    _ => panic!("{name} is not supported"),
                };
                if taken { Flow::Jump(target) } else { Flow::Next }
            }
            Fields::Sop { dst, src, imm } => {
                self.salu(name, dst, &src, imm);
                Flow::Next
            }
            Fields::Smem { data: Some(Operand::Scalar { code, dwords }), base, offset, soffset, .. } if name.starts_with("s_load_dword") => {
                let address = self.scalar(base, 2).wrapping_add(offset as i64 as u64).wrapping_add(self.scalar(soffset, 1));
                let (start, bytes) = &self.world.memory;
                for k in 0..usize::from(dwords) {
                    let at = address.wrapping_sub(*start) as usize + 4 * k;
                    let d = bytes.get(at..at + 4).unwrap_or_else(|| panic!("{name} reads {address:#x}, outside the title memory given"));
                    self.s[usize::from(code) + k] = u32::from_le_bytes(d.try_into().expect("a dword"));
                }
                Flow::Next
            }
            Fields::Valu(v) => {
                self.valu(name, &v);
                Flow::Next
            }
            Fields::Buffer { data: Some(Operand::Vector { reg, .. }), addr, rsrc: Operand::Scalar { code, .. }, soffset, offset, offen, idxen: false, format: None, lds: false, .. }
                if matches!(name, "buffer_load_dword" | "buffer_store_dword") =>
            {
                let d: [u32; 4] = std::array::from_fn(|k| self.s[usize::from(code) + k]);
                let (base, stride, records) = (u64::from(d[0]) | u64::from(d[1] & 0xFFFF) << 32, d[1] >> 16 & 0x3FFF, u64::from(d[2]));
                assert_eq!(stride, 0, "{name}: only raw buffers are supported");
                let buffer = (base / BUFFER_SPACING) as usize - 1;
                let exec = self.exec();
                for l in (0..self.lanes).filter(|l| exec >> l & 1 != 0) {
                    let at = u64::from(offset) + self.scalar(soffset, 1) + if offen { u64::from(self.vector(addr, l)) } else { 0 };
                    assert!(at <= u64::from(u32::MAX), "{name}: whether a sum of offsets past 2^32 wraps is not known here");
                    let lane = &mut self.v[usize::from(reg)][l];
                    // Outside the buffer a load reads zero and a store is dropped.
                    let inside = at + 4 <= records;
                    let dword = inside.then(|| &mut self.world.buffers[buffer][at as usize..at as usize + 4]);
                    match (name, dword) {
                        ("buffer_load_dword", Some(d)) => *lane = u32::from_le_bytes((&*d).try_into().expect("a dword")),
                        ("buffer_load_dword", None) => *lane = 0,
                        (_, Some(d)) => d.copy_from_slice(&lane.to_le_bytes()),
                        (_, None) => {}
                    }
                }
                Flow::Next
            }
            _ => panic!("{name} is not supported"),
        }
    }

    /// SOP1, SOP2, SOPC and SOPK (whose first source is its destination,
    /// and its second the immediate).
    fn salu(&mut self, name: &str, dst: Option<Operand>, src: &[Operand], imm: Option<u16>) {
        let (code, dwords) = match dst {
            Some(Operand::Scalar { code, dwords }) => (usize::from(code), dwords),
            None => (usize::from(NULL), 1),
            _ => panic!("{name} is not supported"),
        };
        let mask = if dwords == 2 { !0 } else { 0xFFFF_FFFF };
        let unsigned = name.starts_with("s_cmpk_") && name.ends_with("_u32");
        let k = imm.map(|k| if unsigned { u64::from(k) } else { u64::from(k as i16 as u32) });
        let a = match (src.first(), imm) {
            (Some(&a), _) => self.scalar(a, dwords),
            (None, Some(_)) => self.s[code].into(),
            (None, None) => panic!("{name} is not supported"),
        };
        let b = src.get(1).map(|&b| self.scalar(b, dwords)).or(k).unwrap_or(0);
        let exec = self.get64(EXEC) & mask;
        let (x, y, old) = (a as u32, b as u32, self.scc);
        let logic = |r: u64| (r & mask, r & mask != 0);
        let keep = |r: u32| (u64::from(r), old);
        let nz = |r: u32| (u64::from(r), r != 0);
        let (r, scc) = match name.rsplit_once('_').map_or(name, |n| n.0) {
            "s_mov" => (a, old),
            "s_and" => logic(a & b),
            "s_or" => logic(a | b),
            "s_xor" => logic(a ^ b),
            "s_andn2" => logic(a & !b),
            "s_orn2" => logic(a | !b),
            "s_nand" => logic(!(a & b)),
            "s_nor" => logic(!(a | b)),
            "s_xnor" => logic(!(a ^ b)),
            "s_not" => logic(!a),
            "s_cselect" => (if old { a } else { b }, old),
            "s_and_saveexec" | "s_or_saveexec" => {
                let new = if name.starts_with("s_and") { a & exec } else { a | exec };
                self.write_scalar(EXEC, dwords, new);
                (exec, new != 0)
            }
            _ => match name {
                "s_movk_i32" => keep(y),
                "s_add_u32" => (u64::from(x.wrapping_add(y)), x.checked_add(y).is_none()),
                "s_sub_u32" => (u64::from(x.wrapping_sub(y)), x < y),
                "s_add_i32" | "s_addk_i32" => (u64::from(x.wrapping_add(y)), (x as i32).checked_add(y as i32).is_none()),
                "s_sub_i32" => (u64::from(x.wrapping_sub(y)), (x as i32).checked_sub(y as i32).is_none()),
                "s_addc_u32" => {
                    let r = u64::from(x) + u64::from(y) + u64::from(old);
                    (r & 0xFFFF_FFFF, r >> 32 != 0)
                }
                "s_subb_u32" => {
                    let less = u64::from(y) + u64::from(old);
                    (u64::from(x).wrapping_sub(less) & 0xFFFF_FFFF, less > u64::from(x))
                }
                "s_min_i32" => (u64::from(if (x as i32) < y as i32 { x } else { y }), (x as i32) < y as i32),
                "s_max_i32" => (u64::from(if x as i32 > y as i32 { x } else { y }), x as i32 > y as i32),
                "s_min_u32" => (u64::from(x.min(y)), x < y),
                "s_max_u32" => (u64::from(x.max(y)), x > y),
                "s_mul_i32" | "s_mulk_i32" => keep(x.wrapping_mul(y)),
                "s_mul_hi_u32" => keep(((u64::from(x) * u64::from(y)) >> 32) as u32),
                "s_mul_hi_i32" => keep(((i64::from(x as i32) * i64::from(y as i32)) >> 32) as u32),
                "s_lshl_b32" => nz(x << (y & 31)),
                "s_lshr_b32" => nz(x >> (y & 31)),
                "s_ashr_i32" => nz((x as i32 >> (y & 31)) as u32),
                "s_bfm_b32" => keep(((1u32 << (x & 31)) - 1) << (y & 31)),
                // (the offset in bits 0-4 of the second source, the width in bits 16-22)
                "s_bfe_u32" | "s_bfe_i32" => {
                    let (signed, at, width) = (name == "s_bfe_i32", y & 31, y >> 16 & 0x7F);
                    let shifted = if signed { (x as i32 >> at) as u32 } else { x >> at };
                    nz(match width {
                        0 => 0,
                        32.. => shifted,
                        _ if signed => ((shifted << (32 - width)) as i32 >> (32 - width)) as u32,
                        _ => shifted & (u32::MAX >> (32 - width)),
                    })
                }
                "s_abs_i32" => nz((x as i32).wrapping_abs() as u32),
                "s_absdiff_i32" => nz((x as i32).wrapping_sub(y as i32).wrapping_abs() as u32),
                "s_brev_b32" => keep(x.reverse_bits()),
                "s_bcnt0_i32_b32" => nz(x.count_zeros()),
                "s_bcnt1_i32_b32" => nz(x.count_ones()),
                "s_ff1_i32_b32" => keep(if x == 0 { u32::MAX } else { x.trailing_zeros() }),
                "s_flbit_i32_b32" => keep(if x == 0 { u32::MAX } else { x.leading_zeros() }),
                "s_flbit_i32" => keep(sign_bits(x)),
                "s_sext_i32_i8" => keep(x as i8 as u32),
                "s_sext_i32_i16" => keep(x as i16 as u32),
                "s_bitset0_b32" => keep(self.s[code] & !(1 << (x & 31))),
                "s_bitset1_b32" => keep(self.s[code] | 1 << (x & 31)),
                "s_lshl1_add_u32" | "s_lshl2_add_u32" | "s_lshl3_add_u32" | "s_lshl4_add_u32" => {
                    let r = (u64::from(x) << (name.as_bytes()[6] - b'0')) + u64::from(y);
                    (r & 0xFFFF_FFFF, r >> 32 != 0)
                }
                "s_bitcmp0_b32" => (0, x >> (y & 31) & 1 == 0),
                "s_bitcmp1_b32" => (0, x >> (y & 31) & 1 == 1),
                _ => {
                    // `s_cmp_<cond>_<type>`, `s_cmpk_...` (`lg`: not equal).
                    let rest = name.strip_prefix("s_cmpk_").or_else(|| name.strip_prefix("s_cmp_"));
                    let holds = rest.and_then(|r| r.rsplit_once('_')).and_then(|(cond, ty)| {
                        let cond = if cond == "lg" { "ne" } else { cond };
                        match ty {
                            "i32" => int_holds(cond, x as i32, y as i32),
                            "u32" => int_holds(cond, x, y),
                            _ => None,
                        }
                    });
                    (0, holds.unwrap_or_else(|| panic!("{name} is not supported")))
                }
            },
        };
        self.scc = scc;
        // (the saved mask is written after EXEC: the destination may be EXEC's source)
        self.write_scalar(code, dwords, r);
    }

    fn write_scalar(&mut self, code: usize, dwords: u8, v: u64) {
        if code == usize::from(NULL) {
            return;
        }
        self.s[code] = v as u32;
        if dwords == 2 {
            self.s[code + 1] = (v >> 32) as u32;
        }
    }

    fn valu(&mut self, name: &str, v: &Valu) {
        assert!(
            v.neg == 0 && v.abs == 0 && v.neg_hi == 0 && v.opsel == 0 && !v.clamp && v.omod == 0 && v.sdwa.is_none() && v.dpp.is_none(),
            "{name}: operand modifiers are not supported"
        );
        let exec = self.exec();
        let active: Vec<usize> = (0..self.lanes).filter(|l| exec >> l & 1 != 0).collect();
        let src = |w: &Self, k: usize, l: usize| match v.src[k] {
            // An inline float read as an f16 is the f16 of its value.
            Operand::Const(c @ 240..=247) if name == "v_cvt_f32_f16" => f32_to_half(inline(c)).into(),
            op => w.vector(op, l),
        };
        if name == "v_readfirstlane_b32" {
            let Some(Operand::Scalar { code, .. }) = v.dst else { panic!("{name}: a destination that is no SGPR") };
            self.s[usize::from(code)] = src(self, 0, active.first().copied().unwrap_or(0));
            self.world.no_first_lane |= active.is_empty();
            return;
        }
        // Compares: `v_cmp_<cond>_<type>` and `v_cmpx_...`, a bit per lane in EXEC.
        if let Some(rest) = name.strip_prefix("v_cmpx_").or_else(|| name.strip_prefix("v_cmp_")) {
            let (cond, ty) = rest.rsplit_once('_').expect("a compare's type");
            let mut bits = 0u64;
            for &l in &active {
                let (a, b) = (src(self, 0, l), src(self, 1, l));
                self.world.denormals |= ty == "f32" && (denormal(a) || denormal(b));
                let holds = match ty {
                    "f32" => float_holds(cond, f32::from_bits(a), f32::from_bits(b)),
                    "i32" => int_holds(cond, a as i32, b as i32),
                    "u32" => int_holds(cond, a, b),
                    _ => None,
                };
                bits |= u64::from(holds.unwrap_or_else(|| panic!("{name} is not supported"))) << l;
            }
            let Some(Operand::Scalar { code, dwords }) = v.dst else { panic!("{name}: a destination that is no mask") };
            self.write_scalar(code.into(), dwords, bits);
            return;
        }
        let Some(Operand::Vector { reg, .. }) = v.dst else { panic!("{name}: a destination that is no VGPR") };
        let float = |f: fn(f32, f32) -> f32, a: u32, b: u32| {
            let (x, y) = (f32::from_bits(a), f32::from_bits(b));
            nan_of(f(x, y), &[x, y])
        };
        let round = |f: fn(f32) -> f32, a: u32| {
            let x = f32::from_bits(a);
            nan_of(f(x), &[x])
        };
        let (mul, add): (fn(f32, f32) -> f32, fn(f32, f32) -> f32) = (|x, y| x * y, |x, y| x + y);
        let fused = |a: u32, b: u32, c: u32| {
            let r = f32::from_bits(a).mul_add(f32::from_bits(b), f32::from_bits(c));
            if r.is_nan() { float(add, float(mul, a, b), c) } else { r.to_bits() }
        };
        let pick = |cond: bool, x: u32, y: u32| if cond { x } else { y };
        let low24 = |x: u32, signed: bool| if signed { ((x << 8) as i32 >> 8) as u32 } else { x & 0x00FF_FFFF };
        // Whether the operation reads floats and whether it makes one.
        let (takes, makes) = match name.split('_').collect::<Vec<_>>()[..] {
            ["v", "cvt", to, from] => (from == "f32", to == "f32"),
            [.., "f32"] => (true, true),
            _ => (false, false),
        };
        for l in active {
            let a = src(self, 0, l);
            let b = v.src.get(1).map_or(0, |_| src(self, 1, l));
            let c = v.src.get(2).map_or(0, |&c| match c {
                // (a lane mask: its bit for this lane)
                Operand::Scalar { code, .. } if name == "v_cndmask_b32" => (self.get64(code.into()) >> l & 1) as u32,
                _ => src(self, 2, l),
            });
            let old = self.v[usize::from(reg)][l];
            let low = |x: u32| x & 31;
            let (ia, ib, ic) = (a as i32, b as i32, c as i32);
            let field = |x: u32| if low(c) == 0 { 0 } else { x >> low(b) & (u32::MAX >> (32 - low(c))) };
            let r = match name {
                "v_mov_b32" => a,
                "v_add_f32" => float(|x, y| x + y, a, b),
                "v_sub_f32" => float(|x, y| x - y, a, b),
                "v_mul_f32" => float(|x, y| x * y, a, b),
                "v_mul_legacy_f32" if f32::from_bits(a) == 0.0 || f32::from_bits(b) == 0.0 => 0,
                "v_mul_legacy_f32" => float(|x, y| x * y, a, b),
                "v_add_nc_u32" => a.wrapping_add(b),
                "v_sub_nc_u32" => a.wrapping_sub(b),
                "v_mul_lo_u32" => a.wrapping_mul(b),
                "v_and_b32" => a & b,
                "v_or_b32" => a | b,
                "v_xor_b32" => a ^ b,
                "v_lshlrev_b32" => b << low(a),
                "v_lshrrev_b32" => b >> low(a),
                "v_ashrrev_i32" => (b as i32 >> low(a)) as u32,
                "v_min_u32" => a.min(b),
                "v_max_i32" => (a as i32).max(b as i32) as u32,
                "v_cndmask_b32" => {
                    if c != 0 {
                        b
                    } else {
                        a
                    }
                }
                "v_bfe_u32" => field(a),
                // (the field's top bit extends; one that runs past bit 31 extends from bit 31)
                "v_bfe_i32" if low(c) == 0 => 0,
                "v_bfe_i32" => {
                    let up = 32 - low(c).min(32 - low(b));
                    ((field(a) << up) as i32 >> up) as u32
                }
                "v_cvt_f32_i32" => (a as i32 as f32).to_bits(),
                "v_cvt_f32_u32" => (a as f32).to_bits(),
                "v_cvt_f16_f32" => old & 0xFFFF_0000 | u32::from(f32_to_half(a)),
                "v_cvt_f32_f16" => half_to_f32(a as u16),
                "v_subrev_f32" => float(|x, y| x - y, b, a),
                "v_min_f32" | "v_max_f32" => min_max(name == "v_max_f32", a, b),
                "v_min3_f32" | "v_max3_f32" => min_max(name == "v_max3_f32", min_max(name == "v_max3_f32", a, b), c),
                "v_mad_f32" => float(add, float(mul, a, b), c),
                "v_mac_f32" => float(add, float(mul, a, b), old),
                "v_fma_f32" => fused(a, b, c),
                "v_fmac_f32" => fused(a, b, old),
                "v_trunc_f32" => round(f32::trunc, a),
                "v_ceil_f32" => round(f32::ceil, a),
                "v_floor_f32" => round(f32::floor, a),
                "v_rndne_f32" => round(f32::round_ties_even, a),
                "v_cvt_f32_ubyte0" | "v_cvt_f32_ubyte1" | "v_cvt_f32_ubyte2" | "v_cvt_f32_ubyte3" => {
                    ((a >> (8 * u32::from(name.as_bytes()[15] - b'0')) & 0xFF) as f32).to_bits()
                }
                "v_subrev_nc_u32" => b.wrapping_sub(a),
                "v_xnor_b32" => !(a ^ b),
                "v_not_b32" => !a,
                "v_bfrev_b32" => a.reverse_bits(),
                "v_max_u32" => a.max(b),
                "v_min_i32" => ia.min(ib) as u32,
                "v_mul_u32_u24" | "v_mul_i32_i24" => low24(a, name == "v_mul_i32_i24").wrapping_mul(low24(b, name == "v_mul_i32_i24")),
                "v_mad_u32_u24" | "v_mad_i32_i24" => low24(a, name == "v_mad_i32_i24").wrapping_mul(low24(b, name == "v_mad_i32_i24")).wrapping_add(c),
                "v_mul_hi_u32" => ((u64::from(a) * u64::from(b)) >> 32) as u32,
                "v_mul_hi_i32" => ((i64::from(ia) * i64::from(ib)) >> 32) as u32,
                "v_bfi_b32" => a & b | !a & c,
                // (the low dword of {a, b} shifted right)
                "v_alignbit_b32" => ((u64::from(a) << 32 | u64::from(b)) >> low(c)) as u32,
                "v_lshl_add_u32" => (a << low(b)).wrapping_add(c),
                "v_add_lshl_u32" => a.wrapping_add(b) << low(c),
                "v_lshl_or_b32" => a << low(b) | c,
                "v_and_or_b32" => a & b | c,
                "v_or3_b32" => a | b | c,
                "v_xor3_b32" => a ^ b ^ c,
                "v_xad_u32" => (a ^ b).wrapping_add(c),
                "v_add3_u32" => a.wrapping_add(b).wrapping_add(c),
                "v_bcnt_u32_b32" => a.count_ones().wrapping_add(b),
                "v_ffbh_u32" => pick(a == 0, u32::MAX, a.leading_zeros()),
                "v_ffbl_b32" => pick(a == 0, u32::MAX, a.trailing_zeros()),
                "v_ffbh_i32" => sign_bits(a),
                "v_min3_i32" => ia.min(ib).min(ic) as u32,
                "v_max3_i32" => ia.max(ib).max(ic) as u32,
                "v_med3_i32" => ia.max(ib).min(ic).max(ia.min(ib)) as u32,
                "v_min3_u32" => a.min(b).min(c),
                "v_max3_u32" => a.max(b).max(c),
                "v_med3_u32" => a.max(b).min(c).max(a.min(b)),
                _ => panic!("{name} is not supported"),
            };
            let read = [a, b, c].into_iter().take(v.src.len()).any(denormal) || matches!(name, "v_mac_f32" | "v_fmac_f32") && denormal(old);
            self.world.denormals |= takes && read || makes && denormal(r);
            self.v[usize::from(reg)][l] = r;
        }
    }
}

mod tests {
    use super::*;

    /// [`f32_to_half`] against the exact conversion the other way: every
    /// f16 comes back from its f32 (a NaN quieted), and a float between two
    /// neighbours goes to the nearer, or to the even one from half way.
    #[test]
    fn halves_round_to_nearest_even() {
        for h in 0..0x7C00u16 {
            let value = |h: u16| f64::from(f32::from_bits(half_to_f32(h)));
            // (past the largest half stands 2^16, which rounds as infinity does)
            let (lo, hi) = (value(h), if h == 0x7BFF { 65536.0 } else { value(h + 1) });
            let middle = ((lo + hi) / 2.0) as f32;
            assert_eq!(f64::from(middle), (lo + hi) / 2.0);
            let (below, above) = (f32::from_bits(middle.to_bits() - 1), f32::from_bits(middle.to_bits() + 1));
            for sign in [0, 0x8000u16] {
                let of = |x: f32| f32_to_half(x.to_bits() | u32::from(sign) << 16);
                assert_eq!(of(f32::from_bits(half_to_f32(h))), sign | h, "{h:#06x}");
                assert_eq!(of(below), sign | h, "below {middle:e}");
                assert_eq!(of(middle), sign | (h + (h & 1)), "{middle:e}");
                assert_eq!(of(above), sign | (h + 1), "above {middle:e}");
            }
        }
        assert_eq!(f32_to_half(0xFF80_0000), 0xFC00);
        assert_eq!(f32_to_half(0x7F80_2000), 0x7E01);
        assert_eq!(f32_to_half(1), 0);
    }
}
