//! DXIL derived from the table, the smallest useful slice: the pure value expressions,
//! one mapping per primitive ([`Emit::expr`]) and none per opcode, into the translator's
//! own [`Module`].
//!
//! Not lowered, each refused by name: `Fma` (DXIL's `FMad` need not be fused), `FMin` and
//! `FMax` (the host chooses between zeros of both signs), `ToU32` and `ToI32` (out of
//! range is the host's choice in LLVM's terms), loads, and every use of a mask as data.
//!
//! Two backends for what is not straight-line ([`Node`], [`Backend`]):
//!
//! - **per lane**, as the shipped lowering does: a masked region is a branch each
//!   invocation takes by its own bit, a wave loop a loop each invocation leaves on its
//!   own; every register the region writes is joined behind a lane-varying branch;
//! - **wave-faithful**: the region is entered by the whole host wave when any lane takes
//!   it (`WaveActiveAnyTrue`), scalar-class instructions run once in it, lane-class writes
//!   are selects on the lane's own bit. Joins of scalar registers then sit behind a
//!   uniform branch with uniform inputs.
//!
//! The wave-faithful form computes the console's wave semantics on the host's waves. It
//! stores what the console stores for a program whose results do not depend on how
//! invocations are grouped; for any other it needs the host wave to be the console's
//! (`docs/viper/vir-design.md`, "Target-specialised backends"; `tests.rs` runs both
//! kinds under several partitions).

use std::collections::HashMap;

use crate::emit::bitcode::interp::capture;
use crate::emit::bitcode::{Attr, Bin as B, Cast, Module, Term, Ty, V, pred};
use crate::emit::shader::{Shader, flags};
use crate::gfx10::{Instruction, Operand};
use crate::ir::Reg;

use super::effects::{Why, effects};
use super::enc;
use super::harness::{OUTPUTS, THREADS};
use super::spec::{Bin, Bound, Cond, Dst, Expr, Num, Tri, Un, bind};

/// What an expression's leaves are in the module.
pub struct Leaves<'a> {
    pub src: &'a [V],
    pub old: V,
    /// The lane's bit of the write mask; `None` where every lane that arrives writes.
    pub guard: Option<V>,
    pub scc: Option<V>,
}

pub struct Emit<'a> {
    pub m: &'a mut Module,
    pub block: usize,
}

impl Emit<'_> {
    fn i32(&mut self, x: u32) -> V {
        self.m.i32(x)
    }

    fn bin(&mut self, op: B, a: V, b: V) -> V {
        self.m.bin(self.block, op, a, b)
    }

    fn float(&mut self, x: V) -> V {
        let f32t = self.m.float();
        self.m.cast(self.block, Cast::Bitcast, x, f32t)
    }

    fn int(&mut self, x: V) -> V {
        let i32t = self.m.int(32);
        self.m.cast(self.block, Cast::Bitcast, x, i32t)
    }

    /// `dx.op.<name>(opcode, args..)`, declared as the shipped lowering declares it: a
    /// written module needs the declaration's pointer type, and carries its attribute.
    pub fn op(&mut self, name: &str, ret: Ty, opcode: u32, args: &[V]) -> V {
        let mut all = vec![self.m.i32(opcode)];
        all.extend_from_slice(args);
        let params = all.iter().map(|&a| self.m.type_of(a)).collect();
        let ty = self.m.func_ty(ret, params);
        self.m.ptr(ty);
        let attr = match name {
            n if n.starts_with("rawBufferLoad") => Attr::ReadOnly,
            n if n.starts_with("rawBufferStore") || n.starts_with("wave") => Attr::NoUnwind,
            _ => Attr::ReadNone,
        };
        let f = self.m.function(&format!("dx.op.{name}"), ty, Some(attr), false);
        self.m.call(self.block, f, all)
    }

    /// The dword at byte `offset` of the raw buffer `from`.
    fn load(&mut self, from: V, offset: V) -> V {
        let i32t = self.m.int(32);
        let loaded_ty = self.m.named_struct("dx.types.ResRet.i32", vec![i32t; 5]);
        let (undef, one8, align) = (self.m.undef(i32t), self.m.i8(1), self.m.i32(4));
        let loaded = self.op("rawBufferLoad.i32", loaded_ty, 139, &[from, offset, undef, one8, align]);
        self.m.extract(self.block, loaded, 0)
    }

    fn float_bin(&mut self, op: B, a: V, b: V) -> V {
        let (a, b) = (self.float(a), self.float(b));
        let r = self.bin(op, a, b);
        self.int(r)
    }

    fn select(&mut self, c: V, t: V, f: V) -> V {
        self.m.select(self.block, c, t, f)
    }

    fn cmp(&mut self, p: u8, a: V, b: V) -> V {
        self.m.cmp(self.block, p, a, b)
    }

    /// f32 bits to f16 bits, to nearest even, on the bits (the steps of `interp.rs`).
    fn f32_to_f16(&mut self, x: V) -> V {
        let k = |e: &mut Self, x: u32| e.i32(x);
        let (k13, k16, k23, one) = (k(self, 13), k(self, 16), k(self, 23), k(self, 1));
        let (m31, m5) = (k(self, 0x7FFF_FFFF), k(self, 31));
        let abs = self.bin(B::And, x, m31);
        let sign = self.bin(B::LShr, x, k16);
        let sign_bit = k(self, 0x8000);
        let sign = self.bin(B::And, sign, sign_bit);
        let payload = self.bin(B::LShr, abs, k13);
        let (m10, quiet) = (k(self, 0x3FF), k(self, 0x7E00));
        let payload = self.bin(B::And, payload, m10);
        let nan = self.bin(B::Or, payload, quiet);
        let bias = k(self, 0x3800_0000);
        let r = self.bin(B::Sub, abs, bias);
        let odd = self.bin(B::LShr, r, k13);
        let odd = self.bin(B::And, odd, one);
        let (below_half, m23, hidden) = (k(self, 0xFFF), k(self, 0x7F_FFFF), k(self, 0x80_0000));
        let normal = self.bin(B::Add, r, below_half);
        let normal = self.bin(B::Add, normal, odd);
        let normal = self.bin(B::LShr, normal, k13);
        let e = self.bin(B::LShr, abs, k23);
        let k126 = k(self, 126);
        let shift = self.bin(B::Sub, k126, e);
        let shift = self.bin(B::And, shift, m5);
        let less = self.bin(B::Sub, shift, one);
        let less = self.bin(B::And, less, m5);
        let m = self.bin(B::And, abs, m23);
        let m = self.bin(B::Or, m, hidden);
        let half = self.bin(B::Shl, one, less);
        let half = self.bin(B::Sub, half, one);
        let even = self.bin(B::LShr, m, shift);
        let even = self.bin(B::And, even, one);
        let denormal = self.bin(B::Add, m, half);
        let denormal = self.bin(B::Add, denormal, even);
        let denormal = self.bin(B::LShr, denormal, shift);
        let mut h = k(self, 0);
        for (from, value) in [(0x3300_0000, denormal), (0x3880_0000, normal), (0x4780_0000, k(self, 0x7C00)), (0x7F80_0001, nan)] {
            let from = k(self, from);
            let at_least = self.cmp(pred::IUGE, abs, from);
            h = self.select(at_least, value, h);
        }
        self.bin(B::Or, sign, h)
    }

    fn bfe(&mut self, a: V, offset: V, width: V, signed: bool) -> V {
        let (m5, one, zero, k32) = (self.i32(31), self.i32(1), self.i32(0), self.i32(32));
        let (o, w) = (self.bin(B::And, offset, m5), self.bin(B::And, width, m5));
        let shifted = self.bin(B::LShr, a, o);
        let mask = self.bin(B::Shl, one, w);
        let mask = self.bin(B::Sub, mask, one);
        let field = self.bin(B::And, shifted, mask);
        if !signed {
            return field;
        }
        let left = self.bin(B::Sub, k32, w);
        let left = self.bin(B::And, left, m5);
        let extended = self.bin(B::Shl, field, left);
        let extended = self.bin(B::AShr, extended, left);
        let end = self.bin(B::Add, o, w);
        let past = self.cmp(pred::IUGE, end, k32);
        let whole = self.bin(B::AShr, a, o);
        let r = self.select(past, whole, extended);
        let none = self.cmp(pred::EQ, w, zero);
        self.select(none, zero, r)
    }

    /// The value of `e`: an `i32`, or an `i1` for a boolean.
    pub fn expr(&mut self, e: &Expr, at: &Leaves) -> Result<V, &'static str> {
        let i32t = self.m.int(32);
        Ok(match e {
            Expr::Src(k) => at.src[*k],
            Expr::Old => at.old,
            Expr::Scc => at.scc.ok_or("SCC before it is written")?,
            Expr::Imm(x) => self.i32(*x),
            Expr::Un(op, a) => {
                let a = self.expr(a, at)?;
                match op {
                    Un::FAbs => {
                        let m = self.i32(0x7FFF_FFFF);
                        self.bin(B::And, a, m)
                    }
                    Un::Low => {
                        let m = self.i32(0xFFFF);
                        self.bin(B::And, a, m)
                    }
                    Un::FromI32 | Un::FromU32 => {
                        let f32t = self.m.float();
                        let cast = if *op == Un::FromI32 { Cast::SiToFp } else { Cast::UiToFp };
                        let f = self.m.cast(self.block, cast, a, f32t);
                        self.int(f)
                    }
                    Un::F32ToF16 => self.f32_to_f16(a),
                    Un::F16ToF32 => {
                        let f32t = self.m.float();
                        let f = self.op("legacyF16ToF32", f32t, 131, &[a]);
                        self.int(f)
                    }
                    Un::ToI32 | Un::ToU32 => return Err("a float to integer conversion (out of range is the host's choice)"),
                    _ => return Err("an operation the proof of concept does not lower"),
                }
            }
            Expr::Bin(op, a, b) => {
                let (a, b) = (self.expr(a, at)?, self.expr(b, at)?);
                let shift = |e: &mut Self, op| {
                    let m5 = e.i32(31);
                    let by = e.bin(B::And, b, m5);
                    e.bin(op, a, by)
                };
                match op {
                    Bin::Add => self.bin(B::Add, a, b),
                    Bin::Sub => self.bin(B::Sub, a, b),
                    Bin::Mul => self.bin(B::Mul, a, b),
                    Bin::And => self.bin(B::And, a, b),
                    Bin::Or => self.bin(B::Or, a, b),
                    Bin::Xor => self.bin(B::Xor, a, b),
                    Bin::AndNot => {
                        let ones = self.i32(u32::MAX);
                        let not = self.bin(B::Xor, b, ones);
                        self.bin(B::And, a, not)
                    }
                    Bin::Shl => shift(self, B::Shl),
                    Bin::Shr => shift(self, B::LShr),
                    Bin::Sar => shift(self, B::AShr),
                    Bin::MaxI => self.op("binary.i32", i32t, 37, &[a, b]),
                    Bin::MinI => self.op("binary.i32", i32t, 38, &[a, b]),
                    Bin::MaxU => self.op("binary.i32", i32t, 39, &[a, b]),
                    Bin::MinU => self.op("binary.i32", i32t, 40, &[a, b]),
                    Bin::FAdd => self.float_bin(B::Add, a, b),
                    Bin::FSub => self.float_bin(B::Sub, a, b),
                    Bin::FMul => self.float_bin(B::Mul, a, b),
                    // The rule `or` of `rules.rs`, checked there.
                    Bin::LegacyMul => {
                        let (fa, fb, zero) = (self.float(a), self.float(b), self.m.f32(0));
                        let (za, zb) = (self.cmp(pred::OEQ, fa, zero), self.cmp(pred::OEQ, fb, zero));
                        let either = self.bin(B::Or, za, zb);
                        let product = self.float_bin(B::Mul, a, b);
                        let plus_zero = self.i32(0);
                        self.select(either, plus_zero, product)
                    }
                    Bin::WithLow => {
                        let (high, low) = (self.i32(0xFFFF_0000), self.i32(0xFFFF));
                        let (kept, new) = (self.bin(B::And, a, high), self.bin(B::And, b, low));
                        self.bin(B::Or, kept, new)
                    }
                    Bin::FMin | Bin::FMax => return Err("a float minimum or maximum (the host chooses between zeros)"),
                    Bin::MulHiU | Bin::MulHiI | Bin::Omod => return Err("an operation the proof of concept does not lower"),
                }
            }
            Expr::Tri(op, a, b, c) => {
                let (a, b, c) = (self.expr(a, at)?, self.expr(b, at)?, self.expr(c, at)?);
                match op {
                    Tri::BfeU => self.bfe(a, b, c, false),
                    Tri::BfeI => self.bfe(a, b, c, true),
                    Tri::Fma => return Err("a fused multiply-add (FMad need not be fused)"),
                    Tri::Perm | Tri::FMed3 => return Err("an operation the proof of concept does not lower"),
                }
            }
            Expr::Cmp(cond, num, a, b) => {
                let (a, b) = (self.expr(a, at)?, self.expr(b, at)?);
                let p = match (num, cond) {
                    (Num::F32, c) => {
                        use Cond::*;
                        let p = match c {
                            Lt => pred::OLT,
                            Eq => pred::OEQ,
                            Le => pred::OLE,
                            Gt => pred::OGT,
                            Lg => pred::ONE,
                            Ge => pred::OGE,
                            O => pred::ORD,
                            U => pred::UNO,
                            Nge => pred::ULT,
                            Nlg => pred::UEQ,
                            Ngt => pred::ULE,
                            Nle => pred::UGT,
                            Neq => pred::UNE,
                            Nlt => pred::UGE,
                        };
                        let (a, b) = (self.float(a), self.float(b));
                        return Ok(self.cmp(p, a, b));
                    }
                    (_, Cond::Eq) => pred::EQ,
                    (_, Cond::Lg) => pred::NE,
                    (Num::I32, Cond::Lt) => pred::SLT,
                    (Num::I32, Cond::Le) => pred::SLE,
                    (Num::I32, Cond::Gt) => pred::SGT,
                    (Num::I32, Cond::Ge) => pred::SGE,
                    (_, Cond::Lt) => pred::IULT,
                    (_, Cond::Le) => pred::IULE,
                    (_, Cond::Gt) => pred::IUGT,
                    (_, Cond::Ge) => pred::IUGE,
                    _ => return Err("a float condition on integers"),
                };
                self.cmp(p, a, b)
            }
            Expr::Select(c, t, f) => {
                let (c, t, f) = (self.expr(c, at)?, self.expr(t, at)?, self.expr(f, at)?);
                self.select(c, t, f)
            }
            Expr::Masked(a) => {
                let new = self.expr(a, at)?;
                match at.guard {
                    Some(guard) => self.select(guard, new, at.old),
                    None => new,
                }
            }
            // The lane's own bit of the mask of lanes where the boolean holds.
            Expr::Ballot(c) => {
                let c = self.expr(c, at)?;
                match at.guard {
                    Some(guard) => self.bin(B::And, guard, c),
                    None => c,
                }
            }
            Expr::Broadcast(a) => self.expr(a, at)?,
            Expr::FirstLane(a) if at.guard.is_none() => {
                let a = self.expr(a, at)?;
                self.op("waveReadLaneFirst.i32", i32t, 118, &[a])
            }
            _ => return Err("outside the pure slice (a mask as data, a load, a first lane under a mask)"),
        })
    }
}

/// A console program in the two shapes compilers give masked code, beside straight code.
pub enum Node {
    Code(Vec<u32>),
    /// `test` (one compare into VCC), `s_and_saveexec_b32 s20, vcc`, `s_cbranch_execz`
    /// over `body`, `s_mov_b32 exec_lo, s20`.
    If { test: Vec<u32>, body: Vec<u32> },
    /// `s_mov_b32 s20, exec_lo`; `test`, `s_and_b32 exec_lo, exec_lo, vcc`,
    /// `s_cbranch_execz` out, `body`, `s_branch` back; `s_mov_b32 exec_lo, s20`.
    Loop { test: Vec<u32>, body: Vec<u32> },
}

/// The console code of `nodes`: what the hand-written console interpreter runs.
pub fn console_words(nodes: &[Node]) -> Vec<u32> {
    let w = |name: &str, dst: u32, src: &[u32]| enc::words(name, dst, src, 0);
    let restore = || w("s_mov_b32", enc::EXEC, &[20]);
    let mut out = Vec::new();
    for node in nodes {
        match node {
            Node::Code(words) => out.extend_from_slice(words),
            Node::If { test, body } => {
                out.extend_from_slice(test);
                out.extend(w("s_and_saveexec_b32", 20, &[enc::VCC]));
                out.push(enc::sopp("s_cbranch_execz", body.len() as i16));
                out.extend_from_slice(body);
                out.extend(restore());
            }
            Node::Loop { test, body } => {
                out.extend(w("s_mov_b32", 20, &[enc::EXEC]));
                out.extend_from_slice(test);
                out.extend(w("s_and_b32", enc::EXEC, &[enc::EXEC, enc::VCC]));
                out.push(enc::sopp("s_cbranch_execz", body.len() as i16 + 1));
                out.extend_from_slice(body);
                out.push(enc::sopp("s_branch", -(test.len() as i16 + body.len() as i16 + 3)));
                out.extend(restore());
            }
        }
    }
    out
}

/// Whether `nodes` store the same however invocations are grouped into waves, by a
/// sufficient condition on what the table says each instruction reads and writes: no
/// first-lane read, and no read of a scalar register a wave wrote under a mask (in a
/// region or a loop) outside that region, before every wave writes it again. Inside the
/// region the lanes that read it are lanes the wave wrote it for; outside, a lane reads
/// what the other lanes of its wave decided. `Err` names the instruction that breaks it.
///
/// This is the eligibility predicate of the wave-faithful backend in the small: masks
/// read as numbers, cross-lane operations and group-shared memory cannot be written in a
/// [`Node`] at all, and a full predicate refuses them by the same table.
pub fn grouping_free(nodes: &[Node]) -> Result<(), String> {
    // Scalar registers whose value a wave decided together.
    let mut together: Vec<Reg> = Vec::new();
    let mut scan = |words: &[u32], masked: bool| -> Result<(), String> {
        let mut own = Vec::new();
        for inst in decode(words) {
            let b = bind(&inst, false).map_err(String::from)?;
            let name = b.entry.name;
            let mut first_lane = false;
            b.entry.writes.iter().for_each(|w| w.value.walk(&mut |e| first_lane |= matches!(e, Expr::FirstLane(_))));
            if first_lane {
                return Err(format!("{name} reads a first lane"));
            }
            let fx = effects(&b);
            let reads = fx.read(|why| !matches!(why, Why::Kept | Why::WriteMask));
            if let Some(reg) = reads.iter().find(|r| together.contains(r) && !own.contains(*r)) {
                return Err(format!("{name} reads {reg:?}, which a wave wrote under a mask"));
            }
            let scalars = fx.writes.iter().copied().filter(|r| !matches!(r, Reg::V(_)));
            if masked {
                own.extend(scalars);
            } else {
                together.retain(|r| !fx.writes.contains(r));
            }
        }
        together.extend(own);
        Ok(())
    };
    for node in nodes {
        match node {
            Node::Code(words) => scan(words, false)?,
            Node::If { test, body } => scan(test, false).and_then(|()| scan(body, true))?,
            Node::Loop { test, body } => scan(&[test.clone(), body.clone()].concat(), true)?,
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    PerLane,
    Wave,
}

/// The joins a module was given, by the class of the register joined.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Joins {
    /// Of scalar registers (SGPR dwords, SCC).
    pub scalar: usize,
    /// Of them: behind a branch the whole wave takes together, of values that are the
    /// wave's on every edge.
    pub scalar_uniform: usize,
    pub lane: usize,
}

struct Lower {
    m: Module,
    block: usize,
    regs: HashMap<Reg, V>,
    backend: Backend,
    joins: Joins,
}

fn decode(words: &[u32]) -> Vec<Instruction> {
    let mut all = words.to_vec();
    all.push(enc::sopp("s_endpgm", 0));
    let mut insts = crate::gfx10::decode(&enc::bytes(&all)).expect("console code");
    insts.pop();
    insts
}

impl Lower {
    fn emit(&mut self) -> Emit<'_> {
        Emit { m: &mut self.m, block: self.block }
    }

    fn reg(&mut self, reg: Reg) -> V {
        let zero = self.m.i32(0);
        *self.regs.entry(reg).or_insert(zero)
    }

    fn source(&mut self, op: &Operand) -> Result<V, &'static str> {
        match *op {
            Operand::Vector { reg, .. } => Ok(self.reg(Reg::V(reg))),
            Operand::Scalar { code, dwords: 1 } if code < 106 => Ok(self.reg(Reg::S(code))),
            Operand::Const(c) => Ok(self.m.i32(super::interp::inline(c))),
            Operand::Literal(x) => Ok(self.m.i32(x)),
            _ => Err("a source that is no plain register or number"),
        }
    }

    fn leaves(&mut self, b: &Bound, target: Option<Reg>) -> Result<(Vec<V>, V), &'static str> {
        let src = b.src.iter().map(|op| self.source(op)).collect::<Result<Vec<V>, _>>()?;
        let old = match target {
            Some(reg @ (Reg::S(_) | Reg::V(_))) => self.reg(reg),
            _ => self.m.i32(0),
        };
        Ok((src, old))
    }

    /// One table instruction: a lane-class write under `guard`, a scalar-class one as it is.
    fn inst(&mut self, inst: &Instruction, guard: Option<V>) -> Result<(), &'static str> {
        let b = bind(inst, false)?;
        let mut written = Vec::new();
        for w in &b.entry.writes {
            let target = b.target(w).first().copied();
            if !matches!(w.dst, Dst::Operand(0) | Dst::Scc) {
                return Err("a write of a mask");
            }
            let (src, old) = self.leaves(&b, target)?;
            let scc = self.regs.get(&Reg::Scc).copied();
            let v = self.emit().expr(&w.value, &Leaves { src: &src, old, guard, scc })?;
            written.extend(target.map(|reg| (reg, v)));
        }
        self.regs.extend(written);
        Ok(())
    }

    fn code(&mut self, words: &[u32], guard: Option<V>) -> Result<(), &'static str> {
        decode(words).iter().try_for_each(|i| self.inst(i, guard))
    }

    /// The lane's own answer to `test`, a compare into VCC.
    fn test(&mut self, words: &[u32]) -> Result<V, &'static str> {
        let [inst] = &decode(words)[..] else { return Err("a test of more than one instruction") };
        let b = bind(inst, false)?;
        let [w] = &b.entry.writes[..] else { return Err("a test that is no compare") };
        let (src, old) = self.leaves(&b, None)?;
        self.emit().expr(&w.value, &Leaves { src: &src, old, guard: None, scc: None })
    }

    /// The registers `words` write that a join must carry (masks and SCC aside).
    fn written(words: &[u32]) -> Vec<Reg> {
        let mut regs: Vec<Reg> = decode(words).iter().filter_map(|i| bind(i, false).ok()).flat_map(|b| effects(&b).writes).collect();
        regs.retain(|r| matches!(r, Reg::V(_)) || matches!(r, Reg::S(c) if *c < 106));
        regs.sort();
        regs.dedup();
        regs
    }

    fn count(&mut self, reg: Reg) {
        match reg {
            Reg::V(_) => self.joins.lane += 1,
            _ => {
                self.joins.scalar += 1;
                self.joins.scalar_uniform += usize::from(self.backend == Backend::Wave);
            }
        }
    }

    fn any(&mut self, lane: V) -> V {
        let i1 = self.m.int(1);
        self.emit().op("waveAnyTrue", i1, 113, &[lane])
    }

    fn masked(&mut self, test: &[u32], body: &[u32]) -> Result<(), &'static str> {
        let i32t = self.m.int(32);
        let own = self.test(test)?;
        let before = self.block;
        let (inside, join) = (self.m.new_block(), self.m.new_block());
        let regs = Self::written(body);
        let old: Vec<V> = regs.iter().map(|&r| self.reg(r)).collect();
        // Per lane each invocation asks its own bit; wave-faithful, the wave asks whether any does.
        let (enter, guard) = match self.backend {
            Backend::PerLane => (own, None),
            Backend::Wave => (self.any(own), Some(own)),
        };
        self.m.terminate(before, Term::CondBr(enter, inside, join));
        self.block = inside;
        self.code(body, guard)?;
        self.m.terminate(inside, Term::Br(join));
        self.block = join;
        self.regs.remove(&Reg::Scc);
        for (&reg, &old) in regs.iter().zip(&old) {
            let phi = self.m.phi(join, i32t);
            self.m.set_phi(phi, vec![(self.regs[&reg], inside), (old, before)]);
            self.regs.insert(reg, phi);
            self.count(reg);
        }
        Ok(())
    }

    fn wave_loop(&mut self, test: &[u32], body: &[u32]) -> Result<(), &'static str> {
        let (i32t, i1) = (self.m.int(32), self.m.int(1));
        let before = self.block;
        let (head, inside, after) = (self.m.new_block(), self.m.new_block(), self.m.new_block());
        let regs = Self::written(body);
        let old: Vec<V> = regs.iter().map(|&r| self.reg(r)).collect();
        self.m.terminate(before, Term::Br(head));
        self.block = head;
        let phis: Vec<V> = regs.iter().map(|_| self.m.phi(head, i32t)).collect();
        self.regs.extend(regs.iter().copied().zip(phis.iter().copied()));
        // Wave-faithful: the lanes still going round, each by its own flag.
        let active = (self.backend == Backend::Wave).then(|| self.m.phi(head, i1));
        let own = self.test(test)?;
        let (enter, guard) = match active {
            None => (own, None),
            Some(active) => {
                let live = self.m.bin(head, B::And, active, own);
                (self.any(live), Some(live))
            }
        };
        self.m.terminate(head, Term::CondBr(enter, inside, after));
        self.block = inside;
        self.code(body, guard)?;
        self.m.terminate(inside, Term::Br(head));
        for ((&reg, &phi), &old) in regs.iter().zip(&phis).zip(&old) {
            self.m.set_phi(phi, vec![(old, before), (self.regs[&reg], inside)]);
            self.regs.insert(reg, phi);
            self.count(reg);
        }
        if let (Some(active), Some(live)) = (active, guard) {
            let yes = self.m.bool(true);
            self.m.set_phi(active, vec![(yes, before), (live, inside)]);
        }
        self.regs.remove(&Reg::Scc);
        self.block = after;
        Ok(())
    }
}

/// The module of `nodes` in `backend`: it reads a thread's three input dwords from the
/// buffer at heap slot 1 and the four root constants from slot 2, and stores `v8` to `v11`
/// to slot 0, as the harness's console programs do.
pub fn module(nodes: &[Node], backend: Backend) -> Result<(Module, Joins), &'static str> {
    let mut m = Module::default();
    let block = m.new_block();
    let (i1, i8t) = (m.int(1), m.int(8));
    let pointer = m.ptr(i8t);
    let handle_ty = m.named_struct("dx.types.Handle", vec![pointer]);
    let no = m.int_const(i1, 0);
    let mut e = Emit { m: &mut m, block };
    let [output, input, constants] = [0, 1, 2].map(|slot| {
        let slot = e.m.i32(slot);
        e.op("createHandleFromHeap", handle_ty, 218, &[slot, no, no])
    });
    let constants = [0, 4, 8, 12].map(|offset| {
        let offset = e.m.i32(offset);
        e.load(constants, offset)
    });
    lowered(m, block, [output, input], constants, nodes, backend)
}

/// A finished container of `nodes` in `backend`, and its module as written. What a
/// container needs and [`module`] leaves out comes from the translator's own [`Shader`]:
/// `main`, the metadata, the parts, the hash, and views a root signature can bind. The
/// four root constants are the constant buffer `b0` (space 0), read with
/// `cbufferLoadLegacy`; a thread's input dwords come from the raw buffer `t0` and its
/// results go to the raw buffer `u0`, both root views in `emit::ROOT_CBV_SPACE`. A group
/// is 64 threads. A module with a wave operation declares the wave-operations feature;
/// `wave` is the `WaveSize` the program requires of the host (`None`: any).
pub fn container(nodes: &[Node], backend: Backend, wave: Option<u32>) -> Result<(Vec<u8>, Module, Joins), &'static str> {
    let mut s = Shader::new(false);
    s.threads = Some([THREADS, 1, 1]);
    s.wave_size = wave;
    s.user_data = 4;
    let (cbuffer, output, input) = (s.user_data_handle(), s.root_uav_handle(0), s.root_srv_handle(0));
    let row = s.m.i32(0);
    let loaded = s.op(s.entry, "cbufferLoadLegacy.i32", Attr::ReadOnly, s.t.cbuf_ret, 59, &[cbuffer, row]);
    let constants = [0, 1, 2, 3].map(|n| s.m.extract(s.entry, loaded, n));
    let (m, joins) = lowered(std::mem::take(&mut s.m), s.entry, [output, input], constants, nodes, backend)?;
    s.m = m;
    if s.m.usage().wave_ops {
        s.flags |= flags::WAVE_OPS;
    }
    let (bytes, written) = capture(|| s.finish());
    Ok((bytes, written.ok_or("the finished module was not captured")?, joins))
}

/// `nodes` lowered into `m` from `block` on: a thread's three input dwords read from
/// `input`, `s0` to `s3` being `constants`, and `v8` to `v11` stored to `output`.
fn lowered(m: Module, block: usize, [output, input]: [V; 2], constants: [V; 4], nodes: &[Node], backend: Backend) -> Result<(Module, Joins), &'static str> {
    let mut l = Lower { m, block, regs: HashMap::new(), backend, joins: Joins::default() };
    let (i32t, void) = (l.m.int(32), l.m.void());
    let (zero, undef) = (l.m.i32(0), l.m.undef(i32t));
    let (one8, align, two) = (l.m.i8(1), l.m.i32(4), l.m.i32(2));
    let thread = l.emit().op("threadIdInGroup.i32", i32t, 95, &[zero]);
    let at = l.m.bin(l.block, B::Shl, thread, two);
    l.regs.insert(Reg::V(0), thread);
    for n in 0..3 {
        let column = l.m.i32(4 * THREADS * n);
        let offset = l.m.bin(l.block, B::Add, at, column);
        let x = l.emit().load(input, offset);
        l.regs.insert(Reg::V(1 + n as u8), x);
    }
    for (n, x) in constants.into_iter().enumerate() {
        l.regs.insert(Reg::S(n as u8), x);
    }
    for node in nodes {
        match node {
            Node::Code(words) => l.code(words, None)?,
            Node::If { test, body } => l.masked(test, body)?,
            Node::Loop { test, body } => l.wave_loop(test, body)?,
        }
    }
    for n in 0..OUTPUTS as u32 {
        let x = l.reg(Reg::V(8 + n as u8));
        let column = l.m.i32(4 * THREADS * n);
        let offset = l.m.bin(l.block, B::Add, at, column);
        l.emit().op("rawBufferStore.i32", void, 140, &[output, offset, undef, x, undef, undef, undef, one8, align]);
    }
    l.m.terminate(l.block, Term::Ret);
    Ok((l.m, l.joins))
}
