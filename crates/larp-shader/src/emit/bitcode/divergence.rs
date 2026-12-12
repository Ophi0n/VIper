//! Divergence (uniformity) analysis of a finished module: which values
//! every lane of a wave holds alike, so that a driver's compiler may keep
//! one copy in a scalar register, and which each lane holds of its own, in
//! a vector register. Read-only: nothing here changes a translation.
//!
//! A MODEL. Open compilers decide scalar against vector from such an
//! analysis; what AMD's Windows D3D12 compiler proves is not known. The
//! counts are to be calibrated against Radeon GPU Analyzer's output.
//!
//! The algorithm is the published one, written from its descriptions (no
//! code of theirs): Karrenberg and Hack, "Whole-Function Vectorization"
//! (CGO 2011) and "Improving Performance of OpenCL on CPUs" (CC 2012);
//! LLVM's `DivergenceAnalysis` and `SyncDependenceAnalysis` (today
//! `GenericUniformityImpl.h`); Mesa's `nir_divergence_analysis.c`.
//!
//! Sources of divergence:
//! - a `dx.op` the table below does not name ([`rule`]): the inputs of an
//!   invocation (`loadInput`, thread and group ids, system values,
//!   `waveGetLaneIndex`, `isHelperLane`), prefix operations, ray queries;
//! - atomics;
//! - a handle marked non-uniform, whatever its index (the mark tells the
//!   compiler that lanes may name different views);
//! - a read of a thread's own variable (LLVM counts every load of private
//!   memory);
//! - a read of memory the module stores to with a lane's own operand
//!   ([`Flow::stored`]): of a writable view when any store or atomic to a
//!   view has a divergent handle, address or value (views are not told
//!   apart: two may show the same memory), of group memory when a store to
//!   that variable has. Conservative: by the address alone such a read
//!   would be uniform; Mesa has the same doubt as an option
//!   (`nir_divergence_uniform_load_tears`);
//! - every read of a view where [`Assumptions::uniform_readonly_loads`] is
//!   off.
//!
//! Sources of uniformity: constants; wave reductions (`waveReadLaneFirst`,
//! `waveAnyTrue`, `waveAllTrue`, `waveActiveAllEqual`, `waveActiveBallot`,
//! `waveActiveOp`, `waveActiveBit`, `waveAllOp`, `waveGetLaneCount`),
//! whatever they read; `waveReadLaneAt` unless both its value and its lane
//! are divergent.
//!
//! Propagation, to a fixed point:
//! - data: an instruction with a divergent operand is divergent. Constant
//!   buffer reads, constant tables, reads of views (loads and samples, by
//!   their handle and coordinates), arithmetic, handles and resource sizes
//!   are functions of their operands;
//! - sync dependence: a join of two disjoint paths from a divergent branch
//!   merges lanes that came different ways, so its phis are divergent,
//!   but those whose incoming values are one same value. The joins are
//!   found as the places of the phis of a variable assigned on both sides
//!   of the branch (the iterated dominance frontier of its successors),
//!   by labels carried forward ([`Flow::part`]);
//! - temporal divergence: when lanes leave a loop apart (an exit is
//!   reached by lanes that parted from those going round), a value made in
//!   the loop is divergent where it is read outside it, though uniform
//!   inside. The loop then parts lanes to its exits as a branch does;
//! - a branch is divergent when its condition is.
//!
//! An undefined incoming value of a phi is a value like any other (LLVM
//! ignores it). A graph with a cycle entered at two places is not
//! analysed: every value and branch of it counts as divergent (the
//! structurer writes none).

use super::{Const, Module, Op, Term, V, for_each_operand};

/// What the model takes for granted of the driver's compiler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Assumptions {
    /// A read of a read-only view (an SRV: the host's tables, the title's
    /// buffers and textures) through a uniform handle at uniform
    /// coordinates is uniform. ACO and LLPC make such a read a scalar
    /// load; whether AMD's Windows compiler does is what is not known.
    /// Off: every read of a view is divergent.
    pub uniform_readonly_loads: bool,
}

impl Default for Assumptions {
    fn default() -> Self {
        Self {
            uniform_readonly_loads: true,
        }
    }
}

/// A count of things by what the analysis found of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Split {
    pub uniform: u32,
    pub divergent: u32,
}

/// The phis written, each counted once: by the first of `data`, `sync`
/// and `temporal` that applies, else as uniform.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Phis {
    pub uniform: u32,
    /// An incoming value is divergent where it is made.
    pub data: u32,
    /// Every incoming value is uniform where the phi reads it: the join of
    /// a divergent branch alone makes it divergent (a scalar the console
    /// wrote in a region lanes skip, now parked in a vector register).
    pub sync: u32,
    /// Uniform in a loop and read after it, the lanes having left the loop
    /// apart: the phi itself (a loop's count read after the loop), or a
    /// value it joins.
    pub temporal: u32,
}

/// What the analysis found of a module.
#[derive(Default)]
pub(super) struct Found {
    /// Per instruction: each lane holds its own value of it, where it is
    /// made or where it is read after its loop.
    pub per_lane: Vec<bool>,
    /// Conditional branches.
    pub branches: Split,
    pub phis: Phis,
    /// `dx.op` reads of constant buffers and views, by their handle and
    /// address.
    pub loads: Split,
}

/// How a call's result follows from its operands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// Divergent whatever it reads.
    Source,
    /// Uniform whatever it reads.
    Reduction,
    /// Divergent when an operand is.
    Operands,
    /// As [`Rule::Operands`], and when marked non-uniform.
    Handle,
    /// Divergent when the value and the lane both are.
    LaneAt,
    /// A read of a constant buffer: as [`Rule::Operands`].
    Constants,
    /// A read of a view: as [`Rule::Operands`], and by the view.
    View,
}

/// A `dx.op` callee's class: `rawBufferLoad` of `dx.op.rawBufferLoad.i32`.
fn class(name: &str) -> &str {
    let name = name.strip_prefix("dx.op.").unwrap_or("");
    name.split('.').next().unwrap_or("")
}

fn rule(class: &str) -> Rule {
    match class {
        "waveReadLaneFirst" | "waveAnyTrue" | "waveAllTrue" | "waveActiveAllEqual"
        | "waveActiveBallot" | "waveActiveOp" | "waveActiveBit" | "waveAllOp"
        | "waveGetLaneCount" => Rule::Reduction,
        "waveReadLaneAt" => Rule::LaneAt,
        "createHandle" | "createHandleFromBinding" | "createHandleFromHeap" => Rule::Handle,
        "cbufferLoad" | "cbufferLoadLegacy" => Rule::Constants,
        "bufferLoad" | "rawBufferLoad" | "textureLoad" | "textureGather" | "textureGatherCmp"
        | "sample" | "sampleBias" | "sampleLevel" | "sampleGrad" | "sampleCmp"
        | "sampleCmpLevelZero" | "sampleCmpLevel" | "calculateLOD" => Rule::View,
        "unary"
        | "unaryBits"
        | "binary"
        | "binaryWithTwoOuts"
        | "binaryWithCarryOrBorrow"
        | "tertiary"
        | "quaternary"
        | "dot2"
        | "dot3"
        | "dot4"
        | "isSpecialFloat"
        | "makeDouble"
        | "splitDouble"
        | "legacyF32ToF16"
        | "legacyF16ToF32"
        | "annotateHandle"
        | "getDimensions"
        | "quadReadLaneAt"
        | "quadOp" => Rule::Operands,
        _ => Rule::Source,
    }
}

/// A store or an atomic to a view.
fn stores_to_a_view(class: &str) -> bool {
    matches!(
        class,
        "bufferStore" | "rawBufferStore" | "textureStore" | "atomicBinOp" | "atomicCompareExchange"
    )
}

/// No block, no loop, no label.
const NONE: usize = usize::MAX;

/// A natural loop.
struct Loop {
    header: usize,
    /// Per block: in the loop.
    body: Vec<bool>,
    /// The blocks outside it that a block of it branches to.
    exits: Vec<usize>,
    /// The loop around it.
    parent: usize,
}

struct Flow<'a> {
    m: &'a Module,
    assumed: Assumptions,
    /// The blocks reached from the entry, in reverse postorder.
    rpo: Vec<usize>,
    reducible: bool,
    /// Inner loops before the loops around them.
    loops: Vec<Loop>,
    /// Per block: the innermost loop it is in.
    innermost: Vec<usize>,
    /// Per instruction: its block.
    block: Vec<usize>,
    /// Per instruction: the instructions that read it.
    users: Vec<Vec<u32>>,
    /// Per instruction: the blocks that branch on it.
    conds: Vec<Vec<usize>>,
    /// The reads of memory a store can change.
    reads: Vec<u32>,
    /// Per instruction: divergent where it is made.
    divergent: Vec<bool>,
    /// Per block: lanes that came different ways meet here.
    join: Vec<bool>,
    /// Per block: its branch is divergent.
    branched: Vec<bool>,
    /// Per loop: lanes leave it apart.
    apart: Vec<bool>,
    /// Per global, then for the views as one: stored to with a lane's own
    /// handle, address or value.
    stored: Vec<bool>,
    /// Instructions to look at again, and blocks whose branch became
    /// divergent.
    work: Vec<u32>,
    branches: Vec<usize>,
}

impl<'a> Flow<'a> {
    fn new(m: &'a Module, assumed: Assumptions) -> Self {
        let n = m.blocks.len();
        let (rpo, preds, idom) = m.analyze();
        let mut order = vec![NONE; n];
        for (k, &b) in rpo.iter().enumerate() {
            order[b] = k;
        }
        let dominates = |a: usize, mut b: usize| {
            while b != a && b != 0 {
                b = idom[b];
            }
            b == a
        };
        // A loop by each header: the blocks that reach a back edge to it.
        let mut loops: Vec<Loop> = Vec::new();
        let mut reducible = true;
        for &latch in &rpo {
            for &header in m.successors(latch).iter() {
                if order[header] > order[latch] {
                    continue;
                }
                if !dominates(header, latch) {
                    reducible = false;
                    continue;
                }
                let found = loops.iter().position(|l| l.header == header);
                let l = found.unwrap_or_else(|| {
                    let mut body = vec![false; n];
                    body[header] = true;
                    loops.push(Loop {
                        header,
                        body,
                        exits: Vec::new(),
                        parent: NONE,
                    });
                    loops.len() - 1
                });
                let mut stack = vec![latch];
                while let Some(b) = stack.pop() {
                    if !std::mem::replace(&mut loops[l].body[b], true) {
                        stack.extend(&preds[b]);
                    }
                }
            }
        }
        loops.sort_by_key(|l| l.body.iter().filter(|&&inside| inside).count());
        for l in 0..loops.len() {
            let header = loops[l].header;
            loops[l].parent = (l + 1..loops.len())
                .find(|&outer| loops[outer].body[header])
                .unwrap_or(NONE);
            for &b in &rpo {
                for &s in m.successors(b).iter() {
                    if loops[l].body[b] && !loops[l].body[s] && !loops[l].exits.contains(&s) {
                        loops[l].exits.push(s);
                    }
                }
            }
        }
        let innermost = (0..n)
            .map(|b| loops.iter().position(|l| l.body[b]).unwrap_or(NONE))
            .collect();
        let mut flow = Self {
            m,
            assumed,
            reducible,
            innermost,
            block: vec![NONE; m.insts.len()],
            users: vec![Vec::new(); m.insts.len()],
            conds: vec![Vec::new(); m.insts.len()],
            reads: Vec::new(),
            divergent: vec![false; m.insts.len()],
            join: vec![false; n],
            branched: vec![false; n],
            apart: vec![false; loops.len()],
            stored: vec![false; m.globals.len() + 1],
            work: Vec::new(),
            branches: Vec::new(),
            loops,
            rpo,
        };
        for &b in &flow.rpo {
            let blk = &m.blocks[b];
            for &i in blk.phis.iter().chain(&blk.body) {
                flow.block[i as usize] = b;
                let op = &m.insts[i as usize].op;
                for_each_operand(op, |v| {
                    if let V::Inst(read) = v {
                        flow.users[read as usize].push(i);
                    }
                });
                let view = matches!(op, Op::Call(f, _) if flow.rule(*f) == Rule::View);
                if view || matches!(op, Op::Load(_)) {
                    flow.reads.push(i);
                }
                flow.work.push(i);
            }
            if let Some(Term::CondBr(V::Inst(c), ..)) = blk.term {
                flow.conds[c as usize].push(b);
            }
        }
        flow
    }

    fn rule(&self, f: u32) -> Rule {
        rule(class(&self.m.funcs[f as usize].name))
    }

    /// Whether `v` is made in a loop that lanes leave apart and that block
    /// `at` is outside of.
    fn left_apart(&self, v: u32, at: usize) -> bool {
        let made = self.block[v as usize];
        let mut l = if made == NONE {
            NONE
        } else {
            self.innermost[made]
        };
        while l != NONE {
            if self.apart[l] && !self.loops[l].body[at] {
                return true;
            }
            l = self.loops[l].parent;
        }
        false
    }

    /// Whether the lanes that read `v` in block `at` read different values.
    fn seen(&self, v: V, at: usize) -> bool {
        let V::Inst(i) = v else { return false };
        self.divergent[i as usize] || self.left_apart(i, at)
    }

    /// The global `p` points into. A pointer is a global or an element of
    /// one: the module has no other.
    fn global(&self, p: V) -> Option<usize> {
        match p {
            V::Global(g) => Some(g as usize),
            V::Inst(i) => match &self.m.insts[i as usize].op {
                Op::Gep(_, base, _) => self.global(*base),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether the view behind `handle` can be stored to: unless its
    /// annotation says it is read-only (bit 12 of the properties: a UAV).
    fn writable(&self, handle: Option<&V>) -> bool {
        let properties = || {
            let V::Inst(h) = *handle? else { return None };
            let Op::Call(f, args) = &self.m.insts[h as usize].op else {
                return None;
            };
            if class(&self.m.funcs[*f as usize].name) != "annotateHandle" {
                return None;
            }
            let V::Const(p) = *args.get(2)? else {
                return None;
            };
            let Const::Aggregate(fields) = &self.m.consts[p as usize].1 else {
                return None;
            };
            self.m.int_value(V::Const(*fields.first()?))
        };
        properties().is_none_or(|p| p & 0x1000 != 0)
    }

    /// The memory `op` stores to: a global's number, or the views' (after
    /// the globals).
    fn memory_stored(&self, op: &Op) -> Option<usize> {
        match op {
            Op::Store(p, _) | Op::AtomicRmw(_, p, _) | Op::CmpXchg(p, ..) => self.global(*p),
            Op::Call(f, _) if stores_to_a_view(class(&self.m.funcs[*f as usize].name)) => {
                Some(self.m.globals.len())
            }
            _ => None,
        }
    }

    /// Whether a read through the uniform pointer `p` gives lanes
    /// different values.
    fn load(&self, p: V) -> bool {
        let Some(g) = self.global(p) else { return true };
        let global = &self.m.globals[g];
        // An initializer in the emitted module always denotes a constant
        // table. Mutable globals outside group-shared space are private.
        global.init.is_none() && (global.space != 3 || self.stored[g])
    }

    /// Whether the call of `f` in block `at` is divergent; `lane`: one of
    /// its operands is.
    fn call(&self, f: u32, args: &[V], at: usize, lane: bool) -> bool {
        match self.rule(f) {
            Rule::Source => true,
            Rule::Reduction => false,
            Rule::Operands | Rule::Constants => lane,
            Rule::Handle => lane || args.last().and_then(|&mark| self.m.int_value(mark)) != Some(0),
            Rule::LaneAt => args.iter().skip(1).all(|&v| self.seen(v, at)),
            Rule::View => {
                lane || !self.assumed.uniform_readonly_loads
                    || self.writable(args.get(1)) && self.stored[self.m.globals.len()]
            }
        }
    }

    fn visit(&mut self, i: u32) {
        let (at, op) = (self.block[i as usize], &self.m.insts[i as usize].op);
        let mut lane = false;
        for_each_operand(op, |v| lane |= self.seen(v, at));
        if lane
            && let Some(memory) = self.memory_stored(op)
            && !std::mem::replace(&mut self.stored[memory], true)
        {
            self.work.extend(&self.reads);
        }
        if self.divergent[i as usize] {
            return;
        }
        let divergent = match op {
            Op::Phi(incoming) => {
                lane || self.join[at] && incoming.iter().any(|x| x.0 != incoming[0].0)
            }
            Op::AtomicRmw(..) | Op::CmpXchg(..) => true,
            Op::Store(..) => false,
            Op::Load(p) => lane || self.load(*p),
            Op::Call(f, args) => self.call(*f, args, at, lane),
            _ => lane,
        };
        if !divergent {
            return;
        }
        self.divergent[i as usize] = true;
        self.work.extend(&self.users[i as usize]);
        self.branches.extend(&self.conds[i as usize]);
    }

    /// The branch that ends `b` is divergent: lanes part to its two sides.
    fn branch(&mut self, b: usize) {
        if std::mem::replace(&mut self.branched[b], true) {
            return;
        }
        let sides = self.m.successors(b);
        if sides[0] != sides[1] {
            self.part(&sides, b, self.innermost[b]);
        }
    }

    /// Lanes part to `seeds`: the two sides of the branch that ends `from`,
    /// or (`from` no block) the exits of a loop. Marks the blocks where
    /// they meet again within loop `l` (no loop: the function), and `l` as
    /// left apart when they do not all meet before leaving it.
    ///
    /// Each seed is a label; a block takes the label of the blocks before
    /// it, and is a join, with a label of its own, where two labels meet.
    /// One pass in reverse postorder: a back edge inside `l` brings its
    /// header's own label, and what goes round `l` stops at its header.
    fn part(&mut self, seeds: &[usize], from: usize, l: usize) {
        let n = self.m.blocks.len();
        let header = if l == NONE {
            NONE
        } else {
            self.loops[l].header
        };
        let mut label = vec![NONE; n];
        let mut met = vec![false; n];
        for &s in seeds {
            label[s] = s;
        }
        for &b in &self.rpo {
            let inside = l == NONE || self.loops[l].body[b];
            if label[b] == NONE || b == from || b == header || !inside {
                continue;
            }
            for &s in self.m.successors(b).iter() {
                if label[s] == NONE {
                    label[s] = label[b];
                } else if label[s] != label[b] && !std::mem::replace(&mut met[s], true) {
                    label[s] = s;
                }
            }
        }
        for b in (0..n).filter(|&b| met[b]) {
            if !std::mem::replace(&mut self.join[b], true) {
                self.work.extend(&self.m.blocks[b].phis);
            }
        }
        if l == NONE {
            return;
        }
        // Lanes that reach an exit are not those that go round.
        let exits = &self.loops[l].exits;
        if exits
            .iter()
            .any(|&e| label[e] != NONE && label[e] != label[header])
        {
            self.leave(l);
        }
    }

    /// Lanes leave loop `l` apart: what is made in it is read per lane
    /// outside it, and its exits are where lanes part.
    fn leave(&mut self, l: usize) {
        if std::mem::replace(&mut self.apart[l], true) {
            return;
        }
        let body = &self.loops[l].body;
        for i in (0..self.block.len()).filter(|&i| self.block[i] != NONE && body[self.block[i]]) {
            let outside = |u: &&u32| !body[self.block[**u as usize]];
            self.work.extend(self.users[i].iter().filter(outside));
            self.branches
                .extend(self.conds[i].iter().filter(|&&b| !body[b]));
        }
        let exits = self.loops[l].exits.clone();
        self.part(&exits, NONE, self.loops[l].parent);
    }

    fn run(&mut self) {
        if !self.reducible {
            for i in 0..self.block.len() {
                self.divergent[i] = self.block[i] != NONE;
            }
            for &b in &self.rpo {
                self.branched[b] = true;
            }
            return;
        }
        loop {
            if let Some(b) = self.branches.pop() {
                self.branch(b);
            } else if let Some(i) = self.work.pop() {
                self.visit(i);
            } else {
                return;
            }
        }
    }

    /// The counts, of the phis in `written` and of every other instruction.
    fn found(&self, written: &[bool]) -> Found {
        let mut found = Found {
            per_lane: self.divergent.clone(),
            ..Found::default()
        };
        for &b in &self.rpo {
            let blk = &self.m.blocks[b];
            if let Some(Term::CondBr(..)) = blk.term {
                *if self.branched[b] {
                    &mut found.branches.divergent
                } else {
                    &mut found.branches.uniform
                } += 1;
            }
            for &i in blk
                .phis
                .iter()
                .filter(|&&i| written[i as usize])
                .chain(&blk.body)
            {
                let later = |at: usize| self.left_apart(i, at);
                let read = |u: &u32| written[*u as usize] && later(self.block[*u as usize]);
                found.per_lane[i as usize] |= self.users[i as usize].iter().any(read)
                    || self.conds[i as usize].iter().any(|&at| later(at));
                let reads = |v: V| self.seen(v, b);
                match &self.m.insts[i as usize].op {
                    Op::Phi(incoming) => {
                        let made = |v: V| matches!(v, V::Inst(v) if self.divergent[v as usize]);
                        *if incoming.iter().any(|x| made(x.0)) {
                            &mut found.phis.data
                        } else if self.divergent[i as usize] && !incoming.iter().any(|x| reads(x.0))
                        {
                            &mut found.phis.sync
                        } else if found.per_lane[i as usize] {
                            &mut found.phis.temporal
                        } else {
                            &mut found.phis.uniform
                        } += 1;
                    }
                    Op::Call(f, args) if matches!(self.rule(*f), Rule::Constants | Rule::View) => {
                        *if args.iter().any(|&v| reads(v)) {
                            &mut found.loads.divergent
                        } else {
                            &mut found.loads.uniform
                        } += 1;
                    }
                    _ => {}
                }
            }
        }
        found
    }
}

impl Module {
    /// What a compiler can prove uniform of the module under `assumed`
    /// (the module's doc has the rules); `written` as [`Module::live`]
    /// gives it.
    pub(super) fn divergence(&self, assumed: Assumptions, written: &[bool]) -> Found {
        if self.blocks.is_empty() {
            return Found::default();
        }
        let mut flow = Flow::new(self, assumed);
        flow.run();
        flow.found(written)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Attr, Bin, Rmw, Ty, pred};
    use super::*;

    /// A call of `dx.op.<name>` with `args` (the first its opcode).
    fn op(m: &mut Module, block: usize, name: &str, ret: Ty, args: &[V]) -> V {
        let params = args.iter().map(|&a| m.type_of(a)).collect();
        let ty = m.func_ty(ret, params);
        let f = m.function(&format!("dx.op.{name}"), ty, Some(Attr::ReadNone), false);
        m.call(block, f, args.to_vec())
    }

    /// A value each lane has its own of: its thread id.
    fn lane(m: &mut Module, block: usize) -> V {
        let (i32t, opcode) = (m.int(32), m.i32(93));
        op(m, block, "threadId.i32", i32t, &[opcode])
    }

    /// A value no constant, the same in every lane: the wave's lane count.
    fn same(m: &mut Module, block: usize) -> V {
        let (i32t, opcode) = (m.int(32), m.i32(112));
        op(m, block, "waveGetLaneCount", i32t, &[opcode])
    }

    /// Whether `v` is not zero.
    fn set(m: &mut Module, block: usize, v: V) -> V {
        let zero = m.i32(0);
        m.cmp(block, pred::NE, v, zero)
    }

    fn read(m: &mut Module, block: usize, v: V) {
        let (void, opcode) = (m.void(), m.i32(5));
        op(m, block, "storeOutput.i32", void, &[opcode, v]);
    }

    /// A phi of `incoming` in `block`, read there.
    fn phi(m: &mut Module, block: usize, incoming: &[(V, usize)]) -> V {
        let i32t = m.int(32);
        let p = m.phi(block, i32t);
        m.set_phi(p, incoming.to_vec());
        read(m, block, p);
        p
    }

    /// `from: br c, a, b`, both to a join: the three new blocks.
    fn diamond(m: &mut Module, from: usize, c: V) -> [usize; 3] {
        let [a, b, join] = [0; 3].map(|_| m.new_block());
        m.terminate(from, Term::CondBr(c, a, b));
        m.terminate(a, Term::Br(join));
        m.terminate(b, Term::Br(join));
        [a, b, join]
    }

    /// `from -> head; head: i = phi [0, from], [j, head]; j = i + 1;
    /// br j < n, head, exit`: `i`, `j`, the head and the exit.
    fn counted(m: &mut Module, from: usize, n: V) -> (V, V, usize, usize) {
        let (head, exit) = (m.new_block(), m.new_block());
        let (i32t, zero, one) = (m.int(32), m.i32(0), m.i32(1));
        m.terminate(from, Term::Br(head));
        let i = m.phi(head, i32t);
        let j = m.bin(head, Bin::Add, i, one);
        let c = m.cmp(head, pred::IULT, j, n);
        m.set_phi(i, vec![(zero, from), (j, head)]);
        m.terminate(head, Term::CondBr(c, head, exit));
        (i, j, head, exit)
    }

    /// The handle of view 0 of `class` (0 a read-only view, 1 a writable
    /// one, 2 a constant buffer), annotated with `properties`.
    fn handle(m: &mut Module, block: usize, class: u8, properties: u32, marked: bool) -> V {
        let (i32t, i8t) = (m.int(32), m.int(8));
        let handle = m.named_struct("dx.types.Handle", vec![i8t]);
        let bind = m.named_struct("dx.types.ResBind", vec![i32t, i32t, i32t, i8t]);
        let props = m.named_struct("dx.types.ResourceProperties", vec![i32t, i32t]);
        let (zero, class, mark) = (m.i32(0), m.i8(class), m.bool(marked));
        let bind = m.aggregate(bind, &[zero, zero, zero, class]);
        let (make, annotate) = (m.i32(217), m.i32(216));
        let h = op(
            m,
            block,
            "createHandleFromBinding",
            handle,
            &[make, bind, zero, mark],
        );
        let properties = m.i32(properties);
        let props = m.aggregate(props, &[properties, zero]);
        op(m, block, "annotateHandle", handle, &[annotate, h, props])
    }

    fn buffer_load(m: &mut Module, block: usize, handle: V, at: V) -> V {
        let (i32t, opcode) = (m.int(32), m.i32(139));
        op(m, block, "rawBufferLoad.i32", i32t, &[opcode, handle, at])
    }

    fn found(m: &Module, assumed: Assumptions) -> Found {
        m.divergence(assumed, &m.live())
    }

    fn per_lane(m: &Module, values: &[V]) -> Vec<bool> {
        let found = found(m, Assumptions::default());
        let of = |v: &V| matches!(*v, V::Inst(i) if found.per_lane[i as usize]);
        values.iter().map(of).collect()
    }

    const SRV: u32 = 11;
    const UAV: u32 = 11 | 0x1000;

    #[test]
    fn a_uniform_branch_joins_uniform_values() {
        let mut m = Module::default();
        let entry = m.new_block();
        let u = same(&mut m, entry);
        let c = set(&mut m, entry, u);
        let [a, b, join] = diamond(&mut m, entry, c);
        let (one, two) = (m.i32(1), m.i32(2));
        let p = phi(&mut m, join, &[(one, a), (two, b)]);
        m.terminate(join, Term::Ret);
        assert_eq!(per_lane(&m, &[u, c, p]), [false; 3]);
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 1,
                divergent: 0
            }
        );
        assert_eq!(
            found.phis,
            Phis {
                uniform: 1,
                ..Phis::default()
            }
        );
    }

    /// The scalar parked in a vector register: two constants joined after
    /// a branch each lane takes its own way.
    #[test]
    fn a_divergent_branch_makes_its_join_divergent() {
        let mut m = Module::default();
        let entry = m.new_block();
        let t = lane(&mut m, entry);
        let c = set(&mut m, entry, t);
        let [a, b, join] = diamond(&mut m, entry, c);
        let (one, two) = (m.i32(1), m.i32(2));
        let p = phi(&mut m, join, &[(one, a), (two, b)]);
        let alike = phi(&mut m, join, &[(one, a), (one, b)]);
        let data = phi(&mut m, join, &[(t, a), (one, b)]);
        m.terminate(join, Term::Ret);
        assert_eq!(
            per_lane(&m, &[t, c, p, alike, data]),
            [true, true, true, false, true]
        );
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 0,
                divergent: 1
            }
        );
        assert_eq!(
            found.phis,
            Phis {
                uniform: 1,
                data: 1,
                temporal: 0,
                sync: 1
            }
        );
    }

    #[test]
    fn a_loop_every_lane_leaves_at_once_keeps_its_values_uniform() {
        let mut m = Module::default();
        let entry = m.new_block();
        let n = same(&mut m, entry);
        let (i, j, head, exit) = counted(&mut m, entry, n);
        let after = phi(&mut m, exit, &[(j, head)]);
        m.terminate(exit, Term::Ret);
        assert_eq!(per_lane(&m, &[i, j, after]), [false; 3]);
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 1,
                divergent: 0
            }
        );
        assert_eq!(
            found.phis,
            Phis {
                uniform: 2,
                ..Phis::default()
            }
        );
    }

    /// Temporal divergence: the count is one number for the lanes still in
    /// the loop, and each lane's own once it has left.
    #[test]
    fn a_loop_lanes_leave_apart_gives_each_its_own_value_after_it() {
        let mut m = Module::default();
        let entry = m.new_block();
        let before = same(&mut m, entry);
        let n = lane(&mut m, entry);
        let (i, j, head, exit) = counted(&mut m, entry, n);
        let after = phi(&mut m, exit, &[(j, head)]);
        let one = m.i32(1);
        let sum = m.bin(exit, Bin::Add, j, one);
        let kept = m.bin(exit, Bin::Add, before, one);
        // `j` is uniform in the loop and held per lane for what reads it after.
        assert_eq!(
            per_lane(&m, &[i, j, after, sum, kept]),
            [false, true, true, true, false]
        );
        let phis = found(&m, Assumptions::default()).phis;
        assert_eq!(
            phis,
            Phis {
                uniform: 1,
                data: 0,
                sync: 0,
                temporal: 1
            }
        );
        // So is the loop's own phi once something after the loop reads it.
        read(&mut m, exit, i);
        m.terminate(exit, Term::Ret);
        assert_eq!(per_lane(&m, &[i]), [true]);
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 0,
                divergent: 1
            }
        );
        assert_eq!(
            found.phis,
            Phis {
                uniform: 0,
                data: 0,
                sync: 0,
                temporal: 2
            }
        );
    }

    /// Lanes that left a loop by different exits meet as the lanes of a
    /// branch do, also where the exit they take is decided by a uniform
    /// condition only some lanes get to: `head: br own, side, latch;
    /// side: br all, out, latch; latch: br all, head, end; out -> end`.
    #[test]
    fn the_exits_of_a_loop_left_apart_are_where_lanes_part() {
        let mut m = Module::default();
        let [entry, head, side, latch, out, end] = [0; 6].map(|_| m.new_block());
        let t = lane(&mut m, entry);
        let u = same(&mut m, entry);
        let (own, all) = (set(&mut m, entry, t), set(&mut m, entry, u));
        m.terminate(entry, Term::Br(head));
        m.terminate(head, Term::CondBr(own, side, latch));
        m.terminate(side, Term::CondBr(all, out, latch));
        m.terminate(latch, Term::CondBr(all, head, end));
        m.terminate(out, Term::Br(end));
        let (one, two) = (m.i32(1), m.i32(2));
        let p = phi(&mut m, end, &[(one, out), (two, latch)]);
        m.terminate(end, Term::Ret);
        assert_eq!(per_lane(&m, &[p]), [true]);
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 2,
                divergent: 1
            }
        );
        assert_eq!(
            found.phis,
            Phis {
                sync: 1,
                ..Phis::default()
            }
        );
    }

    #[test]
    fn a_wave_reduction_is_a_uniform_condition() {
        let mut m = Module::default();
        let entry = m.new_block();
        let t = lane(&mut m, entry);
        let c = set(&mut m, entry, t);
        let (i1, opcode) = (m.int(1), m.i32(113));
        let any = op(&mut m, entry, "waveAnyTrue", i1, &[opcode, c]);
        let (i32t, at, zero) = (m.int(32), m.i32(117), m.i32(0));
        let of_one = op(&mut m, entry, "waveReadLaneAt.i32", i32t, &[at, t, zero]);
        let of_each = op(&mut m, entry, "waveReadLaneAt.i32", i32t, &[at, t, t]);
        let [a, b, join] = diamond(&mut m, entry, any);
        let (one, two) = (m.i32(1), m.i32(2));
        let p = phi(&mut m, join, &[(one, a), (two, b)]);
        m.terminate(join, Term::Ret);
        assert_eq!(
            per_lane(&m, &[c, any, p, of_one, of_each]),
            [true, false, false, false, true]
        );
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 1,
                divergent: 0
            }
        );
    }

    #[test]
    fn a_read_only_load_follows_its_address_and_the_assumption() {
        let mut m = Module::default();
        let entry = m.new_block();
        let t = lane(&mut m, entry);
        let (zero, opcode) = (m.i32(0), m.i32(59));
        let srv = handle(&mut m, entry, 0, SRV, false);
        let marked = handle(&mut m, entry, 0, SRV, true);
        let constants = handle(&mut m, entry, 2, 13, false);
        let i32t = m.int(32);
        let values = [
            buffer_load(&mut m, entry, srv, zero),
            buffer_load(&mut m, entry, srv, t),
            buffer_load(&mut m, entry, marked, zero),
            op(
                &mut m,
                entry,
                "cbufferLoadLegacy.i32",
                i32t,
                &[opcode, constants, zero],
            ),
        ];
        m.terminate(entry, Term::Ret);
        assert_eq!(per_lane(&m, &values), [false, true, true, false]);
        let strict = found(
            &m,
            Assumptions {
                uniform_readonly_loads: false,
            },
        );
        let of = |v: &V| matches!(*v, V::Inst(i) if strict.per_lane[i as usize]);
        assert_eq!(
            values.iter().map(of).collect::<Vec<_>>(),
            [true, true, true, false]
        );
        // By the address alone, whatever is assumed of the result.
        assert_eq!(
            strict.loads,
            Split {
                uniform: 2,
                divergent: 2
            }
        );
    }

    /// A writable view read at a uniform address, the module storing to a
    /// view at `at`.
    fn stored_and_read(at: fn(&mut Module, usize) -> V) -> Vec<bool> {
        let mut m = Module::default();
        let entry = m.new_block();
        let (zero, opcode, void) = (m.i32(0), m.i32(140), m.void());
        let uav = handle(&mut m, entry, 1, UAV, false);
        let read = buffer_load(&mut m, entry, uav, zero);
        let at = at(&mut m, entry);
        op(
            &mut m,
            entry,
            "rawBufferStore.i32",
            void,
            &[opcode, uav, at, zero],
        );
        m.terminate(entry, Term::Ret);
        per_lane(&m, &[read])
    }

    #[test]
    fn a_writable_view_is_uniform_until_a_lane_stores_at_its_own_place() {
        assert_eq!(stored_and_read(|m, _| m.i32(4)), [false]);
        assert_eq!(stored_and_read(same), [false]);
        assert_eq!(stored_and_read(lane), [true]);
    }

    #[test]
    fn memory_of_the_module_is_read_by_its_kind() {
        let mut m = Module::default();
        let entry = m.new_block();
        let t = lane(&mut m, entry);
        let (i32t, zero, one) = (m.int(32), m.i32(0), m.i32(1));
        let pair = m.array(2, i32t);
        let init = m.aggregate(pair, &[zero, one]);
        let table = m.constant_global("table", init);
        let own = m.global("own", i32t, 0);
        let (shared, written) = (m.global("shared", pair, 3), m.global("written", pair, 3));
        let element = |m: &mut Module, of: V, index: V| {
            let p = m.element(entry, of, index);
            m.load(entry, p)
        };
        let to = m.element(entry, written, t);
        m.store(entry, to, one);
        let counter = m.element(entry, shared, zero);
        let values = [
            element(&mut m, table, zero),
            element(&mut m, table, t),
            m.load(entry, own),
            element(&mut m, shared, zero),
            element(&mut m, written, zero),
            m.atomic(entry, Rmw::Add, counter, one),
        ];
        m.terminate(entry, Term::Ret);
        assert_eq!(
            per_lane(&m, &values),
            [false, true, true, false, true, true]
        );
    }

    /// A divergent branch inside a uniform one and a uniform one inside a
    /// divergent one: each join by the branch whose sides it joins.
    #[test]
    fn nested_branches_join_by_their_own_condition() {
        let nest = |outer: fn(&mut Module, usize) -> V, inner: fn(&mut Module, usize) -> V| {
            let mut m = Module::default();
            let entry = m.new_block();
            let (outer, inner) = (outer(&mut m, entry), inner(&mut m, entry));
            let (outer, inner) = (set(&mut m, entry, outer), set(&mut m, entry, inner));
            let [a, b, end] = diamond(&mut m, entry, outer);
            let [x, y, join] = diamond(&mut m, a, inner);
            m.terminate(join, Term::Br(end));
            let k = [1, 2, 3, 4].map(|k| m.i32(k));
            let within = phi(&mut m, join, &[(k[0], x), (k[1], y)]);
            let around = phi(&mut m, end, &[(k[2], join), (k[3], b)]);
            m.terminate(end, Term::Ret);
            per_lane(&m, &[within, around])
        };
        assert_eq!(nest(same, lane), [true, false]);
        assert_eq!(nest(lane, same), [false, true]);
    }

    /// Lanes meet at a block that is not where every path from the branch
    /// comes together: `entry: br own, x, y; x: br all, join, end;
    /// y -> join -> end`.
    #[test]
    fn a_join_before_the_end_of_the_region_is_found() {
        let mut m = Module::default();
        let [entry, x, y, join, end] = [0; 5].map(|_| m.new_block());
        let (t, u) = (lane(&mut m, entry), same(&mut m, entry));
        let (own, all) = (set(&mut m, entry, t), set(&mut m, entry, u));
        m.terminate(entry, Term::CondBr(own, x, y));
        m.terminate(x, Term::CondBr(all, join, end));
        m.terminate(y, Term::Br(join));
        m.terminate(join, Term::Br(end));
        let k = [1, 2, 3, 4].map(|k| m.i32(k));
        let first = phi(&mut m, join, &[(k[0], x), (k[1], y)]);
        let last = phi(&mut m, end, &[(k[2], x), (k[3], join)]);
        m.terminate(end, Term::Ret);
        assert_eq!(per_lane(&m, &[first, last]), [true, true]);
    }

    /// A loop lanes leave apart inside a loop they leave together: what the
    /// inner one makes is per lane in the outer one, whose own count stays
    /// uniform after it.
    #[test]
    fn a_loop_left_apart_inside_a_uniform_loop() {
        let mut m = Module::default();
        let [entry, outer, latch, exit] = [0; 4].map(|_| m.new_block());
        let (t, n) = (lane(&mut m, entry), same(&mut m, entry));
        let (i32t, zero, one) = (m.int(32), m.i32(0), m.i32(1));
        m.terminate(entry, Term::Br(outer));
        let rounds = m.phi(outer, i32t);
        let (i, j, _, inner_exit) = counted(&mut m, outer, t);
        m.terminate(inner_exit, Term::Br(latch));
        let sum = m.bin(latch, Bin::Add, j, rounds);
        let next = m.bin(latch, Bin::Add, rounds, one);
        let c = m.cmp(latch, pred::IULT, next, n);
        m.set_phi(rounds, vec![(zero, entry), (next, latch)]);
        m.terminate(latch, Term::CondBr(c, outer, exit));
        let after = phi(&mut m, exit, &[(next, latch)]);
        m.terminate(exit, Term::Ret);
        assert_eq!(
            per_lane(&m, &[i, j, sum, rounds, next, after]),
            [false, true, true, false, false, false]
        );
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 1,
                divergent: 1
            }
        );
    }

    /// A cycle entered at two places is not analysed: everything of the
    /// module counts as divergent, though every lane computes the same.
    #[test]
    fn an_irreducible_graph_is_all_divergent() {
        let mut m = Module::default();
        let [entry, a, b, exit] = [0; 4].map(|_| m.new_block());
        let u = same(&mut m, entry);
        let c = set(&mut m, entry, u);
        m.terminate(entry, Term::CondBr(c, a, b));
        m.terminate(a, Term::CondBr(c, b, exit));
        m.terminate(b, Term::CondBr(c, a, exit));
        let (one, two) = (m.i32(1), m.i32(2));
        let p = phi(&mut m, exit, &[(one, a), (two, b)]);
        m.terminate(exit, Term::Ret);
        assert_eq!(per_lane(&m, &[u, c, p]), [true; 3]);
        let found = found(&m, Assumptions::default());
        assert_eq!(
            found.branches,
            Split {
                uniform: 0,
                divergent: 3
            }
        );
    }
}
