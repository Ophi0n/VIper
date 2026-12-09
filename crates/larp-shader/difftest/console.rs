//! A reference interpreter for console compute code, for tests: the GFX10
//! instructions as the decoder gives them (`crate::gfx10`, not the IR the
//! translator builds from them), run a wave of 32 or 64 lanes at a time.
//! A VGPR holds a dword per lane, an SGPR one per wave; EXEC says which
//! lanes a vector instruction writes; compares write a lane mask (VCC, or
//! EXEC for `v_cmpx`); scalar operations set SCC.
//!
//! Only what the fixtures use is known ([`Wave::step`]); anything else
//! panics with the instruction's name, and so does an operand modifier
//! (`neg`, `abs`, `clamp`, an output modifier, SDWA, DPP).
//!
//! Semantics follow AMD's RDNA ISA reference, with these choices stated:
//!
//! - floats are IEEE binary32 with denormals kept and the NaN rule of the
//!   DXIL interpreter (`nan_of`); a console whose MODE flushes f32
//!   denormals differs there;
//! - `v_mul_legacy_f32` gives +0 when either source is a zero;
//! - `v_bfe_u32`/`v_bfe_i32` take the low five bits of the offset and of
//!   the width, as the reference writes them (`S2[4:0]`); a signed field
//!   that runs past bit 31 extends from bit 31 (as LLVM folds the
//!   instruction);
//! - the sum of a buffer access's offsets must stay below 2^32 (whether the
//!   hardware wraps it is not known here: such an access panics);
//! - `v_cvt_f16_f32` rounds to nearest even and writes the low half of the
//!   destination only (GFX10 writes 16-bit results partially);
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
        let size = if self.wave64 { 64 } else { 32 };
        for first in (0..self.threads).step_by(size) {
            let lanes = size.min((self.threads - first) as usize);
            let mut wave = Wave { lanes, v: vec![[0; 64]; 256], s: [0; 128], scc: false, world: self };
            wave.s[..wave.world.sgprs.len()].copy_from_slice(&wave.world.sgprs);
            let live = if lanes == 64 { !0 } else { (1u64 << lanes) - 1 };
            wave.set64(EXEC, live);
            // The thread id in the group, x in v0 (y and z, both 0, in v1 and v2).
            for l in 0..lanes {
                wave.v[0][l] = first + l as u32;
            }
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
            Fields::Sop { dst, src, imm: None } => {
                self.salu(name, dst, &src);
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

    /// SOP1 and SOP2.
    fn salu(&mut self, name: &str, dst: Option<Operand>, src: &[Operand]) {
        let Some(Operand::Scalar { code, dwords }) = dst else { panic!("{name} is not supported") };
        let mask = if dwords == 2 { !0 } else { 0xFFFF_FFFF };
        let a = self.scalar(src[0], dwords);
        let b = src.get(1).map_or(0, |&b| self.scalar(b, dwords));
        let exec = self.get64(EXEC) & mask;
        let (r, scc) = match name.rsplit_once('_').map_or(name, |n| n.0) {
            "s_mov" => (a, self.scc),
            "s_and" => (a & b, a & b != 0),
            "s_or" => (a | b, a | b != 0),
            "s_xor" => (a ^ b, a ^ b != 0),
            "s_andn2" => (a & !b & mask, a & !b & mask != 0),
            "s_and_saveexec" | "s_or_saveexec" => {
                let new = if name.starts_with("s_and") { a & exec } else { a | exec };
                self.write_scalar(EXEC, dwords, new);
                (exec, new != 0)
            }
            _ => panic!("{name} is not supported"),
        };
        self.scc = scc;
        // (the saved mask is written after EXEC: the destination may be EXEC's source)
        self.write_scalar(code.into(), dwords, r);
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
        let src = |w: &Self, k: usize, l: usize| w.vector(v.src[k], l);
        if name == "v_readfirstlane_b32" {
            let Some(Operand::Scalar { code, .. }) = v.dst else { panic!("{name}: a destination that is no SGPR") };
            self.s[usize::from(code)] = src(self, 0, active.first().copied().unwrap_or(0));
            return;
        }
        // Compares: `v_cmp_<cond>_<type>` and `v_cmpx_...`, a bit per lane in EXEC.
        if let Some(rest) = name.strip_prefix("v_cmpx_").or_else(|| name.strip_prefix("v_cmp_")) {
            let (cond, ty) = rest.rsplit_once('_').expect("a compare's type");
            let mut bits = 0u64;
            for &l in &active {
                let (a, b) = (src(self, 0, l), src(self, 1, l));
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
            let field = |x: u32| if low(c) == 0 { 0 } else { x >> low(b) & (u32::MAX >> (32 - low(c))) };
            self.v[usize::from(reg)][l] = match name {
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
                _ => panic!("{name} is not supported"),
            };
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
