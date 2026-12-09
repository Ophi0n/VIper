//! Two checks derived from the table alone.
//!
//! [`well_typed`] types an entry's expressions: a number where a mask is required, a wave
//! number met by a lane number without `Broadcast`, a half written as a whole dword, are
//! errors of the table, found before any program is looked at.
//!
//! [`infer`] gives every value of a program its class and proves `Draw` (one number for
//! every invocation), by enumeration of what is allowed and nothing else:
//!
//! - an input the caller declares ([`Given::draw`]) and a constant;
//! - a pure primitive over proven operands;
//! - a vector write only where its write mask holds every lane that arrives
//!   ([`Given::full`], which the structurisation proves: a fact about control, not about
//!   an opcode);
//! - a load at a proven address from a region whose precondition is declared
//!   ([`Given::holds`]).
//!
//! Where a register's class is not the class of the use, the conversion is made a node
//! of the instruction's expression (`Infer::elaborate`) and recorded: a number read as a mask ([`Proof::as_mask`]), a mask read as a number
//! ([`Proof::mask_word`]). Neither is ever `Draw`, nor is a lane's bit of any mask, nor
//! anything an instruction writes that no entry describes ([`Proof::undescribed`]).
//!
//! Joins are not instructions: this proof of concept proves none (`scalar.rs` rules 6 to
//! 9 stay what they are; the table replaces rules 2 to 5 and 10).

use std::collections::{HashMap, HashSet};

use crate::gfx10::Operand;
use crate::ir::{Inst, Program, Reg, Value};
use crate::resource::Site;

use super::spec::{Bin, Bound, Cond, Domain, EXEC, Entry, Expr, Num, Precondition, Region, Role, Un, VCC, Write, bind};
use super::types::{Class, Extent, Shape, Ty};

fn join(a: Extent, b: Extent) -> Result<Extent, String> {
    match (a, b) {
        (Extent::Any, x) | (x, Extent::Any) => Ok(x),
        (a, b) if a == b => Ok(a),
        _ => Err("a wave number meets a lane number without Broadcast".into()),
    }
}

fn num(t: Ty, shape: Shape, what: &str) -> Result<Extent, String> {
    match t {
        Ty::Num(x, s) if s == shape => Ok(x),
        Ty::Mask => Err(format!("{what}: a mask where a number is required (MaskBit, MaskWord or Any is missing)")),
        Ty::Num(_, s) => Err(format!("{what}: {s:?} where {shape:?} is required")),
    }
}

fn mask(t: Ty, what: &str) -> Result<(), String> {
    if t == Ty::Mask {
        return Ok(());
    }
    Err(format!("{what}: a number where a mask is required (AsMask is missing)"))
}

/// The type of `e`, a subexpression of write `w` of `entry`.
fn ty(entry: &Entry, w: &Write, e: &Expr) -> Result<Ty, String> {
    let of = |e: &Expr| ty(entry, w, e);
    let here = if entry.domain == Domain::Lane { Extent::Lane } else { Extent::Wave };
    let word = |x| Ty::Num(x, Shape::Word);
    Ok(match e {
        Expr::Src(k) => match entry.roles.get(*k) {
            Some(Role::Value) => word(here),
            Some(Role::Mask) => Ty::Mask,
            Some(_) => return Err(format!("operand {k}: an address is read by Load only")),
            None => return Err(format!("operand {k} has no role")),
        },
        Expr::Old => match w.class {
            Class::Mask => Ty::Mask,
            Class::Flag => Ty::Num(Extent::Wave, Shape::Bit),
            Class::Lane => word(Extent::Lane),
            _ => word(Extent::Wave),
        },
        Expr::Scc => Ty::Num(Extent::Wave, Shape::Bit),
        Expr::Vcc | Expr::Exec => Ty::Mask,
        Expr::Imm(_) => word(Extent::Any),
        Expr::Un(op, a) => {
            let (from, to) = match op {
                Un::Low | Un::F32ToF16 => (Shape::Word, Shape::Half),
                Un::F16ToF32 => (Shape::Half, Shape::Word),
                _ => (Shape::Word, Shape::Word),
            };
            Ty::Num(num(of(a)?, from, "a unary operand")?, to)
        }
        Expr::Bin(op, a, b) => {
            let (ta, tb) = (of(a)?, of(b)?);
            let bits = matches!(op, Bin::And | Bin::Or | Bin::Xor) && matches!(ta, Ty::Num(_, Shape::Bit));
            let (left, right) = match op {
                Bin::WithLow => (Shape::Word, Shape::Half),
                _ if bits => (Shape::Bit, Shape::Bit),
                _ => (Shape::Word, Shape::Word),
            };
            Ty::Num(join(num(ta, left, "a binary operand")?, num(tb, right, "a binary operand")?)?, left)
        }
        Expr::Tri(_, a, b, c) => {
            let x = join(num(of(a)?, Shape::Word, "operand")?, num(of(b)?, Shape::Word, "operand")?)?;
            word(join(x, num(of(c)?, Shape::Word, "operand")?)?)
        }
        Expr::Cmp(cond, n, a, b) => {
            if *n != Num::F32 && !matches!(cond, Cond::Lt | Cond::Eq | Cond::Le | Cond::Gt | Cond::Lg | Cond::Ge) {
                return Err(format!("{cond:?} is no integer condition"));
            }
            Ty::Num(join(num(of(a)?, Shape::Word, "a compared operand")?, num(of(b)?, Shape::Word, "a compared operand")?)?, Shape::Bit)
        }
        Expr::Select(c, t, f) => {
            let (Ty::Num(xt, shape), tf) = (of(t)?, of(f)?) else { return Err("a select between masks".into()) };
            let x = join(join(num(of(c)?, Shape::Bit, "a select's condition")?, xt)?, num(tf, shape, "a select's arm")?)?;
            Ty::Num(x, shape)
        }
        Expr::Masked(_) => return Err("Masked below the top of a write".into()),
        Expr::Broadcast(a) => match of(a)? {
            Ty::Num(Extent::Wave | Extent::Any, s) => Ty::Num(Extent::Lane, s),
            _ => return Err("Broadcast of what is no wave number".into()),
        },
        Expr::FirstLane(a) => {
            num(of(a)?, Shape::Word, "FirstLane")?;
            word(Extent::Wave)
        }
        Expr::AsMask(a) => match num(of(a)?, Shape::Word, "AsMask")? {
            Extent::Lane => return Err("AsMask of a lane number".into()),
            _ => Ty::Mask,
        },
        Expr::MaskWord(m) => mask(of(m)?, "MaskWord").map(|()| word(Extent::Wave))?,
        Expr::MaskBit(m) => mask(of(m)?, "MaskBit").map(|()| Ty::Num(Extent::Lane, Shape::Bit))?,
        Expr::Any(m) => mask(of(m)?, "Any").map(|()| Ty::Num(Extent::Wave, Shape::Bit))?,
        Expr::Ballot(c) => num(of(c)?, Shape::Bit, "Ballot").map(|_| Ty::Mask)?,
        Expr::Both(m, n) => mask(of(m)?, "Both").and_then(|()| mask(of(n)?, "Both")).map(|()| Ty::Mask)?,
        Expr::Load(..) => match entry.roles.first() {
            Some(Role::Address | Role::Descriptor) => word(Extent::Wave),
            _ => return Err("a load without an address operand".into()),
        },
    })
}

/// Whether every write of `entry` has the type its class says.
pub fn well_typed(entry: &Entry) -> Result<(), String> {
    for w in &entry.writes {
        let (value, masked) = match &w.value {
            Expr::Masked(e) => (e.as_ref(), true),
            e => (e, false),
        };
        let t = ty(entry, w, value).map_err(|e| format!("{}: {e}", entry.name))?;
        let class = match t {
            Ty::Num(Extent::Any | Extent::Lane, Shape::Word) if masked => Some(Class::Lane),
            _ if masked => None,
            // (a vector write that is not under EXEC would write lanes that do not run)
            Ty::Num(Extent::Lane, _) => None,
            t => t.class(),
        };
        if class != Some(w.class) {
            return Err(format!("{}: {:?} is written as {:?} but its value is {t:?}{}", entry.name, w.dst, w.class, if masked { " under EXEC" } else { "" }));
        }
    }
    Ok(())
}

/// What is known of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fact {
    /// The class it was written as (never `Draw`: see [`Fact::class`]).
    pub written: Class,
    /// Proven the same for every invocation of the draw or dispatch.
    pub uniform: bool,
}

impl Fact {
    /// The value's class: `Draw` for a number proven uniform.
    pub fn class(self) -> Class {
        if self.uniform && matches!(self.written, Class::Wave | Class::Lane) { Class::Draw } else { self.written }
    }
}

/// What a proof may rest on, beside the program and the table.
pub struct Given<'a> {
    /// Inputs that are one number for every invocation (root parameters).
    pub draw: HashSet<Value>,
    /// The kind of memory the scalar load at a site reads by address.
    pub region: &'a dyn Fn(Site) -> Region,
    /// The preconditions declared to hold of the host. [`Precondition::NoBufferWrite`] is
    /// the program's and is found here.
    pub holds: &'a [Precondition],
    /// Whether the vector instruction at a site writes every lane that reaches it.
    pub full: &'a dyn Fn(Site) -> bool,
}

#[derive(Debug, Default)]
pub struct Proof {
    pub facts: HashMap<Value, Fact>,
    /// Where a number is read as a mask.
    pub as_mask: Vec<Site>,
    /// Where a mask is read as a number.
    pub mask_word: Vec<Site>,
    /// The instructions no entry describes, and why: nothing they write is proven.
    pub undescribed: Vec<(Site, &'static str)>,
}

impl Proof {
    /// The values proven one for every invocation.
    pub fn draw(&self) -> HashSet<Value> {
        self.facts.iter().filter(|f| f.1.uniform).map(|f| *f.0).collect()
    }
}

/// The class a register's content has when nothing says more.
fn nature(reg: Reg) -> Class {
    match reg {
        Reg::S(c) if (VCC..VCC + 2).contains(&c) || (EXEC..EXEC + 2).contains(&c) => Class::Mask,
        Reg::S(_) => Class::Wave,
        Reg::Scc => Class::Flag,
        Reg::V(_) => Class::Lane,
    }
}

struct Site_<'a> {
    site: Site,
    inst: &'a Inst,
    b: &'a Bound,
    target: &'a [Reg],
}

struct Infer<'a> {
    given: &'a Given<'a>,
    holds: Vec<Precondition>,
    proof: Proof,
}

impl Infer<'_> {
    /// What the registers `regs` hold as `inst` reads them, as one value.
    fn held(&self, inst: &Inst, regs: &[Reg]) -> Fact {
        let facts = regs.iter().map(|&r| {
            let known = inst.read(r).and_then(|v| self.proof.facts.get(&v).copied());
            known.unwrap_or(Fact { written: nature(r), uniform: false })
        });
        facts.reduce(|a, b| Fact { written: a.written.max(b.written), uniform: a.uniform && b.uniform }).unwrap_or(Fact { written: Class::Wave, uniform: true })
    }

    /// What operand `k` holds: a constant is a number of every extent.
    fn operand(&self, s: &Site_, k: usize) -> Fact {
        match &s.b.src[k] {
            op @ (Operand::Scalar { .. } | Operand::Vector { .. }) => self.held(s.inst, &super::spec::regs(op)),
            _ => Fact { written: Class::Wave, uniform: true },
        }
    }

    /// `e` with every conversion its operands need made a node: what an operand holds
    /// against the class its role uses it at.
    fn elaborate(&self, s: &Site_, e: &Expr) -> Expr {
        let lanes = s.b.entry.domain == Domain::Lane;
        e.with_sources(&mut |k| {
            let leaf = Box::new(Expr::Src(k));
            match (s.b.entry.roles[k], self.operand(s, k).written) {
                (Role::Mask, Class::Mask) | (Role::Value, Class::Lane) | (Role::Address | Role::Descriptor, _) => *leaf,
                (Role::Mask, _) => Expr::AsMask(leaf),
                (Role::Value, Class::Mask) if lanes => Expr::Broadcast(Box::new(Expr::MaskWord(leaf))),
                (Role::Value, Class::Mask) => Expr::MaskWord(leaf),
                (Role::Value, _) if lanes => Expr::Broadcast(leaf),
                (Role::Value, _) => *leaf,
            }
        })
    }

    fn eval(&mut self, s: &Site_, e: &Expr) -> Fact {
        let lane = |f: Fact| Fact { written: Class::Lane, ..f };
        let not = |written| Fact { written, uniform: false };
        match e {
            Expr::Src(k) => self.operand(s, *k),
            Expr::Old => self.held(s.inst, s.target),
            Expr::Scc => self.held(s.inst, &[Reg::Scc]),
            Expr::Vcc | Expr::Exec => not(Class::Mask),
            Expr::Imm(_) => Fact { written: Class::Wave, uniform: true },
            Expr::Un(_, a) => self.eval(s, a),
            Expr::Bin(_, a, b) | Expr::Cmp(_, _, a, b) => {
                let (a, b) = (self.eval(s, a), self.eval(s, b));
                Fact { written: a.written.max(b.written), uniform: a.uniform && b.uniform }
            }
            Expr::Tri(_, a, b, c) | Expr::Select(a, b, c) => {
                let (a, b, c) = (self.eval(s, a), self.eval(s, b), self.eval(s, c));
                Fact { written: a.written.max(b.written).max(c.written), uniform: a.uniform && b.uniform && c.uniform }
            }
            // Under a mask that holds every lane that arrives the write is its value; under
            // any other it is a select on the lane's bit of EXEC, which nothing proves.
            Expr::Masked(a) if (self.given.full)(s.site) => lane(self.eval(s, a)),
            Expr::Masked(a) => {
                self.eval(s, a);
                not(Class::Lane)
            }
            Expr::Broadcast(a) => lane(self.eval(s, a)),
            // The first lane of a number every lane holds is that number.
            Expr::FirstLane(a) => Fact { written: Class::Wave, ..self.eval(s, a) },
            Expr::AsMask(a) => {
                self.eval(s, a);
                self.proof.as_mask.push(s.site);
                not(Class::Mask)
            }
            Expr::MaskWord(a) => {
                self.eval(s, a);
                self.proof.mask_word.push(s.site);
                not(Class::Wave)
            }
            Expr::Ballot(a) | Expr::Both(a, _) => {
                self.eval(s, a);
                not(Class::Mask)
            }
            Expr::MaskBit(a) => {
                self.eval(s, a);
                not(Class::Lane)
            }
            Expr::Any(a) => {
                self.eval(s, a);
                not(Class::Flag)
            }
            Expr::Load(region, _) => {
                // (an address made of a mask's words is no proven address)
                let address = (0..s.b.src.len()).map(|k| self.operand(s, k)).all(|f| f.uniform && f.written != Class::Mask);
                let region = if *region == Region::ByAddress { (self.given.region)(s.site) } else { *region };
                let repeatable = region.precondition().is_none_or(|p| self.holds.contains(&p));
                Fact { written: Class::Wave, uniform: address && repeatable }
            }
        }
    }
}

/// The class of every value of `p` and what is proven `Draw` (the module's rules).
pub fn infer(p: &Program, given: &Given) -> Proof {
    let bound = |inst: &Inst| bind(&inst.machine, p.wave64);
    let mut holds = given.holds.to_vec();
    // An instruction no entry describes may write anything.
    if p.blocks.iter().flat_map(|b| &b.insts).all(|i| bound(i).is_ok()) {
        holds.push(Precondition::NoBufferWrite);
    }
    let mut x = Infer { given, holds, proof: Proof::default() };
    for &(reg, v) in &p.inputs {
        x.proof.facts.insert(v, Fact { written: nature(reg), uniform: given.draw.contains(&v) });
    }
    for block in crate::ir::reverse_postorder(&p.blocks) {
        for phi in &p.blocks[block].phis {
            x.proof.facts.insert(phi.value, Fact { written: nature(phi.reg), uniform: false });
        }
        for (i, inst) in p.blocks[block].insts.iter().enumerate() {
            let site = (block, i);
            // What no entry describes is of its register's class and nothing more.
            let mut written: HashMap<Reg, Fact> = inst.writes.iter().map(|w| (w.0, Fact { written: nature(w.0), uniform: false })).collect();
            match bound(inst) {
                Err(why) => x.proof.undescribed.push((site, why)),
                Ok(b) => {
                    for w in &b.entry.writes {
                        let target = b.target(w);
                        let s = Site_ { site, inst, b: &b, target: &target };
                        // A number written to VCC or EXEC is a mask from then on.
                        let as_mask = w.class != Class::Mask && target.iter().any(|&r| nature(r) == Class::Mask);
                        let value = match x.elaborate(&s, &w.value) {
                            e if as_mask => Expr::AsMask(Box::new(e)),
                            e => e,
                        };
                        let fact = Fact { written: if as_mask { Class::Mask } else { w.class }, uniform: x.eval(&s, &value).uniform };
                        for &reg in &target {
                            written.entry(reg).and_modify(|f| *f = fact);
                        }
                    }
                }
            }
            for &(reg, v) in &inst.writes {
                x.proof.facts.insert(v, written[&reg]);
            }
        }
    }
    x.proof
}
