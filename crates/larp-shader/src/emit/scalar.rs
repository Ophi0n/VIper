//! The console's register classes, and what of them can be proven again.
//!
//! The console compiler put every value where its class says: an SGPR dword is one number
//! for the wave, a VGPR dword one per lane. The lowering makes every register dword a value
//! of the invocation (`lower.rs`), so the class is not in what the driver's compiler reads.
//!
//! [`classes`] proves, from the program alone, which values are one number for every
//! invocation of a draw or dispatch ("uniform"): a stronger fact than the console's class,
//! and one that does not depend on how the host forms its waves. The rules, each
//! conservative (what no rule covers is not uniform):
//!
//! 1. **Inputs.** A dword of a root parameter in a user SGPR ([`Resources::params`]) is
//!    uniform. No other input is (thread and group ids, system values, EXEC).
//! 2. **Scalar instructions** (SOP1, SOP2, SOPC, SOPK). What one writes is uniform when every
//!    register it reads holds a uniform value. Not `s_getreg_b32` (hardware state), not an
//!    instruction with a special source (VCCZ, EXECZ, LDS_DIRECT), not one that writes EXEC.
//! 3. **Lane masks** ([`Structured::masks`], [`Structured::highs`]) are never uniform, so
//!    nothing that reads one as a number is. Those tables hold the masks that derive from
//!    EXEC or a compare; a plain number is a mask too where a vector instruction takes it as
//!    one (`v_cndmask_b32`, `v_div_fmas_*`, the carry in of `v_*_co_ci_u32`), so what such an
//!    instruction writes is never uniform ([`takes_mask`]).
//! 4. **Scalar loads** (`s_load_dword*`, `s_buffer_load_dword*`). Uniform when every register
//!    read (address, offset, descriptor) holds a uniform value and the bytes cannot change
//!    while the program runs: the program's own table ([`CODE`]); a descriptor table or heap
//!    (root types `Table`, `ResourceHeap`, `SamplerHeap`), which no shader writes; a buffer
//!    through a descriptor, or at a root descriptor's address, only in a program that holds
//!    no buffer store and no atomic ([`stores`]). As `bitcode::opt`'s `FIXED` takes it, a
//!    texture store changes no buffer. Title memory by address ([`MEMORY`]) never: the
//!    translation reads it through the host's page directory, whose entries the host fills
//!    and empties while lists that read them run (`larp-gpu` `memory.rs` `fill`, `empty`),
//!    so two lanes at one address can read the page's copy and the null view.
//! 5. **Vector instructions** (VALU without DPP that write VGPRs only, and
//!    `buffer_load_*`). Uniform when unguarded ([`Structured::guards`]: every lane that
//!    arrives writes), every operand holds a uniform value (the EXEC it runs under aside;
//!    EXEC named as a source is the wave's ballot, never uniform), and for a load the
//!    program holds no store (rule 4). Not the cross-lane ones (`v_writelane_b32`,
//!    `v_readlane_b32`, `v_mbcnt_*`, the M0-relative moves). `v_readfirstlane_b32` of a
//!    uniform value is uniform, guarded or not: every lane holds the number it reads. An
//!    accumulator (`v_fmac_f32`, `v_mac_*`, `v_dot*c`) and a write of part of a register (a
//!    16-bit result, SDWA's preserve, a `_d16` load) also read the register's old value
//!    (`sites::reads_of`, as the lowering reads it).
//! 6. **Joins.** A phi is uniform when every value it joins is, no edge into its block is a
//!    back edge (loop-carried values never count, though a loop the whole dispatch leaves
//!    together would keep them), and its block is not one where lanes that went different
//!    ways meet (rule 7).
//! 7. **Lane-varying control.** A branch is uniform when its condition is made of SCC
//!    values proven uniform alone and the wave does not take it together
//!    ([`Structured::wide`], a ballot). For every other branch, the blocks reachable from it
//!    before one of its post-dominators, and the blocks those lead into, are *split*: the
//!    lanes there came different ways (the sync dependence of LLVM's divergence analysis,
//!    over-approximated). A lane that leaves a loop early is a lane that took such a
//!    branch. If some block reaches no end, every block is split.
//! 8. **Branches left out** ([`crate::ir::left`]). A wave with no lane left walks the
//!    region with its loads giving zero (`lower.rs` `gone`): nothing written in the region
//!    is uniform, and every block behind the branch is split.
//! 9. A program with an indirect exit: nothing is proven.
//! 10. **The translator's own instructions** ([`super::sites::Synthetic`]) write what a host
//!     ray query gives each lane: nothing they write is uniform.
//!
//! The proof is a fixpoint from below: with no value proven every branch is lane-varying;
//! each round can only prove more branches uniform, and so more values.

use std::collections::{HashMap, HashSet};

use crate::gfx10::{Fields, Operand};
use crate::ir::{EXEC, Inst, Program, Reg, Value};
use crate::native::{RootParam, RootType};
use crate::resource::{CODE, MEMORY, Resources, Site, Source};
use crate::structure::{Atom, LaneExit, Structured};

/// What [`classes`] proves of a program.
#[derive(Debug, Default)]
pub(crate) struct Classes {
    /// The values that are one number for every invocation of a draw or dispatch.
    pub uniform: HashSet<Value>,
    /// Per block: lanes that went different ways may meet here (rules 7 and 8).
    pub split: Vec<bool>,
    /// Per block: its closing branch is proven uniform (rule 7).
    pub uniform_branch: Vec<bool>,
}

/// One program's console register classes against what the translation keeps
/// ([`super::scalar_class`]). Values are SSA values of the IR: register dwords as written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScalarClass {
    /// Values of scalar class: SGPR dwords and SCC, lane masks and EXEC aside. The emitter
    /// makes each of them once per invocation.
    pub scalar_values: u32,
    /// Of them: proven the same in every invocation.
    pub scalar_uniform: u32,
    /// Joins (phis) of scalar class.
    pub scalar_joins: u32,
    /// Of them: where lanes that went different ways meet. One number for the wave on the
    /// console, each lane's own in the translation.
    pub scalar_joins_split: u32,
    /// Values of scalar class written where only some lanes of the wave run (in the region
    /// of a branch each lane takes alone, a loop lanes leave one by one included) and read,
    /// themselves or through joins, by an instruction outside that region: the console's
    /// lanes all read what the wave wrote last, the translation's each what their own way
    /// wrote ([`escapes`]). Such a program is not translated exactly.
    pub scalar_escapes: u32,
    /// Scalar loads (`s_load_dword*`, `s_buffer_load_dword*`).
    pub scalar_loads: u32,
    /// Of them: proven uniform (uniform address, bytes that cannot change).
    pub scalar_loads_uniform: u32,
    /// Of them: `s_buffer_load_dword*` through a descriptor loaded from a table or heap,
    /// which the emitter reads through a view-heap handle.
    pub scalar_loads_heap: u32,
    /// Scalar loads of title memory by address ([`MEMORY`]), which the emitter reads
    /// through a handle marked non-uniform.
    pub memory_loads: u32,
    /// Of them: at an address proven uniform, whatever is proven of the bytes (what
    /// `LARP_SCALAR_MEMORY` reads through a uniform handle).
    pub memory_loads_uniform: u32,
    /// Values of vector class (VGPR dwords).
    pub vector_values: u32,
    /// Of them: proven the same in every invocation.
    pub vector_uniform: u32,
    /// Branches on a scalar test (the console's class says the wave goes one way).
    pub scalar_branches: u32,
    /// Of them: proven uniform.
    pub scalar_branches_uniform: u32,
    /// Branches on a wave-wide test of a lane mask, which each lane takes by its own bit.
    pub lane_branches: u32,
}

/// Whether the program stores to a buffer or to memory by address, or holds an atomic:
/// then what a load reads there may change while it runs.
fn stores(p: &Program) -> bool {
    p.blocks.iter().flat_map(|b| &b.insts).any(|i| {
        let name = i.name();
        (name.contains("_store_") || name.contains("_atomic_")) && !name.starts_with("ds_") && !name.starts_with("image_")
    })
}

pub(super) fn is_exec(reg: Reg) -> bool {
    matches!(reg, Reg::S(c) if c == EXEC || c == EXEC + 1)
}

/// An operand that is neither a register nor a number: VCCZ, EXECZ, LDS_DIRECT (SCC, 253, is
/// a register of the IR), an interpolation attribute.
pub(super) fn special(op: &Operand) -> bool {
    matches!(op, Operand::Const(251 | 252 | 254) | Operand::Attr { .. })
}

/// EXEC named as an operand: data (the wave's ballot), where a vector instruction's own
/// read of EXEC is only the mask it runs under.
pub(super) fn names_exec(op: &Operand) -> bool {
    matches!(*op, Operand::Scalar { code, .. } if code == EXEC || code == EXEC + 1)
}

/// Whether the vector instruction `name` takes a scalar operand as a lane mask (a pick, a
/// carry in): each lane reads its own bit of it, whatever made the number
/// ([`Structured::masks`] holds only the masks that derive from EXEC or a compare).
pub(super) fn takes_mask(name: &str) -> bool {
    name == "v_cndmask_b32" || name.starts_with("v_div_fmas") || name.contains("_ci_")
}

/// The successors of each block as a lane goes; `None` with an indirect exit.
pub(super) fn successors(st: &Structured) -> Option<Vec<Vec<usize>>> {
    st.exits
        .iter()
        .map(|e| match *e {
            LaneExit::Jump(t) => Some(vec![t]),
            LaneExit::Branch { taken, not_taken, .. } => Some(vec![taken, not_taken]),
            LaneExit::End => Some(Vec::new()),
            LaneExit::Indirect => None,
        })
        .collect()
}

/// Per block, its post-dominators (itself among them); `None` if some block reaches no end.
pub(super) fn post_dominators(succ: &[Vec<usize>]) -> Option<Vec<Vec<bool>>> {
    let n = succ.len();
    let mut pdom: Vec<Vec<bool>> = (0..n)
        .map(|b| if succ[b].is_empty() { (0..n).map(|x| x == b).collect() } else { vec![true; n] })
        .collect();
    let mut changed = true;
    while changed {
        changed = false;
        for b in (0..n).rev().filter(|&b| !succ[b].is_empty()) {
            let mut v: Vec<bool> = (0..n).map(|x| x == b || succ[b].iter().all(|&t| pdom[t][x])).collect();
            v[b] = true;
            if v != pdom[b] {
                pdom[b] = v;
                changed = true;
            }
        }
    }
    // A block that reaches no end keeps every block: its set says nothing.
    let ends = |b: usize| (0..n).any(|e| succ[e].is_empty() && pdom[b][e]);
    (0..n).all(|b| succ[b].is_empty() || ends(b)).then_some(pdom)
}

/// The blocks reachable from `from`'s successors without passing `stop`.
pub(super) fn reach(succ: &[Vec<usize>], from: usize, stop: impl Fn(usize) -> bool) -> Vec<bool> {
    let mut seen = vec![false; succ.len()];
    let mut stack = succ[from].clone();
    while let Some(b) = stack.pop() {
        if seen[b] || stop(b) {
            continue;
        }
        seen[b] = true;
        stack.extend(succ[b].iter().copied());
    }
    seen
}

/// Rule 7 and 8: the blocks where lanes that went different ways may meet, given the
/// branches proven uniform.
fn split(succ: &[Vec<usize>], pdom: Option<&[Vec<bool>]>, uniform_branch: &[bool], left: &[crate::ir::Left]) -> Vec<bool> {
    let n = succ.len();
    let Some(pdom) = pdom else { return vec![true; n] };
    let mut region = vec![false; n];
    for d in (0..n).filter(|&d| succ[d].len() == 2 && succ[d][0] != succ[d][1] && !uniform_branch[d]) {
        let inside = reach(succ, d, |b| pdom[d][b]);
        (0..n).filter(|&b| inside[b]).for_each(|b| region[b] = true);
    }
    for l in left {
        let behind = reach(succ, l.block, |_| false);
        (0..n).filter(|&b| behind[b]).for_each(|b| region[b] = true);
    }
    let mut out = region.clone();
    for b in (0..n).filter(|&b| region[b]) {
        succ[b].iter().for_each(|&t| out[t] = true);
    }
    out
}

/// What the program proves of its values (the module's rules).
pub(crate) fn classes(p: &Program, st: &Structured, res: &Resources, layout: &[RootParam]) -> Classes {
    let n = p.blocks.len();
    let nothing = || Classes { uniform: HashSet::new(), split: vec![true; n], uniform_branch: vec![false; n] };
    let Some(succ) = successors(st) else { return nothing() };
    let pdom = post_dominators(&succ);
    let left = crate::ir::left(p);
    let mut inert = vec![false; n];
    for l in &left {
        (0..n).filter(|&b| l.region[b]).for_each(|b| inert[b] = true);
    }
    let order = crate::ir::reverse_postorder(&p.blocks);
    let mut rpo = vec![usize::MAX; n];
    for (k, &b) in order.iter().enumerate() {
        rpo[b] = k;
    }
    let facts = Facts::new(p, st, res, layout);
    let root = |param: usize| {
        matches!(
            layout.get(param).map(|r| r.root),
            Some(RootType::Constants | RootType::Descriptor | RootType::Table | RootType::ResourceHeap | RootType::SamplerHeap)
        )
    };
    let inputs: HashSet<Value> = res.params.iter().filter(|x| root(x.1)).map(|x| x.0).collect();
    let mut out = Classes { uniform: inputs.clone(), split: vec![true; n], uniform_branch: vec![false; n] };
    loop {
        out.split = split(&succ, pdom.as_deref(), &out.uniform_branch, &left);
        let mut uniform = inputs.clone();
        for &b in &order {
            let block = &p.blocks[b];
            let forward = block.preds.iter().all(|&q| rpo[q] < rpo[b]);
            for phi in &block.phis {
                if forward && !out.split[b] && !inert[b] && !facts.mask(phi.value) && !is_exec(phi.reg)
                    && phi.args.iter().all(|a| uniform.contains(a))
                {
                    uniform.insert(phi.value);
                }
            }
            for (i, inst) in block.insts.iter().enumerate() {
                if !inert[b] && facts.pure(&uniform, (b, i), inst) {
                    uniform.extend(inst.writes.iter().map(|w| w.1));
                }
            }
        }
        let branches: Vec<bool> = (0..n).map(|b| facts.uniform_branch(&uniform, b)).collect();
        let done = uniform.len() == out.uniform.len() && branches == out.uniform_branch;
        out.uniform = uniform;
        out.uniform_branch = branches;
        if done {
            return out;
        }
    }
}

pub(super) struct Facts<'a> {
    p: &'a Program,
    st: &'a Structured,
    stores: bool,
    scalar: HashMap<Site, crate::resource::Address>,
    layout: &'a [RootParam],
}

impl<'a> Facts<'a> {
    pub(super) fn new(p: &'a Program, st: &'a Structured, res: &Resources, layout: &'a [RootParam]) -> Self {
        Facts { p, st, stores: stores(p), scalar: res.scalar.iter().copied().collect(), layout }
    }

    fn mask(&self, v: Value) -> bool {
        self.st.masks.contains_key(&v) || self.st.highs.contains_key(&v)
    }

    /// Rule 7: the branch closing block `b` goes one way for every invocation.
    fn uniform_branch(&self, uniform: &HashSet<Value>, b: usize) -> bool {
        let LaneExit::Branch { when, .. } = self.st.exits[b] else { return false };
        !self.st.wide.contains(&b)
            && self.st.bools.support(when).iter().all(|a| matches!(a, Atom::Uniform(v) if uniform.contains(v)))
    }

    /// Rule 4: the bytes the scalar load at `site` reads cannot change while the program runs.
    pub(super) fn fixed(&self, site: Site, name: &str) -> bool {
        if name.starts_with("s_buffer_load_dword") {
            return !self.stores;
        }
        let Some(a) = self.scalar.get(&site) else { return false };
        match a.param {
            CODE => true,
            // (read through the host's page directory, which the host fills while lists run)
            MEMORY => false,
            param => match self.layout.get(param).map(|r| r.root) {
                Some(RootType::Table | RootType::ResourceHeap | RootType::SamplerHeap) => true,
                Some(_) => !self.stores,
                None => false,
            },
        }
    }

    /// Rules 2 to 5: what `inst` writes is a function of uniform values alone.
    fn pure(&self, uniform: &HashSet<Value>, site: Site, inst: &Inst) -> bool {
        let name = inst.name();
        // An instruction of the translator's own writes what the host's ray query gives each
        // lane, and the IR names none of that as a read.
        if super::sites::Synthetic::of(&inst.machine).is_some() {
            return false;
        }
        if inst.writes.is_empty() || inst.writes.iter().any(|&(r, v)| is_exec(r) || self.mask(v)) {
            return false;
        }
        // (with the old value of a destination the instruction adds into or writes part of)
        let reads = super::sites::reads_of(self.p, inst);
        let all = |but_exec: bool| {
            reads.iter().all(|&r| (but_exec && is_exec(r)) || inst.read(r).is_some_and(|v| uniform.contains(&v)))
        };
        match &inst.fields {
            Fields::Sop { src, .. } => name != "s_getreg_b32" && !src.iter().any(special) && all(false),
            Fields::Smem { .. } => {
                (name.starts_with("s_load_dword") || name.starts_with("s_buffer_load_dword"))
                    && all(false)
                    && self.fixed(site, name)
            }
            Fields::Valu(v) if name == "v_readfirstlane_b32" => v.dpp.is_none() && !v.src.iter().any(names_exec) && all(true),
            Fields::Valu(v) => {
                v.dpp.is_none()
                    && !v.src.iter().any(|op| special(op) || names_exec(op))
                    && !name.contains("lane")
                    && !name.contains("mbcnt")
                    && !name.contains("movrel")
                    && !name.contains("swaprel")
                    && !takes_mask(name)
                    && inst.writes.iter().all(|w| matches!(w.0, Reg::V(_)))
                    && self.st.guards[site.0][site.1].is_none()
                    && all(true)
            }
            Fields::Buffer { lds: false, tfe: false, soffset, .. } => {
                name.starts_with("buffer_load_")
                    && !names_exec(soffset)
                    && !self.stores
                    && self.st.guards[site.0][site.1].is_none()
                    && all(true)
            }
            _ => false,
        }
    }
}

/// [`ScalarClass::scalar_escapes`]: the values of scalar class (`scalar`) that an
/// instruction in the region of a per-lane branch writes ([`super::lower::lane_rounds`]:
/// the blocks only some lanes run) and that an instruction outside that region reads, as
/// they are or joined with others. A read inside the region is of the lanes that ran the
/// write, which hold the wave's number; so are the lanes of a loop's next round. Counted
/// from the program alone, so more than go wrong: a value every way writes alike is
/// counted, and so is a join that only lanes of the region read. Lane masks are not of
/// scalar class (VCC behind a loop lanes leave is such a value too, and is not counted).
fn escapes(p: &Program, st: &Structured, scalar: &dyn Fn(Reg, Value) -> bool) -> u32 {
    let Some(regions) = super::lower::lane_rounds(st) else {
        return 0;
    };
    let (mut read_in, mut joined) = (HashMap::<Value, Vec<usize>>::new(), HashMap::<Value, Vec<Value>>::new());
    for (b, block) in p.blocks.iter().enumerate() {
        for phi in &block.phis {
            phi.args.iter().for_each(|&a| joined.entry(a).or_default().push(phi.value));
        }
        for inst in &block.insts {
            inst.reads.iter().for_each(|&(_, v)| read_in.entry(v).or_default().push(b));
        }
    }
    let mut count = 0;
    for (b, block) in p.blocks.iter().enumerate() {
        let around: Vec<&Vec<bool>> = regions.iter().filter(|r| r.1[b]).map(|r| &r.1).collect();
        if around.is_empty() {
            continue;
        }
        let outside = |at: &usize| around.iter().any(|r| !r[*at]);
        for &(_, v) in block.insts.iter().flat_map(|i| &i.writes).filter(|w| scalar(w.0, w.1)) {
            let (mut seen, mut work) = (HashSet::from([v]), vec![v]);
            let mut read = false;
            while let Some(x) = work.pop().filter(|_| !read) {
                read = read_in.get(&x).is_some_and(|blocks| blocks.iter().any(outside));
                work.extend(joined.get(&x).into_iter().flatten().filter(|&&j| seen.insert(j)));
            }
            count += u32::from(read);
        }
    }
    count
}

/// [`ScalarClass`] of a program and what [`classes`] proves of it.
pub(crate) fn counts(p: &Program, st: &Structured, res: &Resources, c: &Classes) -> ScalarClass {
    let mask = |v: Value| st.masks.contains_key(&v) || st.highs.contains_key(&v);
    let scalar = |reg: Reg, v: Value| matches!(reg, Reg::S(_) | Reg::Scc) && !is_exec(reg) && !mask(v);
    let memory: HashSet<Site> = res.scalar.iter().filter(|s| s.1.param == MEMORY).map(|s| s.0).collect();
    let heap: HashSet<Site> = res
        .descriptors
        .iter()
        .filter(|d| d.source.leaves().iter().any(|l| matches!(l, Source::Loaded { .. } | Source::Fetched { .. })))
        .map(|d| d.site)
        .collect();
    let mut out = ScalarClass { scalar_escapes: escapes(p, st, &scalar), ..ScalarClass::default() };
    let value = |out: &mut ScalarClass, reg: Reg, v: Value| {
        let proven = u32::from(c.uniform.contains(&v));
        if scalar(reg, v) {
            out.scalar_values += 1;
            out.scalar_uniform += proven;
        } else if matches!(reg, Reg::V(_)) {
            out.vector_values += 1;
            out.vector_uniform += proven;
        }
    };
    for (b, block) in p.blocks.iter().enumerate() {
        for phi in &block.phis {
            value(&mut out, phi.reg, phi.value);
            if scalar(phi.reg, phi.value) {
                out.scalar_joins += 1;
                out.scalar_joins_split += u32::from(c.split[b]);
            }
        }
        for (i, inst) in block.insts.iter().enumerate() {
            inst.writes.iter().for_each(|&(reg, v)| value(&mut out, reg, v));
            let name = inst.name();
            if !(name.starts_with("s_load_dword") || name.starts_with("s_buffer_load_dword")) {
                continue;
            }
            let proven = u32::from(inst.writes.iter().all(|w| c.uniform.contains(&w.1)));
            out.scalar_loads += 1;
            out.scalar_loads_uniform += proven;
            out.scalar_loads_heap += u32::from(name.starts_with("s_buffer") && heap.contains(&(b, i)));
            if memory.contains(&(b, i)) {
                out.memory_loads += 1;
                out.memory_loads_uniform += u32::from(inst.reads.iter().all(|r| c.uniform.contains(&r.1)));
            }
        }
        if let LaneExit::Branch { when, .. } = st.exits[b] {
            if st.bools.support(when).iter().all(|a| matches!(a, Atom::Uniform(_))) {
                out.scalar_branches += 1;
                out.scalar_branches_uniform += u32::from(c.uniform_branch[b]);
            } else {
                out.lane_branches += 1;
            }
        }
    }
    out
}
