//! A finished [`Module`] read symbolically for one thread ([`stores`]): what it stores,
//! as SMT-LIB terms over the dwords of one buffer the caller leaves free, every float
//! operation as the host model of `vir/smt_fp.rs` has it (denormals, FMad, fast-math
//! flags and NaN payloads as free as DXIL leaves them). The translation of a console
//! program is then held against the console's semantics by the solver, for every input:
//! translation validation of straight-line code.
//!
//! Mounted under `interp` (`dxil.rs`) for the module's private parts. Everything that
//! does not depend on the free dwords is computed as `dxil.rs` computes it (handles,
//! addresses, constants); a branch on a free value, a loop past [`BLOCKS`], memory other
//! than buffers and the `dx.op`s not read here are refused with their name.

use super::{Host, binary, cast, compare, int_bin, mask};
use crate::emit::bitcode::{Bin, Cast, Const, Module, Op, Term, TypeDef, V};
use crate::emit::vir::smt::hex;
use crate::emit::vir::smt_fp::Host as Fp;

/// Blocks run before a module is taken not to be straight-line code.
const BLOCKS: usize = 1000;

#[derive(Debug, Clone)]
enum Val {
    Known(u64),
    /// A bit-vector term, or a boolean one of an `i1`.
    Term(String),
    /// A `Float32` term, and its bits where a load or a bitcast gives them exactly.
    Float(String, Option<String>),
    /// A `Float64` term.
    Double(String),
    Undef,
}

struct Reader<'a, 'q> {
    m: &'a Module,
    host: &'a Host,
    lane: u32,
    input: usize,
    word: &'a dyn Fn(usize, usize) -> Option<String>,
    h: &'a mut Fp<'q>,
    vals: Vec<Vec<Val>>,
    stored: Vec<(usize, usize, String)>,
    assumed: Vec<String>,
}

/// What a thread stores, as `(buffer, dword, bits)`, and what of the host the reading
/// assumed beyond the host model (a wave operation's lanes).
pub(crate) struct Stored {
    pub stored: Vec<(usize, usize, String)>,
    pub assumed: Vec<String>,
}

/// What thread `lane` of a group stores: `m` run against `host`, but for the dwords
/// `word(buffer, k)` gives a term of; every dword of buffer `input` must be one (`None`
/// there: a dword the question does not leave free, which is refused).
pub(crate) fn stores(m: &Module, host: &Host, lane: u32, input: usize, word: &dyn Fn(usize, usize) -> Option<String>, h: &mut Fp) -> Result<Stored, String> {
    let vals = m.insts.iter().map(|_| Vec::new()).collect();
    let mut r = Reader { m, host, lane, input, word, h, vals, stored: Vec::new(), assumed: Vec::new() };
    r.run()?;
    Ok(Stored { stored: r.stored, assumed: r.assumed })
}

/// What the reading assumes of a wave operation in thread 0: that it runs in the first
/// lane of its host wave, every lane of which is active.
pub(crate) const FIRST_LANE: &str = "host: thread 0 is lane 0 of its host wave and every lane of that wave is active";

/// `dx.op` Bfrev (30), Countbits (31), FirstbitLo (32), FirstbitHi (33) and FirstbitSHi
/// (34) of the word `x`, as `dxil.rs` `unary` runs them: the first two of their names,
/// the three others the index of the bit found, from the bottom (32) or from the top,
/// all ones where there is none.
fn bits_op(opcode: i64, x: &str) -> String {
    let first = |x: &str, from_top: bool| {
        (0..32).rev().fold("#xffffffff".to_string(), |rest, n| {
            let bit = if from_top { 31 - n } else { n };
            format!("(ite (= ((_ extract {bit} {bit}) {x}) #b1) {} {rest})", hex(n))
        })
    };
    match opcode {
        30 => format!("(concat {})", (0..32).map(|k| format!("((_ extract {k} {k}) {x})")).collect::<Vec<_>>().join(" ")),
        31 => format!("(bvadd {})", (0..32).map(|k| format!("((_ zero_extend 31) ((_ extract {k} {k}) {x}))")).collect::<Vec<_>>().join(" ")),
        32 => first(x, false),
        33 => first(x, true),
        _ => first(&format!("(bvxor {x} (bvashr {x} #x0000001f))"), true),
    }
}

/// `dx.op` Ibfe (`signed`) and Ubfe of `value`, as `dxil.rs` `bfe` runs them.
pub(crate) fn bfe_term(width: &str, offset: &str, value: &str, signed: bool) -> String {
    let shr = if signed { "bvashr" } else { "bvlshr" };
    let (w, o) = (format!("(bvand {width} #x0000001f)"), format!("(bvand {offset} #x0000001f)"));
    let up = format!("(bvshl {value} (bvsub #x00000020 (bvadd {w} {o})))");
    let inside = format!("({shr} {up} (bvsub #x00000020 {w}))");
    format!("(ite (= {w} #x00000000) #x00000000 (ite (bvult (bvadd {w} {o}) #x00000020) {inside} ({shr} {value} {o})))")
}

/// `dx.op` Bfi, as `dxil.rs` `bfi` runs it.
pub(crate) fn bfi_term(width: &str, offset: &str, insert: &str, base: &str) -> String {
    let (w, o) = (format!("(bvand {width} #x0000001f)"), format!("(bvand {offset} #x0000001f)"));
    let mask = format!("(bvshl (bvsub (bvshl #x00000001 {w}) #x00000001) {o})");
    format!("(bvor (bvand (bvshl {insert} {o}) {mask}) (bvand {base} (bvnot {mask})))")
}

impl Reader<'_, '_> {
    fn run(&mut self) -> Result<(), String> {
        let (mut b, mut from) = (0, usize::MAX);
        for _ in 0..BLOCKS {
            let blk = &self.m.blocks[b];
            let mut joined = Vec::new();
            for &p in &blk.phis {
                let Op::Phi(incoming) = &self.m.insts[p as usize].op else { unreachable!("a phi") };
                let (v, _) = incoming.iter().find(|(_, q)| *q == from).ok_or_else(|| format!("%{p} has no value from b{from}"))?;
                joined.push((p, self.get(*v)?));
            }
            for (p, v) in joined {
                self.vals[p as usize] = vec![v];
            }
            for &i in &blk.body {
                self.inst(i).map_err(|why| format!("%{i}: {why}"))?;
            }
            (from, b) = match blk.term {
                Some(Term::Br(t)) => (b, t),
                Some(Term::CondBr(c, t, f)) => match self.get(c)? {
                    Val::Known(x) => (b, if x != 0 { t } else { f }),
                    _ => return Err(format!("b{b} branches on a free value")),
                },
                Some(Term::Ret) => return Ok(()),
                None => return Err(format!("b{b} has no end")),
            };
        }
        Err(format!("no end within {BLOCKS} blocks"))
    }

    fn ty(&self, v: V) -> &TypeDef {
        &self.m.types[self.m.type_of(v).0 as usize]
    }

    fn bits_of(&self, v: V) -> u32 {
        match self.ty(v) {
            TypeDef::Int(n) => *n,
            _ => 32,
        }
    }

    fn get(&self, v: V) -> Result<Val, String> {
        match v {
            V::Inst(i) => self.vals[i as usize].first().cloned().ok_or_else(|| format!("%{i} is read before it is made")),
            V::Const(c) => Ok(match self.m.consts[c as usize] {
                (ty, Const::Int(x)) => Val::Known(x as u64 & mask(match self.m.types[ty.0 as usize] {
                    TypeDef::Int(n) => n,
                    _ => 64,
                })),
                (_, Const::Float(bits)) => Val::Known(u64::from(bits)),
                (_, Const::Undef) => Val::Undef,
                (_, Const::Aggregate(_)) => return Err("an aggregate read as a value".into()),
            }),
            _ => Err(format!("{v:?} read as a value")),
        }
    }

    fn known(&self, v: V) -> Result<u64, String> {
        match self.get(v)? {
            Val::Known(x) => Ok(x),
            other => Err(format!("{v:?} is {other:?}, where a number the program fixes is needed")),
        }
    }

    /// The term of an integer value of `bits` (a boolean of an `i1`).
    fn int(&self, v: &Val, bits: u32) -> Result<String, String> {
        match v {
            Val::Known(x) if bits == 1 => Ok((x & 1 == 1).to_string()),
            Val::Known(x) if bits == 32 => Ok(hex(*x as u32)),
            Val::Known(x) => Ok(format!("(_ bv{} {bits})", x & mask(bits))),
            Val::Term(t) => Ok(t.clone()),
            other => Err(format!("{other:?} read as an integer")),
        }
    }

    fn float(&self, v: &Val) -> Result<String, String> {
        match v {
            Val::Known(x) => Ok(format!("(f {})", hex(*x as u32))),
            Val::Float(t, _) => Ok(t.clone()),
            other => Err(format!("{other:?} read as a float")),
        }
    }

    fn double(&self, v: &Val) -> Result<String, String> {
        match v {
            Val::Known(x) => Ok(format!("((_ to_fp 11 53) #x{x:016x})")),
            Val::Double(t) => Ok(t.clone()),
            other => Err(format!("{other:?} read as a double")),
        }
    }

    /// The bits of a float: exact where known, else any whose float it is (a NaN's are the
    /// host's).
    fn float_bits(&mut self, v: &Val) -> Result<String, String> {
        match v {
            Val::Known(x) => Ok(hex(*x as u32)),
            Val::Float(_, Some(bits)) => Ok(bits.clone()),
            Val::Float(t, None) => {
                let w = self.h.q.fresh("bits", "(_ BitVec 32)");
                self.h.q.assert(&format!("(= (f {w}) {t})"));
                Ok(w)
            }
            other => Err(format!("{other:?} read as a float")),
        }
    }

    fn inst(&mut self, i: u32) -> Result<(), String> {
        let inst = &self.m.insts[i as usize];
        let out = match &inst.op {
            Op::Bin(op, a, b) => vec![self.bin(*op, inst.ty, inst.flags, *a, *b)?],
            Op::Cast(op, a) => vec![self.cast(*op, *a, &self.m.types[inst.ty.0 as usize])?],
            Op::Cmp(p, a, b) => vec![self.cmp(*p, *a, *b)?],
            Op::Select(c, t, e) => vec![self.select(*c, *t, *e)?],
            Op::Extract(a, k) => {
                let V::Inst(j) = a else { return Err("an extract of a constant".into()) };
                vec![self.vals[*j as usize].get(*k as usize).cloned().ok_or("an extract past its fields")?]
            }
            Op::Call(f, args) => self.call(&self.m.funcs[*f as usize].name, args)?,
            other => return Err(format!("{other:?} is not read here")),
        };
        self.vals[i as usize] = out;
        Ok(())
    }

    fn bin(&mut self, op: Bin, ty: crate::emit::bitcode::Ty, flags: u8, a: V, b: V) -> Result<Val, String> {
        let (x, y) = (self.get(a)?, self.get(b)?);
        if self.m.types[ty.0 as usize] == TypeDef::Double {
            return self.double_bin(op, &x, &y);
        }
        let TypeDef::Int(n) = self.m.types[ty.0 as usize] else { return self.float_bin(op, flags, a, &x, &y) };
        if let (Val::Known(p), Val::Known(q)) = (&x, &y) {
            return Ok(int_bin(op, n, *p, *q).map_or(Val::Undef, Val::Known));
        }
        let (p, q) = (self.int(&x, n)?, self.int(&y, n)?);
        if n == 1 {
            let name = match op {
                Bin::And => "and",
                Bin::Or => "or",
                Bin::Xor => "xor",
                _ => return Err(format!("{op:?} of booleans")),
            };
            return Ok(Val::Term(format!("({name} {p} {q})")));
        }
        let name = match op {
            Bin::Add => "bvadd",
            Bin::Sub => "bvsub",
            Bin::Mul => "bvmul",
            Bin::And => "bvand",
            Bin::Or => "bvor",
            Bin::Xor => "bvxor",
            Bin::Shl => "bvshl",
            Bin::LShr => "bvlshr",
            Bin::AShr => "bvashr",
            _ => return Err(format!("{op:?} of a free value")),
        };
        let r = format!("({name} {p} {q})");
        if !matches!(op, Bin::Shl | Bin::LShr | Bin::AShr) {
            return Ok(Val::Term(r));
        }
        // (a shift by the width or more: the host's choice; the console masks the amount)
        let masked = format!("({name} {p} (bvand {q} (_ bv{} {n})))", n - 1);
        let any = self.h.choose_or("shift", &format!("(_ BitVec {n})"), &masked);
        Ok(Val::Term(format!("(ite (bvult {q} (_ bv{n} {n})) {r} {any})")))
    }

    /// A float operation; a sum of a product, both with unsafe algebra (`fast`), may be
    /// fused (contracted) by the host.
    fn float_bin(&mut self, op: Bin, flags: u8, a: V, x: &Val, y: &Val) -> Result<Val, String> {
        let name = match op {
            Bin::Sub if flags == 0 && matches!(x, Val::Known(0x8000_0000)) => return Ok(Val::Float(self.h.neg(&self.float(y)?), None)),
            Bin::Add => "fp.add",
            Bin::Sub => "fp.sub",
            Bin::Mul => "fp.mul",
            Bin::SDiv => {
                let (p, q) = (self.float(x)?, self.float(y)?);
                return Ok(Val::Float(self.h.div(&p, &q), None));
            }
            _ => return Err(format!("{op:?} of floats is not modelled")),
        };
        let (p, q) = (self.float(x)?, self.float(y)?);
        let plain = self.h.arith(name, &[&p, &q], flags);
        let Some((f, g)) = self.unsafe_product(a).filter(|_| op == Bin::Add && flags & 1 != 0) else { return Ok(Val::Float(plain, None)) };
        let (u, v) = (self.float(&self.get(f)?)?, self.float(&self.get(g)?)?);
        let fused = self.h.arith("fp.fma", &[&u, &v, &q], flags);
        let contract = self.h.contracts();
        Ok(Val::Float(self.h.bind(&format!("(ite {contract} {fused} {plain})")), None))
    }

    /// A double operation, flags read as none (the lowering sets none on doubles).
    fn double_bin(&mut self, op: Bin, x: &Val, y: &Val) -> Result<Val, String> {
        let name = match op {
            Bin::Add => "fp.add",
            Bin::Sub => "fp.sub",
            Bin::Mul => "fp.mul",
            _ => return Err(format!("{op:?} of doubles is not modelled")),
        };
        let (p, q) = (self.double(x)?, self.double(y)?);
        Ok(Val::Double(self.h.arith64(name, &p, &q)))
    }

    /// The factors of `v` where it is a product with unsafe algebra.
    fn unsafe_product(&self, v: V) -> Option<(V, V)> {
        let V::Inst(i) = v else { return None };
        let inst = &self.m.insts[i as usize];
        match inst.op {
            Op::Bin(Bin::Mul, f, g) if inst.flags & 1 != 0 => Some((f, g)),
            _ => None,
        }
    }

    fn cast(&mut self, op: Cast, a: V, to: &TypeDef) -> Result<Val, String> {
        let from = self.ty(a).clone();
        let x = self.get(a)?;
        match (op, &from, to) {
            (Cast::FpExt, TypeDef::Float, TypeDef::Double) => return Ok(Val::Double(self.h.widen(&self.float(&x)?))),
            (Cast::FpTrunc, TypeDef::Double, TypeDef::Float) => return Ok(Val::Float(self.h.narrow(&self.double(&x)?), None)),
            (Cast::FpExt | Cast::FpTrunc, ..) => return Err(format!("{op:?} from {from:?} to {to:?} is not modelled")),
            _ => {}
        }
        if let Val::Known(k) = x {
            return Ok(cast(op, &from, to, k).map_or(Val::Undef, Val::Known));
        }
        let bits = |t: &TypeDef| match t {
            TypeDef::Int(n) => *n,
            _ => 32,
        };
        let (m, n) = (bits(&from), bits(to));
        Ok(match op {
            Cast::Bitcast => match (&from, to, x) {
                (TypeDef::Double, TypeDef::Int(64), x) => Val::Term(self.h.bits64(&self.double(&x)?)),
                (TypeDef::Int(64), TypeDef::Double, Val::Term(t)) => Val::Double(format!("((_ to_fp 11 53) {t})")),
                (TypeDef::Float, TypeDef::Int(_), x) => Val::Term(self.float_bits(&x)?),
                (TypeDef::Int(_), TypeDef::Float, Val::Term(t)) => Val::Float(format!("(f {t})"), Some(t)),
                (_, _, x) => x,
            },
            Cast::Trunc if n == 1 => Val::Term(format!("(= ((_ extract 0 0) {}) #b1)", self.int(&x, m)?)),
            Cast::Trunc => Val::Term(format!("((_ extract {} 0) {})", n - 1, self.int(&x, m)?)),
            Cast::ZExt | Cast::SExt if m == 1 => {
                let one = if op == Cast::SExt { mask(n) } else { 1 };
                Val::Term(format!("(ite {} (_ bv{one} {n}) (_ bv0 {n}))", self.int(&x, 1)?))
            }
            Cast::ZExt => Val::Term(format!("((_ zero_extend {}) {})", n - m, self.int(&x, m)?)),
            Cast::SExt => Val::Term(format!("((_ sign_extend {}) {})", n - m, self.int(&x, m)?)),
            Cast::UiToFp => Val::Float(format!("((_ to_fp_unsigned 8 24) RNE {})", self.int(&x, m)?), None),
            Cast::SiToFp => Val::Float(format!("((_ to_fp 8 24) RNE {})", self.int(&x, m)?), None),
            Cast::FpToUi | Cast::FpToSi => {
                let t = self.float(&x)?;
                let (name, lo, hi) = match op {
                    Cast::FpToUi => ("fp.to_ubv", format!("(fp.gt {t} (f #xbf800000))"), format!("(fp.lt {t} (f {}))", hex(0x4F80_0000))),
                    _ => ("fp.to_sbv", format!("(fp.geq {t} (f #xcf000000))"), format!("(fp.lt {t} (f {}))", hex(0x4F00_0000))),
                };
                let (low, high) = match op {
                    Cast::FpToUi => (hex(0), hex(u32::MAX)),
                    _ => (hex(0x8000_0000), hex(0x7FFF_FFFF)),
                };
                let saturated = format!("(ite (fp.isNaN {t}) #x00000000 (ite (fp.isNegative {t}) {low} {high}))");
                let free = self.h.choose_or("conversion", &format!("(_ BitVec {n})"), &saturated);
                Val::Term(format!("(ite (and {lo} {hi}) ((_ {name} {n}) RTZ {t}) {free})"))
            }
            Cast::FpTrunc | Cast::FpExt => unreachable!("read above"),
        })
    }

    fn cmp(&mut self, p: u8, a: V, b: V) -> Result<Val, String> {
        let (x, y) = (self.get(a)?, self.get(b)?);
        if p <= 15 && *self.ty(a) == TypeDef::Double {
            let (u, v) = (self.double(&x)?, self.double(&y)?);
            return Ok(Val::Term(self.h.cmp64(p, &u, &v)));
        }
        if p <= 15 {
            let (u, v) = (self.float(&x)?, self.float(&y)?);
            return Ok(Val::Term(self.h.cmp(p, &u, &v)));
        }
        let n = self.bits_of(a);
        if let (Val::Known(u), Val::Known(v)) = (&x, &y) {
            return Ok(Val::Known(u64::from(compare(p, n, *u, *v))));
        }
        let (u, v) = (self.int(&x, n)?, self.int(&y, n)?);
        use crate::emit::bitcode::pred::*;
        let name = match p {
            EQ => "=",
            NE => "distinct",
            IUGT => "bvugt",
            IUGE => "bvuge",
            IULT => "bvult",
            IULE => "bvule",
            SGT => "bvsgt",
            SGE => "bvsge",
            SLT => "bvslt",
            SLE => "bvsle",
            _ => return Err(format!("compare predicate {p}")),
        };
        Ok(Val::Term(format!("({name} {u} {v})")))
    }

    fn select(&mut self, c: V, t: V, e: V) -> Result<Val, String> {
        let (x, y) = (self.get(t)?, self.get(e)?);
        let c = match self.get(c)? {
            Val::Known(k) => return Ok(if k & 1 == 1 { x } else { y }),
            Val::Term(c) => c,
            other => return Err(format!("a select on {other:?}")),
        };
        if matches!(self.ty(t), TypeDef::Double) {
            return Ok(Val::Double(format!("(ite {c} {} {})", self.double(&x)?, self.double(&y)?)));
        }
        if matches!(self.ty(t), TypeDef::Float) {
            let exact = |v: &Val| match v {
                Val::Known(k) => Some(hex(*k as u32)),
                Val::Float(_, bits) => bits.clone(),
                _ => None,
            };
            let bits = exact(&x).zip(exact(&y)).map(|(p, q)| format!("(ite {c} {p} {q})"));
            let term = self.h.bind(&format!("(ite {c} {} {})", self.float(&x)?, self.float(&y)?));
            return Ok(Val::Float(term, bits));
        }
        let n = self.bits_of(t);
        Ok(Val::Term(format!("(ite {c} {} {})", self.int(&x, n)?, self.int(&y, n)?)))
    }

    fn aggregate(&self, v: V) -> Result<Vec<u64>, String> {
        let V::Const(c) = v else { return Err("a binding that is no constant".into()) };
        let Const::Aggregate(ids) = &self.m.consts[c as usize].1 else { return Err("a binding that is no aggregate".into()) };
        ids.iter().map(|&f| self.m.int_value(V::Const(f)).map(|x| x as u64 & 0xFFFF_FFFF).ok_or_else(|| "a field that is no integer".to_string())).collect()
    }

    /// The dword at byte `at` of `buffer`: a term where the question leaves it free (a
    /// float where `float`), else what the host holds.
    fn dword(&self, buffer: u64, at: usize, float: bool) -> Val {
        if let Some(w) = (self.word)(buffer as usize, at / 4) {
            return if float { Val::Float(format!("(f {w})"), Some(w)) } else { Val::Term(w) };
        }
        let bytes = &self.host.buffers[buffer as usize];
        bytes.get(at..at + 4).map_or(Val::Known(0), |d| Val::Known(u64::from(u32::from_le_bytes(d.try_into().expect("a dword")))))
    }

    fn call(&mut self, name: &str, args: &[V]) -> Result<Vec<Val>, String> {
        let class = name.strip_prefix("dx.op.").unwrap_or(name);
        let class = class.split('.').next().unwrap_or(class);
        let float = name.ends_with(".f32");
        let opcode = self.m.int_value(args[0]).ok_or("a dx.op without its opcode")?;
        let arg = |r: &Self, k: usize| r.get(args[k]);
        let one = |v: Val| Ok(vec![v]);
        let thread = u64::from(self.lane);
        match (class, opcode) {
            ("threadIdInGroup", 95) => one(Val::Known(if self.known(args[1])? == 0 { thread } else { 0 })),
            ("flattenedThreadIdInGroup", 96) => one(Val::Known(thread)),
            ("threadId", 93) => one(Val::Known(if self.known(args[1])? == 0 { u64::from(self.host.group * self.host.threads) + thread } else { 0 })),
            ("groupId", 94) => one(Val::Known(if self.known(args[1])? == 0 { u64::from(self.host.group) } else { 0 })),
            ("createHandleFromBinding", 217) => {
                let [_, _, space, kind] = self.aggregate(args[1])?[..] else { return Err("a binding of four fields".into()) };
                let index = self.known(args[2])?;
                let buffer = self.host.bound.get(&(kind, space, index)).ok_or_else(|| format!("nothing bound at {kind} {space} {index}"))?;
                one(Val::Known(*buffer as u64))
            }
            ("createHandleFromHeap", 218) => {
                let slot = self.known(args[1])?;
                one(Val::Known(self.host.heap.get(&slot).map_or(u64::MAX, |&b| b as u64)))
            }
            ("annotateHandle", 216) => one(arg(self, 1)?),
            ("cbufferLoadLegacy", 59) => {
                let (buffer, row) = (self.known(args[1])?, self.known(args[2])? as usize);
                Ok((0..4).map(|k| self.dword(buffer, 16 * row + 4 * k, float)).collect())
            }
            ("rawBufferLoad", 139) => {
                let (buffer, offset, comps) = (self.known(args[1])?, self.known(args[2])? as usize, self.known(args[4])?);
                let mut out = Vec::new();
                for k in 0..4 {
                    let at = offset + 4 * k;
                    out.push(match comps >> k & 1 {
                        0 => Val::Undef,
                        _ if buffer as usize == self.input && (self.word)(self.input, at / 4).is_none() => return Err(format!("dword {} of the free buffer is not this thread's", at / 4)),
                        _ => self.dword(buffer, at, float),
                    });
                }
                out.push(Val::Known(1));
                Ok(out)
            }
            ("rawBufferStore", 140) => {
                let (buffer, offset, comps) = (self.known(args[1])? as usize, self.known(args[2])? as usize, self.known(args[8])?);
                for k in (0..4).filter(|k| comps >> k & 1 != 0) {
                    let v = arg(self, 4 + k)?;
                    let bits = if float { self.float_bits(&v)? } else { self.int(&v, 32)? };
                    self.stored.push((buffer, offset / 4 + k, bits));
                }
                Ok(Vec::new())
            }
            ("unary", 6) if float => one(Val::Float(self.h.abs(&self.float(&arg(self, 1)?)?), None)),
            ("unary", 7) if float => one(Val::Float(self.h.saturate(&self.float(&arg(self, 1)?)?), None)),
            ("unary", 22) if float => one(Val::Float(self.h.frc(&self.float(&arg(self, 1)?)?), None)),
            ("unary", 26..=29) if float => {
                let rm = ["RNE", "RTN", "RTP", "RTZ"][opcode as usize - 26];
                let x = self.float(&arg(self, 1)?)?;
                one(Val::Float(self.h.round(rm, &x), None))
            }
            ("unary" | "unaryBits", 30..=34) if !float => {
                let x = arg(self, 1)?;
                if let Val::Known(k) = x {
                    return one(Val::Known(super::unary(name, opcode, false, k)));
                }
                one(Val::Term(bits_op(opcode, &self.int(&x, 32)?)))
            }
            ("waveReadLaneFirst", 118) if self.lane == 0 => {
                self.assumed.push(FIRST_LANE.into());
                one(arg(self, 1)?)
            }
            ("waveReadLaneAt", 117) if self.lane == 0 && self.known(args[2]).is_ok_and(|l| l == 0) => {
                self.assumed.push(FIRST_LANE.into());
                one(arg(self, 1)?)
            }
            ("isSpecialFloat", 8..=10) => {
                let x = self.float(&arg(self, 1)?)?;
                let test = ["(fp.isNaN @)", "(fp.isInfinite @)", "(not (or (fp.isNaN @) (fp.isInfinite @)))"][opcode as usize - 8].replace('@', &x);
                one(Val::Term(test))
            }
            ("binary", 35 | 36) if float => {
                let (x, y) = (self.float(&arg(self, 1)?)?, self.float(&arg(self, 2)?)?);
                one(Val::Float(self.h.min_max(&x, &y, opcode == 35), None))
            }
            ("binary", 37..=40) if !float => {
                let (x, y) = (arg(self, 1)?, arg(self, 2)?);
                if let (Val::Known(p), Val::Known(q)) = (&x, &y) {
                    return one(binary(name, opcode, false, *p, *q).map_or(Val::Undef, Val::Known));
                }
                let (p, q) = (self.int(&x, 32)?, self.int(&y, 32)?);
                let test = ["bvsgt", "bvslt", "bvugt", "bvult"][opcode as usize - 37];
                one(Val::Term(format!("(ite ({test} {p} {q}) {p} {q})")))
            }
            ("legacyF16ToF32", 131) => {
                let h = self.int(&arg(self, 1)?, 32)?;
                one(Val::Float(format!("((_ to_fp 8 24) RNE ((_ to_fp 5 11) ((_ extract 15 0) {h})))"), None))
            }
            ("tertiary", 46) if float => {
                let (x, y, z) = (self.float(&arg(self, 1)?)?, self.float(&arg(self, 2)?)?, self.float(&arg(self, 3)?)?);
                one(Val::Float(self.h.fmad(&x, &y, &z), None))
            }
            ("tertiary", 48 | 49 | 51 | 52) | ("quaternary", 53) if !float => {
                let vals = (1..args.len()).map(|k| arg(self, k)).collect::<Result<Vec<_>, _>>()?;
                let known: Option<Vec<u32>> = vals.iter().map(|v| if let Val::Known(x) = v { Some(*x as u32) } else { None }).collect();
                if let Some(k) = known {
                    let r = match opcode {
                        53 => super::bfi([k[0], k[1], k[2], k[3]]),
                        51 | 52 => super::bfe(k[0], k[1], k[2], opcode == 51),
                        _ => k[0].wrapping_mul(k[1]).wrapping_add(k[2]),
                    };
                    return one(Val::Known(u64::from(r)));
                }
                let t = vals.iter().map(|v| self.int(v, 32)).collect::<Result<Vec<_>, _>>()?;
                one(Val::Term(match opcode {
                    53 => bfi_term(&t[0], &t[1], &t[2], &t[3]),
                    51 | 52 => bfe_term(&t[0], &t[1], &t[2], opcode == 51),
                    _ => format!("(bvadd (bvmul {} {}) {})", t[0], t[1], t[2]),
                }))
            }
            _ => Err(format!("{name} (opcode {opcode}) is not read here")),
        }
    }
}
