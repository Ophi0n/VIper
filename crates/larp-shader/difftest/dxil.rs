//! A reference interpreter for a finished [`Module`], for tests: `main` run
//! for one compute thread group, a wave of N lanes at a time (N = 1, 32 or
//! 64) in lockstep, against buffers in memory ([`Host`]). Mounted under
//! `emit::bitcode` (it reads the module's private parts) from outside
//! `src`, so that no file of it enters the translator's source digest.
//!
//! Which lanes run together. Each lane has its own place in the code. The
//! blocks are laid out in a weak topological order ([`Layout`]): every loop
//! in one run, its header first, before whatever follows the loop. The
//! lanes waiting at the earliest block of that order run it together, so a
//! lane that took a short side of a branch waits at the join for the others
//! and a lane that left a loop waits for the lanes still in it; a lane back
//! at a loop's header waits there for the lanes still in the loop's body.
//! A wave operation sees the lanes that run its block with it, as a wave
//! that reconverges at every join does.
//!
//! What is undefined is not given a value. A value the host may choose (an
//! undefined constant, a shift by the width or more, a division by zero, a
//! float out of an integer's range, the minimum of zeros of both signs)
//! is carried as undefined through arithmetic, selects and joins, and the
//! run panics when one reaches a branch, a store, an address, a handle or
//! a wave operation. An instruction or `dx.op` the interpreter does not
//! know panics with its name.
//!
//! Floats are IEEE binary32 as the bits Rust's `f32` gives, denormals kept,
//! with one rule of its own so that results do not depend on the CPU that
//! runs the tests: an operation that gives a NaN gives its first NaN
//! operand, quieted, or the positive quiet NaN when it has none
//! ([`nan_of`]). Where a host may differ and the interpreter does not say:
//! a host may flush f32 denormals to zero; `fdiv` marked `arcp` may
//! multiply by a reciprocal; `FMad` may be fused (here it is not). Doubles
//! are IEEE binary64 with the same rules; `fpext` and `fptrunc` keep a
//! NaN's sign and the top of its payload.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write as _;

use super::*;

#[path = "dxil_smt.rs"]
pub(crate) mod smt;

thread_local! {
    static ORDERED_ZEROS: Cell<bool> = const { Cell::new(false) };
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
    static CAPTURED: RefCell<Option<Module>> = const { RefCell::new(None) };
}

/// Within [`capture`], a module that is dropped is kept instead: the
/// lowering hands its module to `Shader::finish`, which returns bytes only.
impl Drop for Module {
    fn drop(&mut self) {
        if !CAPTURING.replace(false) {
            return;
        }
        let earlier = CAPTURED.replace(Some(std::mem::take(self)));
        drop(earlier);
        CAPTURING.set(true);
    }
}

/// Runs `f` and gives the last module it finished with its result: the
/// module as `Shader::finish` wrote it, clean-up passes included (none
/// where `f` made no module).
/// Runs `f` with the minimum and maximum of zeros of both signs ordered as
/// the console orders them (-0 below +0) instead of undefined: the host's
/// freedom taken the console's way, to tell a difference it alone makes.
pub(crate) fn ordered_zeros<T>(f: impl FnOnce() -> T) -> T {
    let was = ORDERED_ZEROS.replace(true);
    let r = f();
    ORDERED_ZEROS.set(was);
    r
}

pub(crate) fn capture<T>(f: impl FnOnce() -> T) -> (T, Option<Module>) {
    CAPTURED.take();
    CAPTURING.set(true);
    let out = f();
    CAPTURING.set(false);
    (out, CAPTURED.take())
}

/// What a thread group runs against.
pub(crate) struct Host {
    /// Lanes of a wave.
    pub wave: usize,
    /// Threads of the group (x; y and z are 1).
    pub threads: u32,
    /// The thread at each place of the group, waves taking the places in order; in
    /// order where empty.
    pub order: Vec<u32>,
    pub group: u32,
    /// The buffer bound at (class, space, index) of `createHandleFromBinding`
    /// (class 0 a view, 1 a writable view, 2 constants).
    pub bound: HashMap<(u64, u64, u64), usize>,
    /// The buffer shown at a view-heap slot.
    pub heap: HashMap<u64, usize>,
    pub buffers: Vec<Vec<u8>>,
}

/// The block executions after which a run is taken not to end.
const BUDGET: usize = 1 << 22;

fn mask(bits: u32) -> u64 {
    if bits >= 64 { !0 } else { (1 << bits) - 1 }
}

fn signed(bits: u32, x: u64) -> i64 {
    ((x << (64 - bits)) as i64) >> (64 - bits)
}

/// The bits of float result `r` of an operation on `operands`: a NaN is the
/// first NaN operand, quieted, or the positive quiet NaN.
pub(crate) fn nan_of(r: f32, operands: &[f32]) -> u32 {
    if !r.is_nan() {
        return r.to_bits();
    }
    operands.iter().find(|x| x.is_nan()).map_or(0x7FC0_0000, |x| x.to_bits() | 0x0040_0000)
}

/// An f16's value as an f32 (exact).
pub(crate) fn half_to_f32(h: u16) -> u32 {
    let (sign, exp, frac) = (u32::from(h >> 15) << 31, u32::from(h >> 10 & 0x1F), u32::from(h & 0x3FF));
    match exp {
        0 if frac == 0 => sign,
        0 => {
            let shift = frac.leading_zeros() - 21;
            sign | (113 - shift) << 23 | (frac << shift & 0x3FF) << 13
        }
        31 => sign | 0x7F80_0000 | frac << 13,
        _ => sign | (exp + 112) << 23 | frac << 13,
    }
}

/// Blocks in a weak topological order: `at[b]` is block `b`'s place, and
/// `end[b]` the place after the last block of the loop `b` heads (its own
/// place when it heads none).
struct Layout {
    at: Vec<usize>,
    end: Vec<usize>,
}

impl Layout {
    fn new(succs: &[Vec<usize>]) -> Layout {
        let n = succs.len();
        let mut l = Layout { at: vec![usize::MAX; n], end: vec![0; n] };
        let mut reached = vec![false; n];
        let mut stack = vec![0];
        reached[0] = true;
        while let Some(b) = stack.pop() {
            for &s in &succs[b] {
                if !std::mem::replace(&mut reached[s], true) {
                    stack.push(s);
                }
            }
        }
        let all: Vec<usize> = (0..n).filter(|&b| reached[b]).collect();
        let mut next = 0;
        l.place(succs, &all, usize::MAX, &mut next);
        for b in 0..n {
            l.end[b] = l.end[b].max(l.at[b]);
        }
        l
    }

    /// Places `nodes` (a loop without the edges back to its `header`, or
    /// the whole graph): their strongly connected components in
    /// topological order, each loop among them by its own header.
    fn place(&mut self, succs: &[Vec<usize>], nodes: &[usize], header: usize, next: &mut usize) {
        let inside: std::collections::HashSet<usize> = nodes.iter().copied().collect();
        let edges = |b: usize| succs[b].iter().copied().filter(|s| inside.contains(s) && *s != header).collect::<Vec<_>>();
        // Tarjan's components, found in reverse topological order.
        let mut index: HashMap<usize, usize> = HashMap::new();
        let mut low: HashMap<usize, usize> = HashMap::new();
        let (mut on, mut stack, mut parts) = (std::collections::HashSet::new(), Vec::new(), Vec::new());
        fn visit(
            b: usize,
            edges: &dyn Fn(usize) -> Vec<usize>,
            index: &mut HashMap<usize, usize>,
            low: &mut HashMap<usize, usize>,
            on: &mut std::collections::HashSet<usize>,
            stack: &mut Vec<usize>,
            parts: &mut Vec<Vec<usize>>,
        ) {
            let n = index.len();
            index.insert(b, n);
            low.insert(b, n);
            stack.push(b);
            on.insert(b);
            for s in edges(b) {
                if !index.contains_key(&s) {
                    visit(s, edges, index, low, on, stack, parts);
                    low.insert(b, low[&b].min(low[&s]));
                } else if on.contains(&s) {
                    low.insert(b, low[&b].min(index[&s]));
                }
            }
            if low[&b] != index[&b] {
                return;
            }
            let mut part = Vec::new();
            while let Some(x) = stack.pop() {
                on.remove(&x);
                part.push(x);
                if x == b {
                    break;
                }
            }
            parts.push(part);
        }
        for &b in nodes {
            if !index.contains_key(&b) {
                visit(b, &edges, &mut index, &mut low, &mut on, &mut stack, &mut parts);
            }
        }
        for part in parts.iter().rev() {
            if let [b] = part[..]
                && !edges(b).contains(&b)
            {
                self.at[b] = *next;
                *next += 1;
                continue;
            }
            // The loop's header: its block that is entered from outside it.
            let entered = |b: &&usize| {
                nodes.iter().any(|p| !part.contains(p) && succs[*p].contains(*b)) || **b == 0 || (header != usize::MAX && succs[header].contains(*b))
            };
            let head = *part.iter().find(entered).expect("a loop is entered");
            self.at[head] = *next;
            *next += 1;
            let rest: Vec<usize> = part.iter().copied().filter(|&b| b != head).collect();
            self.place(succs, &rest, head, next);
            self.end[head] = *next;
        }
    }

    /// When a lane at block `b`, come from `from`, runs: a lane back at its
    /// loop's header after every lane inside the loop.
    fn turn(&self, b: usize, from: usize) -> usize {
        let back = from != usize::MAX && self.at[b] <= self.at[from] && self.at[from] < self.end[b];
        if back { 2 * self.end[b] - 1 } else { 2 * self.at[b] }
    }
}

/// One wave's run of the module.
struct Run<'a> {
    m: &'a Module,
    host: &'a mut Host,
    /// The wave's first thread and its lanes.
    first: u32,
    lanes: usize,
    /// Per instruction: its lanes' values, `width` scalars a lane; `None`
    /// where undefined.
    vals: Vec<Vec<Option<u64>>>,
    /// Each lane's own copy of a variable (`Module::private_global`).
    own: HashMap<(u32, usize), Vec<Option<u64>>>,
}

impl Module {
    fn bits(&self, ty: Ty) -> u32 {
        match self.types[ty.0 as usize] {
            TypeDef::Int(n) => n,
            TypeDef::Half => 16,
            TypeDef::Float => 32,
            _ => 64,
        }
    }

    /// Scalars in a value of type `ty`.
    fn width(&self, ty: Ty) -> usize {
        match &self.types[ty.0 as usize] {
            TypeDef::Void => 0,
            TypeDef::Struct(_, fields) => fields.len(),
            _ => 1,
        }
    }

    fn is_f32(&self, ty: Ty) -> bool {
        self.types[ty.0 as usize] == TypeDef::Float
    }

    fn is_f64(&self, ty: Ty) -> bool {
        self.types[ty.0 as usize] == TypeDef::Double
    }

    /// Runs `main` for the thread group `host` describes, wave by wave.
    pub(crate) fn run(&self, host: &mut Host) {
        let succs: Vec<Vec<usize>> = self.blocks.iter().map(|b| successors(b.term).to_vec()).collect();
        let layout = Layout::new(&succs);
        let mut vals: Vec<Vec<Option<u64>>> = self.insts.iter().map(|i| vec![None; host.wave * self.width(i.ty)]).collect();
        for first in (0..host.threads).step_by(host.wave) {
            let lanes = host.wave.min((host.threads - first) as usize);
            vals.iter_mut().for_each(|v| v.fill(None));
            let mut run = Run { m: self, host: &mut *host, first, lanes, vals, own: HashMap::new() };
            run.wave(&layout);
            vals = run.vals;
        }
    }

    /// Of the instructions of the reached blocks, those that make a double or read one:
    /// arithmetic and compares, and conversions (`fpext`, `fptrunc`, bit casts).
    pub(crate) fn double_operations(&self) -> (usize, usize) {
        let reached = self.reached();
        let double = |v: V| self.types[self.type_of(v).0 as usize] == TypeDef::Double;
        let insts = self.blocks.iter().enumerate().filter(|(b, _)| reached[*b]).flat_map(|(_, blk)| blk.body.iter().map(|&i| &self.insts[i as usize]));
        insts.fold((0, 0), |(arith, casts), inst| match inst.op {
            Op::Bin(_, a, _) | Op::Cmp(_, a, _) if double(a) => (arith + 1, casts),
            Op::Cast(_, a) if double(a) || self.types[inst.ty.0 as usize] == TypeDef::Double => (arith, casts + 1),
            _ => (arith, casts),
        })
    }

    /// The instructions of the reached blocks.
    pub(crate) fn size(&self) -> usize {
        let reached = self.reached();
        self.blocks.iter().enumerate().filter(|(b, _)| reached[*b]).map(|(_, blk)| blk.phis.len() + blk.body.len()).sum()
    }

    fn name(&self, v: V) -> String {
        match v {
            V::Inst(i) => format!("%{i}"),
            V::Global(g) => format!("@{}", self.globals[g as usize].name),
            V::Func(f) => format!("@{}", self.funcs[f as usize].name),
            V::Const(c) => match &self.consts[c as usize].1 {
                Const::Int(x) => format!("{x}"),
                Const::Float(b) => format!("{:?}f", f32::from_bits(*b)),
                Const::Undef => "undef".into(),
                Const::Aggregate(f) => format!("{{{}}}", f.iter().map(|&c| self.name(V::Const(c))).collect::<Vec<_>>().join(", ")),
            },
        }
    }

    /// The reached blocks as text, for a failing test's message.
    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        let reached = self.reached();
        for (b, blk) in self.blocks.iter().enumerate().filter(|(b, _)| reached[*b]) {
            let _ = writeln!(out, "b{b}:");
            for &i in blk.phis.iter().chain(&blk.body) {
                let n = |v: &V| self.name(*v);
                let list = |vs: &[V]| vs.iter().map(n).collect::<Vec<_>>().join(", ");
                let s = match &self.insts[i as usize].op {
                    Op::Bin(op, a, b) => format!("{op:?} {}, {}", n(a), n(b)),
                    Op::Cast(op, a) => format!("{op:?} {}", n(a)),
                    Op::Cmp(p, a, b) => format!("cmp {p} {}, {}", n(a), n(b)),
                    Op::Select(c, t, f) => format!("select {}, {}, {}", n(c), n(t), n(f)),
                    Op::Extract(a, k) => format!("extract {}, {k}", n(a)),
                    Op::Call(f, args) => format!("{}({})", self.funcs[*f as usize].name, list(args)),
                    Op::Phi(inc) => format!("phi {}", inc.iter().map(|(v, b)| format!("[{}, b{b}]", n(v))).collect::<Vec<_>>().join(" ")),
                    Op::Gep(_, p, idx) => format!("gep {}, {}", n(p), list(idx)),
                    Op::Load(p) => format!("load {}", n(p)),
                    Op::Store(p, v) => format!("store {}, {}", n(p), n(v)),
                    Op::AtomicRmw(op, p, v) => format!("atomicrmw {op:?} {}, {}", n(p), n(v)),
                    Op::CmpXchg(p, e, v) => format!("cmpxchg {}, {}, {}", n(p), n(e), n(v)),
                };
                let _ = writeln!(out, "  %{i} = {s}");
            }
            let _ = match blk.term {
                Some(Term::Br(t)) => writeln!(out, "  br b{t}"),
                Some(Term::CondBr(c, t, f)) => writeln!(out, "  br {}, b{t}, b{f}", self.name(c)),
                Some(Term::Ret) => writeln!(out, "  ret"),
                None => writeln!(out, "  (no end)"),
            };
        }
        out
    }
}

impl Run<'_> {
    fn wave(&mut self, layout: &Layout) {
        let m = self.m;
        // Each lane's block and the block it came from; `None` once returned.
        let mut at: Vec<Option<(usize, usize)>> = vec![Some((0, usize::MAX)); self.lanes];
        for _ in 0..BUDGET {
            let Some(turn) = at.iter().flatten().map(|&(b, from)| (layout.turn(b, from), b)).min() else {
                return;
            };
            let b = turn.1;
            let set: Vec<usize> = (0..self.lanes).filter(|&l| at[l].is_some_and(|(x, from)| (layout.turn(x, from), x) == turn)).collect();
            let blk = &m.blocks[b];
            // Joins read their values before any of them is written.
            let mut joined = Vec::new();
            for &p in &blk.phis {
                let Op::Phi(incoming) = &m.insts[p as usize].op else { unreachable!() };
                for &l in &set {
                    let from = at[l].expect("in the set").1;
                    let (v, _) = incoming.iter().find(|(_, q)| *q == from).unwrap_or_else(|| panic!("%{p} in b{b} has no value from b{from}"));
                    joined.push((p, l, self.get(*v, l)));
                }
            }
            for (p, l, v) in joined {
                self.vals[p as usize][l] = v;
            }
            for &i in &blk.body {
                self.inst(i, &set);
            }
            for &l in &set {
                at[l] = match blk.term {
                    Some(Term::Br(t)) => Some((t, b)),
                    Some(Term::CondBr(c, t, f)) => {
                        let c = self.get(c, l).unwrap_or_else(|| panic!("b{b} branches on an undefined value in lane {l}"));
                        Some((if c != 0 { t } else { f }, b))
                    }
                    Some(Term::Ret) => None,
                    None => panic!("b{b} has no end"),
                };
            }
        }
        panic!("the module does not end within {BUDGET} block runs");
    }

    /// Scalar `k` of `v` in `lane`.
    fn field(&self, v: V, lane: usize, k: usize) -> Option<u64> {
        let m = self.m;
        match v {
            V::Inst(i) => self.vals[i as usize][lane * m.width(m.insts[i as usize].ty) + k],
            V::Const(c) => match m.consts[c as usize] {
                (ty, Const::Int(x)) => Some(x as u64 & mask(m.bits(ty))),
                (_, Const::Float(bits)) => Some(u64::from(bits)),
                (_, Const::Undef) => None,
                (_, Const::Aggregate(_)) => panic!("an aggregate constant read as a value"),
            },
            // A pointer: the global, and the element in the low dword.
            V::Global(g) => Some(u64::from(g + 1) << 32),
            V::Func(_) => panic!("a function read as a value"),
        }
    }

    fn get(&self, v: V, lane: usize) -> Option<u64> {
        self.field(v, lane, 0)
    }

    /// `v` in `lane`, where an undefined value has no meaning.
    fn need(&self, v: V, lane: usize, what: &str) -> u64 {
        self.get(v, lane).unwrap_or_else(|| panic!("{what}: {} is undefined in lane {lane}", self.m.name(v)))
    }

    /// The integer fields of an aggregate constant.
    fn fields(&self, v: V) -> Vec<u64> {
        let V::Const(c) = v else { panic!("{} is not an aggregate constant", self.m.name(v)) };
        let Const::Aggregate(ids) = &self.m.consts[c as usize].1 else { panic!("{} is not an aggregate", self.m.name(v)) };
        ids.iter().map(|&f| self.m.int_value(V::Const(f)).expect("an integer field") as u64 & 0xFFFF_FFFF).collect()
    }

    fn inst(&mut self, i: u32, set: &[usize]) {
        let m = self.m;
        let inst = &m.insts[i as usize];
        let ty = inst.ty;
        if let Op::Call(f, args) = &inst.op {
            return self.call(i, &m.funcs[*f as usize].name, args, set);
        }
        for &l in set {
            let r = match &inst.op {
                Op::Bin(op, a, b) => self.get(*a, l).zip(self.get(*b, l)).and_then(|(a, b)| match () {
                    _ if m.is_f32(ty) => Some(float_bin(*op, a, b)),
                    _ if m.is_f64(ty) => Some(double_bin(*op, a, b)),
                    _ => int_bin(*op, m.bits(ty), a, b),
                }),
                Op::Cast(op, a) => self.get(*a, l).and_then(|x| cast(*op, &m.types[m.type_of(*a).0 as usize], &m.types[ty.0 as usize], x)),
                Op::Cmp(p, a, b) => {
                    let bits = m.bits(m.type_of(*a));
                    self.get(*a, l).zip(self.get(*b, l)).map(|(a, b)| u64::from(compare(*p, bits, a, b)))
                }
                Op::Select(c, t, f) => self.get(*c, l).and_then(|c| self.get(if c != 0 { *t } else { *f }, l)),
                Op::Extract(a, k) => self.field(*a, l, *k as usize),
                Op::Gep(_, p, idx) => {
                    let [zero, index] = idx[..] else { panic!("%{i}: a gep of {} indices", idx.len()) };
                    assert_eq!(m.int_value(zero), Some(0), "%{i}: a gep past its array");
                    self.get(*p, l).zip(self.get(index, l)).map(|(p, x)| p | x)
                }
                Op::Load(p) => {
                    let p = self.need(*p, l, "a load's address");
                    self.cell(p, l).0
                }
                Op::Store(p, v) => {
                    let (p, v) = (self.need(*p, l, "a store's address"), self.get(*v, l));
                    let (_, own) = self.cell(p, l);
                    *own.unwrap_or_else(|| panic!("%{i}: a store to a constant table")) = v;
                    continue;
                }
                Op::AtomicRmw(..) => panic!("atomicrmw is not supported"),
                Op::CmpXchg(..) => panic!("cmpxchg is not supported"),
                Op::Phi(_) | Op::Call(..) => unreachable!(),
            };
            self.vals[i as usize][l] = r;
        }
    }

    /// What the pointer `p` reads in `lane`, and the lane's own cell where
    /// the global is a variable.
    fn cell(&mut self, p: u64, lane: usize) -> (Option<u64>, Option<&mut Option<u64>>) {
        let m = self.m;
        let (g, index) = ((p >> 32) as u32 - 1, p as u32 as usize);
        let global = &m.globals[g as usize];
        let init = global.init.unwrap_or_else(|| panic!("thread-group shared memory ({}) is not supported", global.name));
        let start = match &m.consts[init as usize] {
            (_, Const::Aggregate(ids)) => {
                let id = *ids.get(index).unwrap_or_else(|| panic!("element {index} is outside {}", global.name));
                self.field(V::Const(id), lane, 0)
            }
            _ => self.field(V::Const(init), lane, 0),
        };
        if !global.mutable {
            return (start, None);
        }
        let lanes = self.lanes;
        let cell = &mut self.own.entry((g, index)).or_insert_with(|| vec![start; lanes])[lane];
        (*cell, Some(cell))
    }

    /// The buffer a handle shows.
    fn buffer(&mut self, handle: V, lane: usize, what: &str) -> &mut Vec<u8> {
        let h = self.need(handle, lane, what);
        assert!(h != u64::MAX, "{what} through a view-heap slot that shows nothing, in lane {lane}");
        &mut self.host.buffers[h as usize]
    }

    fn call(&mut self, i: u32, name: &str, args: &[V], set: &[usize]) {
        let m = self.m;
        let class = name.strip_prefix("dx.op.").unwrap_or(name);
        let class = class.split('.').next().unwrap_or(class);
        let float = name.ends_with(".f32");
        let width = m.width(m.insts[i as usize].ty);
        let opcode = m.int_value(args[0]).expect("a dx.op's opcode");
        // Wave operations: over the lanes that run this block together.
        let first = set[0];
        let active = |r: &Self, v: V, what: &str| -> Vec<u64> { set.iter().map(|&l| r.need(v, l, what)).collect() };
        let wave: Option<Vec<Option<u64>>> = match (class, opcode) {
            ("waveReadLaneFirst", 118) => Some(vec![Some(self.need(args[1], first, name)); set.len()]),
            ("waveAnyTrue", 113) => Some(vec![Some(u64::from(active(self, args[1], name).iter().any(|&x| x != 0))); set.len()]),
            ("waveAllTrue", 114) => Some(vec![Some(u64::from(active(self, args[1], name).iter().all(|&x| x != 0))); set.len()]),
            ("waveIsFirstLane", 110) => Some(set.iter().map(|&l| Some(u64::from(l == first))).collect()),
            ("waveGetLaneIndex", 111) => Some(set.iter().map(|&l| Some(l as u64)).collect()),
            ("waveGetLaneCount", 112) => Some(vec![Some(self.host.wave as u64); set.len()]),
            // Of a lane that does not run this block with the reader: undefined.
            ("waveReadLaneAt", 117) => Some(set.iter().map(|&l| self.get(args[2], l).filter(|at| set.contains(&(*at as usize))).and_then(|at| self.get(args[1], at as usize))).collect()),
            ("waveActiveBit", 120) => {
                let (bits, kind) = (active(self, args[1], name), m.int_value(args[2]).expect("a constant kind"));
                let all = match kind {
                    0 => bits.iter().fold(!0, |a, &x| a & x),
                    1 => bits.iter().fold(0, |a, &x| a | x),
                    2 => bits.iter().fold(0, |a, &x| a ^ x),
                    _ => panic!("{name} kind {kind} is not supported"),
                };
                Some(vec![Some(all & mask(m.bits(m.type_of(args[1])))); set.len()])
            }
            ("waveActiveBallot", 116) => {
                let bits = active(self, args[1], name);
                let ballot = set.iter().zip(&bits).filter(|(_, b)| **b != 0).fold(0u128, |a, (&l, _)| a | 1 << l);
                for &l in set {
                    for k in 0..4 {
                        self.vals[i as usize][l * 4 + k] = Some((ballot >> (32 * k)) as u32 as u64);
                    }
                }
                return;
            }
            _ if class.starts_with("wave") || class.starts_with("quad") => panic!("{name} (opcode {opcode}) is not supported"),
            _ => None,
        };
        if let Some(wave) = wave {
            for (&l, v) in set.iter().zip(wave) {
                self.vals[i as usize][l] = v;
            }
            return;
        }
        // A view-heap index without the non-uniform mark is one value for the lanes that
        // make the handle together (D3D12 leaves anything else undefined).
        if (class, opcode) == ("createHandleFromHeap", 218) && m.int_value(args[3]) == Some(0) {
            let slots: Vec<Option<u64>> = set.iter().map(|&l| self.get(args[1], l)).collect();
            assert!(slots.iter().all(|s| *s == slots[0]), "{name}: an index without the non-uniform mark differs between lanes: {slots:?}");
        }
        let one = |x: Option<u64>| ([x, None, None, None, None], 1);
        for &l in set {
            let at = self.first as usize + l;
            let thread = self.host.order.get(at).map_or(at as u64, |&t| t.into());
            let arg = |r: &Self, k: usize| r.get(args[k], l);
            let component = |k: usize| m.int_value(args[k]).expect("a constant component");
            let read = |bytes: &[u8], at: usize| bytes.get(at..at + 4).map(|d| u64::from(u32::from_le_bytes(d.try_into().expect("a dword"))));
            // The result's scalars and how many they are.
            let (out, n): ([Option<u64>; 5], usize) = match (class, opcode) {
                ("threadIdInGroup", 95) => one(Some(if component(1) == 0 { thread } else { 0 })),
                ("flattenedThreadIdInGroup", 96) => one(Some(thread)),
                ("threadId", 93) => one(Some(if component(1) == 0 { u64::from(self.host.group * self.host.threads) + thread } else { 0 })),
                ("groupId", 94) => one(Some(if component(1) == 0 { u64::from(self.host.group) } else { 0 })),
                ("isHelperLane", 221) => one(Some(0)),
                ("createHandleFromBinding", 217) => {
                    let [_, _, space, kind] = self.fields(args[1])[..] else { panic!("{name}: a binding of four fields") };
                    let index = self.need(args[2], l, name);
                    let buffer = self.host.bound.get(&(kind, space, index));
                    one(Some(*buffer.unwrap_or_else(|| panic!("nothing is bound at class {kind} space {space} index {index}")) as u64))
                }
                ("createHandleFromHeap", 218) => {
                    assert_eq!(m.int_value(args[2]), Some(0), "{name}: sampler heaps are not supported");
                    // A slot that shows nothing is found out when it is read or written.
                    one(arg(self, 1).map(|slot| self.host.heap.get(&slot).map_or(u64::MAX, |&b| b as u64)))
                }
                ("annotateHandle", 216) => one(arg(self, 1)),
                ("cbufferLoadLegacy", 59) => {
                    let row = self.need(args[2], l, name) as usize;
                    let bytes = self.buffer(args[1], l, name);
                    assert!(16 * row + 16 <= bytes.len(), "{name}: row {row} is outside the constants");
                    (std::array::from_fn(|k| read(bytes, 16 * row + 4 * k)), 4)
                }
                ("rawBufferLoad", 139) => {
                    let (offset, comps) = (self.need(args[2], l, name) as usize, component(4));
                    let bytes = self.buffer(args[1], l, name);
                    // Outside the buffer a read gives zero; the fifth scalar is the status.
                    let comp = |k: usize| (comps >> k & 1 != 0).then(|| read(bytes, offset + 4 * k).unwrap_or(0));
                    (std::array::from_fn(|k| if k == 4 { Some(1) } else { comp(k) }), 5)
                }
                ("rawBufferStore", 140) => {
                    let (offset, comps) = (self.need(args[2], l, name) as usize, component(8));
                    for k in (0..4).filter(|k| comps >> k & 1 != 0) {
                        let v = self.need(args[4 + k], l, name) as u32;
                        // Outside the buffer a write is dropped.
                        if let Some(dword) = self.buffer(args[1], l, name).get_mut(offset + 4 * k..offset + 4 * k + 4) {
                            dword.copy_from_slice(&v.to_le_bytes());
                        }
                    }
                    ([None; 5], 0)
                }
                ("legacyF16ToF32", 131) => one(arg(self, 1).map(|h| u64::from(half_to_f32(h as u16)))),
                ("unary" | "unaryBits" | "isSpecialFloat", _) => one(arg(self, 1).map(|a| unary(name, opcode, float, a))),
                ("binary", _) => one(arg(self, 1).zip(arg(self, 2)).and_then(|(a, b)| binary(name, opcode, float, a, b))),
                ("tertiary", _) => one(arg(self, 1).zip(arg(self, 2)).zip(arg(self, 3)).and_then(|((a, b), c)| tertiary(name, opcode, float, a, b, c))),
                ("quaternary", 53) if !float => {
                    let args = [1, 2, 3, 4].map(|k| arg(self, k).map(|x| x as u32));
                    one(args.iter().all(Option::is_some).then(|| u64::from(bfi(args.map(Option::unwrap)))))
                }
                _ => panic!("{name} (opcode {opcode}) is not supported"),
            };
            assert_eq!(n, width, "{name}: its result has {width} scalars");
            self.vals[i as usize][l * width..(l + 1) * width].copy_from_slice(&out[..n]);
        }
    }
}

fn int_bin(op: Bin, bits: u32, a: u64, b: u64) -> Option<u64> {
    let s = |x| signed(bits, x);
    // A shift by the width or more, and a division by zero: the host's choice.
    let amount = (b < u64::from(bits)).then_some(b as u32);
    let r = match op {
        Bin::Add => a.wrapping_add(b),
        Bin::Sub => a.wrapping_sub(b),
        Bin::Mul => a.wrapping_mul(b),
        Bin::UDiv => a.checked_div(b)?,
        Bin::SDiv => s(a).checked_div(s(b))? as u64,
        Bin::URem => a.checked_rem(b)?,
        Bin::Shl => a << amount?,
        Bin::LShr => a >> amount?,
        Bin::AShr => (s(a) >> amount?) as u64,
        Bin::And => a & b,
        Bin::Or => a | b,
        Bin::Xor => a ^ b,
    };
    Some(r & mask(bits))
}

fn float_bin(op: Bin, a: u64, b: u64) -> u64 {
    let (x, y) = (f32::from_bits(a as u32), f32::from_bits(b as u32));
    let r = match op {
        Bin::Add => x + y,
        Bin::Sub => x - y,
        Bin::Mul => x * y,
        // The float forms share the integer codes: `fdiv` is 4.
        Bin::SDiv => x / y,
        _ => panic!("{op:?} of floats is not supported"),
    };
    u64::from(nan_of(r, &[x, y]))
}

/// A double operation, with the NaN rule of [`nan_of`].
fn double_bin(op: Bin, a: u64, b: u64) -> u64 {
    let (x, y) = (f64::from_bits(a), f64::from_bits(b));
    let r = match op {
        Bin::Add => x + y,
        Bin::Sub => x - y,
        Bin::Mul => x * y,
        _ => panic!("{op:?} of doubles is not supported"),
    };
    if !r.is_nan() {
        return r.to_bits();
    }
    [x, y].iter().find(|v| v.is_nan()).map_or(0x7FF8_0000_0000_0000, |v| v.to_bits() | 1 << 51)
}

/// An f32 as a double: exact; a NaN keeps its sign and the top of its payload, quieted.
fn widened(x: u32) -> u64 {
    let f = f32::from_bits(x);
    if !f.is_nan() {
        return f64::from(f).to_bits();
    }
    u64::from(x >> 31) << 63 | 0x7FF8_0000_0000_0000 | u64::from(x & 0x007F_FFFF) << 29
}

/// A double rounded to nearest even as an f32; a NaN keeps its sign and the top of its
/// payload, quieted.
fn narrowed(x: u64) -> u32 {
    let f = f64::from_bits(x);
    if !f.is_nan() {
        return (f as f32).to_bits();
    }
    ((x >> 63) as u32) << 31 | 0x7FC0_0000 | (x >> 29) as u32 & 0x007F_FFFF
}

fn compare(p: u8, bits: u32, a: u64, b: u64) -> bool {
    if p <= pred::TRUE && bits == 64 {
        let (x, y) = (f64::from_bits(a), f64::from_bits(b));
        return if x.is_nan() || y.is_nan() { p & 8 != 0 } else { (p & 1 != 0 && x == y) || (p & 2 != 0 && x > y) || (p & 4 != 0 && x < y) };
    }
    if p <= pred::TRUE {
        let (x, y) = (f32::from_bits(a as u32), f32::from_bits(b as u32));
        // Bits 0-2 of a float predicate: equal, greater, less; bit 3: or unordered.
        return if x.is_nan() || y.is_nan() { p & 8 != 0 } else { (p & 1 != 0 && x == y) || (p & 2 != 0 && x > y) || (p & 4 != 0 && x < y) };
    }
    let (sa, sb) = (signed(bits, a), signed(bits, b));
    match p {
        pred::EQ => a == b,
        pred::NE => a != b,
        pred::IUGT => a > b,
        pred::IUGE => a >= b,
        pred::IULT => a < b,
        pred::IULE => a <= b,
        pred::SGT => sa > sb,
        pred::SGE => sa >= sb,
        pred::SLT => sa < sb,
        pred::SLE => sa <= sb,
        _ => panic!("compare predicate {p} is not supported"),
    }
}

fn cast(op: Cast, from: &TypeDef, to: &TypeDef, x: u64) -> Option<u64> {
    let int = |t: &TypeDef| match t {
        TypeDef::Int(n) => *n,
        _ => panic!("{op:?} between {from:?} and {to:?} is not supported"),
    };
    let f32_only = |t: &TypeDef| assert!(*t == TypeDef::Float, "{op:?} between {from:?} and {to:?} is not supported");
    Some(match op {
        Cast::Trunc => x & mask(int(to)),
        Cast::ZExt => x,
        Cast::SExt => signed(int(from), x) as u64 & mask(int(to)),
        Cast::Bitcast => x,
        Cast::UiToFp => {
            f32_only(to);
            u64::from((x as f32).to_bits())
        }
        Cast::SiToFp => {
            f32_only(to);
            u64::from((signed(int(from), x) as f32).to_bits())
        }
        // A float outside the integer's range, or a NaN: the host's choice.
        Cast::FpToUi => {
            f32_only(from);
            let (f, bits) = (f32::from_bits(x as u32).trunc(), int(to));
            (f >= 0.0 && f64::from(f) <= mask(bits) as f64).then(|| f as u64)?
        }
        Cast::FpToSi => {
            f32_only(from);
            let (f, bits) = (f64::from(f32::from_bits(x as u32).trunc()), int(to));
            let limit = (1u64 << (bits - 1)) as f64;
            (f >= -limit && f < limit).then(|| f as i64 as u64 & mask(bits))?
        }
        Cast::FpExt if *from == TypeDef::Float && *to == TypeDef::Double => widened(x as u32),
        Cast::FpTrunc if *from == TypeDef::Double && *to == TypeDef::Float => u64::from(narrowed(x)),
        Cast::FpExt | Cast::FpTrunc => panic!("{op:?} between {from:?} and {to:?} is not supported"),
    })
}

pub(crate) fn unary(name: &str, opcode: i64, float: bool, a: u64) -> u64 {
    let x = f32::from_bits(a as u32);
    let f = |r: f32| u64::from(nan_of(r, &[x]));
    let a32 = a as u32;
    match (opcode, float) {
        (6, true) => a & 0x7FFF_FFFF,
        // Saturate: a NaN gives +0; a zero keeps its sign (the host's choice: D3D does not say).
        (7, true) if x.is_nan() || x < 0.0 => 0,
        (7, true) if x > 1.0 => u64::from(1f32.to_bits()),
        (7, true) => a,
        (8, true) => u64::from(x.is_nan()),
        (9, true) => u64::from(x.is_infinite()),
        (10, true) => u64::from(x.is_finite()),
        // Frc: `x - floor(x)`, rounded.
        (22, true) => f(x - x.floor()),
        (24, true) => f(x.sqrt()),
        (26, true) => f(x.round_ties_even()),
        (27, true) => f(x.floor()),
        (28, true) => f(x.ceil()),
        (29, true) => f(x.trunc()),
        (30, false) => u64::from(a32.reverse_bits()),
        (31, false) => u64::from(a32.count_ones()),
        // FirstbitLo: the lowest set bit's number, -1 of zero.
        (32, false) => u64::from(if a32 == 0 { u32::MAX } else { a32.trailing_zeros() }),
        // FirstbitHi, FirstbitSHi: the place from the top of the highest set bit (of the
        // highest bit that is not the sign), -1 for none.
        (33, false) => u64::from(if a32 == 0 { u32::MAX } else { a32.leading_zeros() }),
        (34, false) => match a32 ^ ((a32 as i32) >> 31) as u32 {
            0 => u64::from(u32::MAX),
            x => u64::from(x.leading_zeros()),
        },
        _ => panic!("{name} (opcode {opcode}) is not supported"),
    }
}

pub(crate) fn binary(name: &str, opcode: i64, float: bool, a: u64, b: u64) -> Option<u64> {
    let (x, y) = (f32::from_bits(a as u32), f32::from_bits(b as u32));
    let (ia, ib) = (a as u32 as i32, b as u32 as i32);
    Some(match (opcode, float) {
        // FMax, FMin: the operand that is a number where one is not; of zeros of both
        // signs, either (the host's choice).
        (35 | 36, true) => match (x.is_nan(), y.is_nan()) {
            (true, true) => u64::from(nan_of(f32::NAN, &[x, y])),
            (true, false) => b,
            (false, true) => a,
            _ if x == y && a != b && !ORDERED_ZEROS.get() => return None,
            _ if x == y && a != b => if opcode == 36 { a | b } else { a & b },
            _ => u64::from((if (opcode == 35) == (x > y) { x } else { y }).to_bits()),
        },
        (37, false) => ia.max(ib) as u32 as u64,
        (38, false) => ia.min(ib) as u32 as u64,
        (39, false) => a.max(b),
        (40, false) => a.min(b),
        _ => panic!("{name} (opcode {opcode}) is not supported"),
    })
}

pub(crate) fn tertiary(name: &str, opcode: i64, float: bool, a: u64, b: u64, c: u64) -> Option<u64> {
    let (x, y, z) = (f32::from_bits(a as u32), f32::from_bits(b as u32), f32::from_bits(c as u32));
    Some(match (opcode, float) {
        // FMad, not fused: the product rounded, then the sum.
        (46, true) => float_bin(Bin::Add, u64::from(nan_of(x * y, &[x, y])), u64::from(z.to_bits())),
        (48 | 49, false) => u64::from((a as u32).wrapping_mul(b as u32).wrapping_add(c as u32)),
        (51 | 52, false) => u64::from(bfe(a as u32, b as u32, c as u32, opcode == 51)),
        _ => panic!("{name} (opcode {opcode}) is not supported"),
    })
}

/// Ibfe (`signed`) and Ubfe of `value`, as DXIL.rst gives them after D3D11's `ibfe` and
/// `ubfe`: width and offset their low 5 bits, no field for width 0, a field that runs past
/// bit 31 shifted down alone.
pub(crate) fn bfe(width: u32, offset: u32, value: u32, signed: bool) -> u32 {
    let (w, o) = (width & 31, offset & 31);
    let shr = |x: u32, by: u32| if signed { ((x as i32) >> by) as u32 } else { x >> by };
    match w {
        0 => 0,
        _ if w + o < 32 => shr(value << (32 - (w + o)), 32 - w),
        _ => shr(value, o),
    }
}

/// Bfi as DXIL.rst gives it after D3D11's `bfi`: `[width, offset, insert, base]`, the
/// low `width` bits of `insert` at bit `offset` of `base`, width and offset their low 5 bits.
pub(crate) fn bfi([width, offset, insert, base]: [u32; 4]) -> u32 {
    let (w, o) = (width & 31, offset & 31);
    let mask = (((1u64 << w) - 1) << o) as u32;
    (insert << o) & mask | base & !mask
}

/// The interpreter's own rules, on modules written by hand.
mod tests {
    use super::*;

    /// Calls `dx.op.<name>` with `args` (the opcode first), declared by their types.
    fn op(m: &mut Module, block: usize, name: &str, ret: Ty, args: Vec<V>) -> V {
        let params = args.iter().map(|&a| m.type_of(a)).collect();
        let ty = m.func_ty(ret, params);
        let f = m.function(&format!("dx.op.{name}"), ty, None, false);
        m.call(block, f, args)
    }

    fn thread(m: &mut Module, block: usize) -> V {
        let (i32t, code, x) = (m.int(32), m.i32(95), m.i32(0));
        op(m, block, "threadIdInGroup.i32", i32t, vec![code, x])
    }

    fn first_lane(m: &mut Module, block: usize, v: V) -> V {
        let (i32t, code) = (m.int(32), m.i32(118));
        op(m, block, "waveReadLaneFirst.i32", i32t, vec![code, v])
    }

    /// Stores `v` at the thread's dword of the buffer at heap slot 0, and returns.
    fn store(m: &mut Module, block: usize, tid: V, v: V) {
        let (i32t, i1, i8t, void) = (m.int(32), m.int(1), m.int(8), m.void());
        let pointer = m.ptr(i8t);
        let handle = m.named_struct("dx.types.Handle", vec![pointer]);
        let (make, slot, no) = (m.i32(218), m.i32(0), m.int_const(i1, 0));
        let h = op(m, block, "createHandleFromHeap", handle, vec![make, slot, no, no]);
        let two = m.i32(2);
        let at = m.bin(block, Bin::Shl, tid, two);
        let (code, undef, mask, align) = (m.i32(140), m.undef(i32t), m.i8(1), m.i32(4));
        op(m, block, "rawBufferStore.i32", void, vec![code, h, at, undef, v, undef, undef, undef, mask, align]);
        m.terminate(block, Term::Ret);
    }

    /// What each of `threads` threads stored, on waves of `wave` lanes.
    fn run(m: &Module, wave: usize, threads: u32) -> Vec<u32> {
        let buffers = vec![vec![0; 4 * threads as usize]];
        let mut host = Host { wave, threads, order: Vec::new(), group: 0, bound: HashMap::new(), heap: HashMap::from([(0, 0)]), buffers };
        m.run(&mut host);
        host.buffers[0].chunks(4).map(|d| u32::from_le_bytes(d.try_into().expect("a dword"))).collect()
    }

    /// The lanes of a wave part at a branch and meet again at the join: a
    /// first-lane read sees its own side's lanes inside the branch and the
    /// whole wave behind it.
    #[test]
    fn lanes_part_at_a_branch_and_meet_at_the_join() {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, odd, even, join] = std::array::from_fn(|_| m.new_block());
        let tid = thread(&mut m, entry);
        let (one, zero) = (m.i32(1), m.i32(0));
        let bit = m.bin(entry, Bin::And, tid, one);
        let is_odd = m.cmp(entry, pred::NE, bit, zero);
        m.terminate(entry, Term::CondBr(is_odd, odd, even));
        let first_odd = first_lane(&mut m, odd, tid);
        m.terminate(odd, Term::Br(join));
        let first_even = first_lane(&mut m, even, tid);
        m.terminate(even, Term::Br(join));
        let side = m.phi(join, i32t);
        m.set_phi(side, vec![(first_odd, odd), (first_even, even)]);
        let all = first_lane(&mut m, join, tid);
        let eight = m.i32(8);
        let side = m.bin(join, Bin::Shl, side, eight);
        let both = m.bin(join, Bin::Or, side, all);
        store(&mut m, join, tid, both);
        assert_eq!(run(&m, 4, 8), [0x000, 0x100, 0x000, 0x100, 0x404, 0x504, 0x404, 0x504]);
        assert_eq!(run(&m, 1, 4), [0x000, 0x101, 0x202, 0x303]);
    }

    /// A lane that leaves a loop waits behind it for the lanes still inside,
    /// and the lanes inside go round together: thread `t` goes round `t & 3`
    /// times, adding the first lane's thread each time.
    #[test]
    fn lanes_that_left_a_loop_wait_for_the_others() {
        let mut m = Module::default();
        let i32t = m.int(32);
        let [entry, head, body, after] = std::array::from_fn(|_| m.new_block());
        let tid = thread(&mut m, entry);
        let (zero, one, three, eight) = (m.i32(0), m.i32(1), m.i32(3), m.i32(8));
        let trips = m.bin(entry, Bin::And, tid, three);
        m.terminate(entry, Term::Br(head));
        let (n, sum) = (m.phi(head, i32t), m.phi(head, i32t));
        let go = m.cmp(head, pred::IULT, n, trips);
        m.terminate(head, Term::CondBr(go, body, after));
        let first = first_lane(&mut m, body, tid);
        let sum1 = m.bin(body, Bin::Add, sum, first);
        let n1 = m.bin(body, Bin::Add, n, one);
        m.terminate(body, Term::Br(head));
        m.set_phi(n, vec![(zero, entry), (n1, body)]);
        m.set_phi(sum, vec![(zero, entry), (sum1, body)]);
        let behind = first_lane(&mut m, after, tid);
        let sum = m.bin(after, Bin::Shl, sum, eight);
        let both = m.bin(after, Bin::Or, sum, behind);
        store(&mut m, after, tid, both);
        // Rounds 1, 2, 3 are run by threads {1, 2, 3}, {2, 3}, {3}.
        assert_eq!(run(&m, 4, 4), [0x000, 0x100, 0x300, 0x600]);
    }

    #[test]
    #[should_panic(expected = "is undefined in lane 0")]
    fn an_undefined_value_stops_at_a_store() {
        let mut m = Module::default();
        let entry = m.new_block();
        let tid = thread(&mut m, entry);
        let width = m.i32(32);
        let shifted = m.bin(entry, Bin::Shl, tid, width);
        store(&mut m, entry, tid, shifted);
        run(&m, 1, 1);
    }

    #[test]
    #[should_panic(expected = "dx.op.barrier (opcode 80) is not supported")]
    fn an_unknown_operation_is_named() {
        let mut m = Module::default();
        let entry = m.new_block();
        let (void, code, mode) = (m.void(), m.i32(80), m.i32(2));
        op(&mut m, entry, "barrier", void, vec![code, mode]);
        m.terminate(entry, Term::Ret);
        run(&m, 1, 1);
    }
}
