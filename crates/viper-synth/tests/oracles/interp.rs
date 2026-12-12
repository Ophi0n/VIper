//! A console interpreter derived from the table: one wave's registers ([`Wave`]) and
//! [`Wave::step`], which evaluates the entry of an instruction. It knows no opcode: the
//! primitives' meaning ([`un`], [`bin`], [`tri`], [`holds`]) is `spec.rs`'s, written here
//! once and on its own (nothing of `difftest/console.rs` or `dxil.rs` is used, so the two
//! interpreters can be held against each other).
//!
//! MODE is not modelled: floats round to nearest even and keep denormals, and
//! `v_cvt_f16_f32` rounds to nearest even.

use crate::gfx10::{Instruction, NULL, Operand};
use crate::ir::Reg;

use super::spec::{Bin, Bound, Cond, EXEC, Expr, Num, Role, Tri, Un, VCC, bind, bind_modified, constant_halves};

/// One console wave.
pub struct Wave<'a> {
    pub wave64: bool,
    pub lanes: usize,
    pub v: Vec<[u32; 64]>,
    pub s: [u32; 128],
    pub scc: bool,
    /// The dword of memory at a dword-aligned address.
    pub memory: &'a dyn Fn(u64) -> u32,
}

fn float(r: f32, of: &[f32]) -> u32 {
    if !r.is_nan() {
        return r.to_bits();
    }
    of.iter().find(|x| x.is_nan()).map_or(0x7FC0_0000, |x| x.to_bits() | 0x0040_0000)
}

fn f32_to_f16(x: u32) -> u32 {
    let (sign, abs) = (x >> 16 & 0x8000, x & 0x7FFF_FFFF);
    let half = match abs {
        0x7F80_0001.. => 0x7E00 | abs >> 13 & 0x3FF,
        0x4780_0000.. => 0x7C00,
        // A normal half: 13 bits go, ties to even; a carry runs into the exponent, up to infinity.
        0x3880_0000.. => {
            let r = abs - 0x3800_0000;
            (r + 0xFFF + (r >> 13 & 1)) >> 13
        }
        // A denormal half, down to half the least one (which ties to zero).
        0x3300_0000.. => {
            let (shift, m) = (126 - (abs >> 23), abs & 0x7F_FFFF | 0x80_0000);
            (m + (1 << (shift - 1)) - 1 + (m >> shift & 1)) >> shift
        }
        _ => 0,
    };
    sign | half
}

/// Toward zero: the bits that do not fit are dropped, a finite value past the largest
/// half is the largest half.
fn f32_to_f16_rtz(x: u32) -> u32 {
    let (sign, abs) = (x >> 16 & 0x8000, x & 0x7FFF_FFFF);
    let half = match abs {
        0x7F80_0001.. => 0x7E00 | abs >> 13 & 0x3FF,
        0x7F80_0000 => 0x7C00,
        0x4780_0000.. => 0x7BFF,
        0x3880_0000.. => (abs - 0x3800_0000) >> 13,
        0x3300_0000.. => (abs & 0x7F_FFFF | 0x80_0000) >> (126 - (abs >> 23)),
        _ => 0,
    };
    sign | half
}

/// The selector byte `sel` of `perm` over the bytes of `data` (`{a, b}`, `b` low).
fn perm_byte(data: u64, sel: u32) -> u32 {
    let byte = |k: u32| (data >> (8 * k) & 0xFF) as u32;
    match sel {
        13.. => 0xFF,
        12 => 0,
        8..=11 => if byte(2 * (sel - 8) + 1) & 0x80 != 0 { 0xFF } else { 0 },
        _ => byte(sel),
    }
}

/// The middle of three floats, `spec.rs`'s way.
fn med3(a: u32, b: u32, c: u32) -> u32 {
    let nan = |x: u32| f32::from_bits(x).is_nan();
    match (nan(a), nan(b), nan(c)) {
        (true, ..) => bin(Bin::FMin, b, c),
        (_, true, _) => bin(Bin::FMin, a, c),
        (.., true) => bin(Bin::FMin, a, b),
        _ => bin(Bin::FMax, bin(Bin::FMin, a, b), bin(Bin::FMin, bin(Bin::FMax, a, b), c)),
    }
}

fn f16_to_f32(h: u32) -> u32 {
    let (sign, e, f) = (h >> 15 & 1, h >> 10 & 0x1F, h & 0x3FF);
    let magnitude = match e {
        31 => 0x7F80_0000 | f << 13,
        0 => (f as f32 * 2f32.powi(-24)).to_bits(),
        _ => (e + 112) << 23 | f << 13,
    };
    sign << 31 | magnitude
}

pub fn un(op: Un, a: u32) -> u32 {
    let x = f32::from_bits(a);
    match op {
        Un::FAbs => a & 0x7FFF_FFFF,
        Un::FromI32 => (a as i32 as f32).to_bits(),
        Un::FromU32 => (a as f32).to_bits(),
        // (Rust's casts go toward zero, saturate, and give 0 for a NaN)
        Un::ToI32 => f32::from_bits(a) as i32 as u32,
        Un::ToU32 => f32::from_bits(a) as u32,
        Un::Low => a & 0xFFFF,
        Un::F32ToF16 => f32_to_f16(a),
        Un::F32ToF16Rtz => f32_to_f16_rtz(a),
        Un::F16ToF32 => f16_to_f32(a),
        Un::Floor => float(x.floor(), &[x]),
        Un::Ceil => float(x.ceil(), &[x]),
        Un::Trunc => float(x.trunc(), &[x]),
        Un::Rndne => float(x.round_ties_even(), &[x]),
        Un::Fract => float(x - x.floor(), &[x]),
        Un::Rcp => float(1.0 / x, &[x]),
        Un::Clamp if x.is_nan() || x < 0.0 => 0,
        Un::Clamp if x > 1.0 => 0x3F80_0000,
        Un::Clamp => a,
        Un::Popcount => a.count_ones(),
        Un::BitRev => a.reverse_bits(),
        Un::Ffbh if a == 0 => u32::MAX,
        Un::Ffbh => a.leading_zeros(),
        Un::Ffbl if a == 0 => u32::MAX,
        Un::Ffbl => a.trailing_zeros(),
        Un::FfbhI => un(Un::Ffbh, a ^ (a as i32 >> 31) as u32),
    }
}

pub fn bin(op: Bin, a: u32, b: u32) -> u32 {
    let (x, y) = (f32::from_bits(a), f32::from_bits(b));
    let zeros = x == 0.0 && y == 0.0;
    match op {
        Bin::Add => a.wrapping_add(b),
        Bin::Sub => a.wrapping_sub(b),
        Bin::Mul => a.wrapping_mul(b),
        Bin::And => a & b,
        Bin::Or => a | b,
        Bin::Xor => a ^ b,
        Bin::AndNot => a & !b,
        Bin::Shl => a << (b & 31),
        Bin::Shr => a >> (b & 31),
        Bin::Sar => (a as i32 >> (b & 31)) as u32,
        Bin::MinI => (a as i32).min(b as i32) as u32,
        Bin::MaxI => (a as i32).max(b as i32) as u32,
        Bin::MinU => a.min(b),
        Bin::MaxU => a.max(b),
        Bin::FAdd => float(x + y, &[x, y]),
        Bin::FSub => float(x - y, &[x, y]),
        Bin::FMul => float(x * y, &[x, y]),
        Bin::LegacyMul if x == 0.0 || y == 0.0 => 0,
        Bin::LegacyMul => float(x * y, &[x, y]),
        Bin::FMin | Bin::FMax if x.is_nan() => b,
        Bin::FMin | Bin::FMax if y.is_nan() => a,
        Bin::FMin if zeros => a | b,
        Bin::FMax if zeros => a & b,
        Bin::FMin => if x < y { a } else { b },
        Bin::FMax => if x >= y { a } else { b },
        Bin::WithLow => a & 0xFFFF_0000 | b & 0xFFFF,
        Bin::MulHiU => ((u64::from(a) * u64::from(b)) >> 32) as u32,
        Bin::MulHiI => ((i64::from(a as i32) * i64::from(b as i32)) >> 32) as u32,
        // (denormals kept: the output modifier changes nothing)
        Bin::Omod => a,
    }
}

pub fn tri(op: Tri, a: u32, b: u32, c: u32) -> u32 {
    let (offset, width) = (b & 31, c & 31);
    let field = if width == 0 { 0 } else { a >> offset & (u32::MAX >> (32 - width)) };
    match op {
        Tri::Fma => {
            let (x, y, z) = (f32::from_bits(a), f32::from_bits(b), f32::from_bits(c));
            float(x.mul_add(y, z), &[x, y, z])
        }
        Tri::BfeU => field,
        Tri::BfeI if width == 0 => 0,
        Tri::BfeI if offset + width >= 32 => (a as i32 >> offset) as u32,
        Tri::BfeI => ((field << (32 - width)) as i32 >> (32 - width)) as u32,
        Tri::Perm => (0..4).fold(0, |r, k| r | perm_byte(u64::from(a) << 32 | u64::from(b), c >> (8 * k) & 0xFF) << (8 * k)),
        Tri::FMed3 => med3(a, b, c),
    }
}

pub fn holds(cond: Cond, num: Num, a: u32, b: u32) -> bool {
    let order = match num {
        Num::F32 => f32::from_bits(a).partial_cmp(&f32::from_bits(b)),
        Num::I32 => Some((a as i32).cmp(&(b as i32))),
        Num::U32 => Some(a.cmp(&b)),
    };
    use std::cmp::Ordering::{Equal, Greater, Less};
    match cond {
        Cond::Lt => order == Some(Less),
        Cond::Eq => order == Some(Equal),
        Cond::Le => matches!(order, Some(Less | Equal)),
        Cond::Gt => order == Some(Greater),
        Cond::Lg => matches!(order, Some(Less | Greater)),
        Cond::Ge => matches!(order, Some(Greater | Equal)),
        Cond::O => order.is_some(),
        Cond::U => order.is_none(),
        Cond::Nge => !matches!(order, Some(Greater | Equal)),
        Cond::Nlg => !matches!(order, Some(Less | Greater)),
        Cond::Ngt => order != Some(Greater),
        Cond::Nle => !matches!(order, Some(Less | Equal)),
        Cond::Neq => order != Some(Equal),
        Cond::Nlt => order != Some(Less),
    }
}

/// An inline constant by its operand code.
pub fn inline(code: u8) -> u32 {
    const FLOATS: [f32; 8] = [0.5, -0.5, 1.0, -1.0, 2.0, -2.0, 4.0, -4.0];
    match code {
        128..=192 => u32::from(code - 128),
        193..=208 => (192 - i32::from(code)) as u32,
        240..=247 => FLOATS[usize::from(code - 240)].to_bits(),
        // 1 / (2 pi)
        _ => 0x3E22_F983,
    }
}

/// The value of a pure expression over `env` (its `Src` leaves): what the rule checker
/// evaluates both sides of a rewrite with.
pub fn pure(e: &Expr, env: &[u32]) -> u32 {
    let p = |e: &Expr| pure(e, env);
    match e {
        Expr::Src(k) => env[*k],
        Expr::Imm(x) => *x,
        Expr::Un(op, a) => un(*op, p(a)),
        Expr::Bin(op, a, b) => bin(*op, p(a), p(b)),
        Expr::Tri(op, a, b, c) => tri(*op, p(a), p(b), p(c)),
        Expr::Cmp(c, n, a, b) => u32::from(holds(*c, *n, p(a), p(b))),
        Expr::Select(c, t, f) => if p(c) != 0 { p(t) } else { p(f) },
        _ => panic!("{e:?} is not a pure expression"),
    }
}

impl<'a> Wave<'a> {
    /// A wave of `lanes` lanes, every one in EXEC, registers zero.
    pub fn new(wave64: bool, lanes: usize, memory: &'a dyn Fn(u64) -> u32) -> Self {
        let mut w = Wave { wave64, lanes, v: vec![[0; 64]; 256], s: [0; 128], scc: false, memory };
        let live = if lanes == 64 { !0 } else { (1u64 << lanes) - 1 };
        (w.s[usize::from(EXEC)], w.s[usize::from(EXEC) + 1]) = (live as u32, (live >> 32) as u32);
        w
    }

    fn wide(&self, code: u8, dwords: u8) -> u64 {
        (0..usize::from(dwords)).fold(0, |x, k| x | u64::from(self.s[usize::from(code) + k]) << (32 * k))
    }

    /// The lanes EXEC holds.
    fn active(&self) -> Vec<usize> {
        let exec = self.wide(EXEC, 1 + u8::from(self.wave64));
        (0..self.lanes).filter(|l| exec >> l & 1 != 0).collect()
    }

    fn source(&self, b: &Bound, k: usize, lane: usize) -> u64 {
        match (b.entry.roles[k], b.src[k]) {
            (_, Operand::Vector { reg, .. }) => self.v[usize::from(reg)][lane].into(),
            (_, Operand::Scalar { code: NULL, .. }) => 0,
            (Role::Value, Operand::Scalar { code, .. }) => self.s[usize::from(code)].into(),
            (_, Operand::Scalar { code, dwords }) => self.wide(code, dwords),
            (_, Operand::Const(c)) => inline(c).into(),
            (_, Operand::Literal(x)) => x.into(),
            (_, op) => unreachable!("{op:?} is bound to no entry"),
        }
    }

    fn old(&self, b: &Bound, lane: usize) -> u64 {
        match b.dst {
            Some(Operand::Vector { reg, .. }) => self.v[usize::from(reg)][lane].into(),
            Some(Operand::Scalar { code, dwords }) if code != NULL => self.wide(code, dwords),
            _ => 0,
        }
    }

    /// Dword `k` of what the instruction's memory operands address.
    fn load(&self, b: &Bound, k: u8) -> u64 {
        let offset = (b.offset as i64 as u64).wrapping_add(self.source(b, 1, 0)) & !3;
        let Operand::Scalar { code, .. } = b.src[0] else { unreachable!("a memory operand is scalar") };
        let at = offset.wrapping_add(4 * u64::from(k));
        if b.entry.roles[0] == Role::Address {
            return (self.memory)((self.wide(code, 2) & !3).wrapping_add(at)).into();
        }
        let d: [u64; 3] = std::array::from_fn(|i| self.s[usize::from(code) + i].into());
        let (base, records) = (d[0] | (d[1] & 0xFFFF) << 32, d[2]);
        if at + 4 > records {
            return 0;
        }
        (self.memory)(base.wrapping_add(at)).into()
    }

    fn eval(&self, b: &Bound, e: &Expr, lane: usize) -> u64 {
        let x = |e: &Expr| self.eval(b, e, lane);
        let w = |e: &Expr| self.eval(b, e, lane) as u32;
        match e {
            Expr::Src(k) => self.source(b, *k, lane),
            Expr::Old => self.old(b, lane),
            Expr::Scc => self.scc.into(),
            Expr::Vcc => self.wide(VCC, b.mask_dwords()),
            Expr::Exec => self.wide(EXEC, b.mask_dwords()),
            Expr::Imm(k) => (*k).into(),
            Expr::Un(op, a) => un(*op, w(a)).into(),
            Expr::Bin(op, a, c) => bin(*op, w(a), w(c)).into(),
            Expr::Tri(op, a, c, d) => tri(*op, w(a), w(c), w(d)).into(),
            Expr::Cmp(c, n, a, d) => holds(*c, *n, w(a), w(d)).into(),
            Expr::Select(c, t, f) => if x(c) != 0 { x(t) } else { x(f) },
            Expr::Masked(a) | Expr::Broadcast(a) | Expr::AsMask(a) | Expr::MaskWord(a) => x(a),
            Expr::FirstLane(a) => self.eval(b, a, self.active().first().copied().unwrap_or(0)),
            Expr::MaskBit(m) => x(m) >> lane & 1,
            Expr::Any(m) => (x(m) != 0).into(),
            Expr::Ballot(c) => self.active().into_iter().fold(0, |bits, l| bits | u64::from(self.eval(b, c, l) != 0) << l),
            Expr::Both(m, n) => x(m) & x(n),
            Expr::Load(_, k) => self.load(b, *k),
        }
    }

    /// Runs `inst`, or says why the table does not describe it.
    pub fn step(&mut self, inst: &Instruction) -> Result<(), &'static str> {
        let b = bind(inst, self.wave64)?;
        let values: Vec<Expr> = b.entry.writes.iter().map(|w| constant_halves(&b, w.value.clone())).collect();
        self.commit(&b, &values);
        Ok(())
    }

    /// [`Self::step`] of an instruction with its source and output modifiers
    /// ([`Modifiers::apply`]), each write's value rewritten by `host` first: a host's
    /// freedom taken where the table gives one answer (`difftest/oracle.rs`). Gives the
    /// binding.
    pub fn step_modified(&mut self, inst: &Instruction, host: &dyn Fn(&Bound, Expr) -> Expr) -> Result<Bound, &'static str> {
        let (b, m) = bind_modified(inst, self.wave64)?;
        let values: Vec<Expr> = b.entry.writes.iter().map(|w| host(&b, constant_halves(&b, m.apply(&w.value)))).collect();
        self.commit(&b, &values);
        Ok(b)
    }

    /// The value of operand `k` of `b` in `lane`.
    pub fn operand(&self, b: &Bound, k: usize, lane: usize) -> u64 {
        self.source(b, k, lane)
    }

    fn commit(&mut self, b: &Bound, values: &[Expr]) {
        let active = self.active();
        // Every value is computed before any is written.
        let values: Vec<Vec<(usize, u64)>> = values
            .iter()
            .map(|value| match value {
                Expr::Masked(e) => active.iter().map(|&l| (l, self.eval(b, e, l))).collect(),
                e => vec![(0, self.eval(b, e, 0))],
            })
            .collect();
        for (w, lanes) in b.entry.writes.iter().zip(values) {
            for (k, reg) in b.target(w).into_iter().enumerate() {
                for &(lane, x) in &lanes {
                    match reg {
                        Reg::V(r) => self.v[usize::from(r)][lane] = x as u32,
                        Reg::S(code) => self.s[usize::from(code)] = (x >> (32 * k)) as u32,
                        Reg::Scc => self.scc = x != 0,
                        Reg::ModeIeee => unreachable!("MODE is outside this reference model"),
                    }
                }
            }
        }
    }
}
