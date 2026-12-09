//! Whether what a compute program stores depends on how its invocations are grouped into
//! waves (`docs/viper/10-invariance-par-partition.md`, `docs/viper/13-flot-par-wave.md`).
//!
//! The console runs a wave program; the lowering runs each invocation as a wave of its own
//! (`structure.rs`). [`prove`] compares the two runs, lane by lane: a lane is *with the wave*
//! where both stand in the same block, and *waits* where the wave took a branch on a lane
//! mask the other way than the lane's own bit says, until the wave reaches the block the
//! lane went to (the branch's post-dominator). A value is proven where the wave's is the
//! lane's own in every lane with the wave. The rules, each conservative (what no rule covers
//! is not proven):
//!
//! 1. **Draw**: the values [`scalar`] proves one number for every invocation.
//! 2. **Inputs**: thread ids, group ids and root parameters are a lane's own; the group
//!    info (the wave's index in its group) is the wave's.
//! 3. **Scalars** (SGPR dwords, SCC) are proven where what their instruction reads is. One
//!    written in the region of a lane-mask branch (the blocks between the branch and its
//!    post-dominator) holds the wave's value for the lanes with the wave there: read outside
//!    that region, or joined where the lanes that waited come back, it is the wave's alone
//!    ([`ESCAPE`], the W1 shape).
//! 4. **Lane masks** ([`Structured::masks`]) are proven where their bits are made of proven
//!    compares and masks. A number taken as a mask ([`NUMBER_MASK`]), a mask or EXEC read as
//!    a number ([`MASK_NUMBER`], [`EXEC_DATA`]), SCC of a mask operation read as data
//!    ([`WAVE_TEST`]) are the wave's.
//! 5. **Lane values** (VGPR dwords) are proven where their operands are, and their EXEC is
//!    a proven mask. Not the operations by lane index ([`LANE_INDEX`]) nor a first-lane read
//!    of a value not proven one number ([`FIRST_LANE`]).
//! 6. **A branch no lane is left for** (`s_cbranch_execz` and the like, [`Structured::wave_any`])
//!    is taken by the wave for all its lanes. It shows nowhere if the lanes that wait are
//!    out of every EXEC the region runs under ([`REVIVED`]) and a mask the region hands on
//!    has in them the bit they hold themselves ([`CROSSING`]): [`Flow::settle`] follows, for
//!    the lanes that wait at one branch, the bit each mask has in them, from what the
//!    per-lane form knows at the branch ([`Flow::seed`]) through the masks of the form the
//!    whole wave takes ([`wave_form`], exact in every lane).
//! 7. **A waterfall loop** (`resource.rs` `Tracer::waterfall`'s shape): a first-lane read
//!    compared for equality with every lane's own, the work done in the lanes that match,
//!    the others going around. The read is each served lane's own value ([`Flow::waterfall`]).
//! 8. **Memory**: a load is proven through a view the program writes through nowhere, views
//!    at two places of a table taken not to overlap; anything else read ([`MEMORY`]), group
//!    memory ([`SHARED`]) and atomics ([`ATOMIC`]) are not. Two invocations that store to one
//!    address race in the source: not looked for.
//!
//! A program is invariant where every store reads proven values under a proven EXEC. A
//! region may be taken by the whole wave on its own ([`Proof::wide`]) where, besides, no
//! scalar leaves it and the scalars it reads from outside are one number for the draw: every
//! lane of a host wave then computes the same scalars in it.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use super::scalar::{self, Classes};
use super::sites;
use crate::gfx10::{Fields, NULL, Operand};
use crate::io::{Input, Io};
use crate::ir::{Block, EXEC, Inst, Phi, Program, Reg, VCC, Value};
use crate::native::{HwStage, NativeProgram};
use crate::resource::{Address, CODE, MEMORY as BY_ADDRESS, Resources, Role, Site, Source};
use crate::structure::{self, Atom, Bool, LaneExit, Structured};

pub const MASK_NUMBER: &str = "a lane mask read as a number";
pub const NUMBER_MASK: &str = "a number used as a lane mask";
pub const EXEC_DATA: &str = "EXEC read as data";
pub const WAVE_TEST: &str = "a wave-wide test of a lane mask read as data";
pub const LANE_INDEX: &str = "an operation by lane index";
pub const FIRST_LANE: &str = "a first-lane read of a value that differs between lanes";
pub const ESCAPE: &str = "a scalar written under a lane mask and read outside it";
pub const GROUP_INFO: &str = "the wave's index in its group";
pub const STAGE: &str = "not a compute program";
pub const EXITS: &str = "an indirect exit or a block that reaches no end";
pub const WAVE_FORM: &str = "the form the whole wave takes does not structure";
pub const REVIVED: &str = "EXEC in a skipped region not proven to leave out the lanes that skipped it";
pub const CROSSING: &str = "a lane mask written in a skipped region and read behind it";
pub const REJOIN: &str = "a lane-mask branch whose other side does not rejoin";
pub const BRANCH: &str = "a branch the analysis does not read";
pub const MEMORY: &str = "a load of memory the program may write";
pub const SHARED: &str = "group-shared memory";
pub const ATOMIC: &str = "an atomic";
pub const INPUT: &str = "an input the analysis does not know";
pub const INSTRUCTION: &str = "an instruction the analysis does not read";
pub const EXEC_WRITE: &str = "an EXEC the structurisation does not follow";
pub const OUTER: &str = "a scalar from outside the region not proven one number";

/// What a value is, whatever waves the invocations run in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// One number for every invocation.
    Draw,
    /// A lane's value, made of that lane's inputs alone.
    Own,
    /// A lane mask whose bit of a lane is made of that lane's inputs alone.
    OwnMask,
    /// A wave's scalar that is, in every lane with the wave, the lane's own.
    Cons,
    /// The wave's: it depends on which lanes the wave holds.
    Coll(&'static str),
    /// Not proven.
    Unproven(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Proven: every store is the same whatever waves the invocations run in.
    Invariant,
    /// A value that depends on the wave's lanes reaches a store.
    ConsoleWaves,
    Unknown,
}

/// One program's verdict and counts ([`super::partition`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Partition {
    pub verdict: Verdict,
    /// The first reason the verdict is not [`Verdict::Invariant`]; empty where it is.
    pub why: &'static str,
    /// Values (register dwords as written) by [`Class`].
    pub draw: u32,
    pub own: u32,
    pub own_mask: u32,
    pub cons: u32,
    pub coll: u32,
    pub unproven: u32,
    /// Regions of branches on a lane mask.
    pub regions: u32,
    /// Of them: those the whole wave may take on its own ([`Proof::wide`]).
    pub regions_wide: u32,
    /// Scalars written under a lane mask and read or joined outside it (the W1 shape).
    pub wave_scalars: u32,
    /// Stores, atomics and group-memory accesses: what an invocation leaves.
    pub effects: u32,
}

/// What [`prove`] found of a program.
pub(crate) struct Proof {
    pub report: Partition,
    /// The blocks whose closing branch the whole wave may take ([`structure::structure_wide`]).
    pub wide: Vec<usize>,
    /// Per block: it lies in the region of one of them. Outside them a lane stands where its
    /// own path brings it, with the EXEC bit it holds itself (rule 6).
    pub carried: Vec<bool>,
    /// Why each other lane-mask branch may not, in block order.
    #[cfg(test)]
    pub narrow: Vec<&'static str>,
    bad: HashMap<Value, Taint>,
    uniform: HashSet<Value>,
    masks: HashSet<Value>,
    lanes: HashSet<Value>,
}

impl Proof {
    pub(crate) fn class(&self, v: Value) -> Class {
        match self.bad.get(&v) {
            _ if self.uniform.contains(&v) => Class::Draw,
            Some(t) if t.coll => Class::Coll(t.why),
            Some(t) => Class::Unproven(t.why),
            None if self.lanes.contains(&v) => Class::Own,
            None if self.masks.contains(&v) => Class::OwnMask,
            None => Class::Cons,
        }
    }

    fn unknown(why: &'static str) -> Proof {
        let report = Partition {
            verdict: Verdict::Unknown,
            why,
            draw: 0,
            own: 0,
            own_mask: 0,
            cons: 0,
            coll: 0,
            unproven: 0,
            regions: 0,
            regions_wide: 0,
            wave_scalars: 0,
            effects: 0,
        };
        Proof {
            report,
            wide: Vec::new(),
            carried: Vec::new(),
            #[cfg(test)]
            narrow: Vec::new(),
            bad: HashMap::new(),
            uniform: HashSet::new(),
            masks: HashSet::new(),
            lanes: HashSet::new(),
        }
    }
}

/// `p` with every branch on a lane mask taken by the whole wave, as the console takes them:
/// its lane masks are then exact in every lane of the wave, not only in the lanes a
/// per-lane path brings ([`structure::structure_wide`]).
pub(crate) fn wave_form(p: &Program, st: &Structured) -> Option<Structured> {
    let wide = (0..p.blocks.len()).filter(|&b| st.wave_any.get(b).copied().flatten().is_some()).collect();
    structure::structure_wide(p, &wide).ok()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Taint {
    coll: bool,
    why: &'static str,
}

const fn coll(why: &'static str) -> Option<Taint> {
    Some(Taint { coll: true, why })
}

const fn unknown(why: &'static str) -> Option<Taint> {
    Some(Taint { coll: false, why })
}

/// The first of the two, a collective one before one not proven.
fn worse(a: Option<Taint>, b: Option<Taint>) -> Option<Taint> {
    match (a, b) {
        (Some(x), Some(y)) if y.coll && !x.coll => b,
        (Some(_), _) => a,
        _ => b,
    }
}

/// A view by its place in a table: the address its descriptor is loaded from, and the
/// first dword taken.
type View = (Address, u8);
/// The bit a lane mask has in the lanes that wait at a branch, where every one of them has
/// the same; `None` where not known.
type Bits = HashMap<Value, Option<bool>>;

/// The region of a branch on a lane mask.
struct Region {
    /// The block the branch closes.
    d: usize,
    /// The blocks between the branch and its post-dominator.
    blocks: Vec<bool>,
    /// What the branch's lane condition is in the lanes that wait.
    holds: bool,
    /// Whether the side those lanes take is the branch's post-dominator.
    rejoin: bool,
    /// The vector instructions whose EXEC is clear in the lanes that wait.
    clear: HashSet<Site>,
    /// Per block with an edge out of the region (`d` itself too): the bits as it ends.
    exits: Vec<(usize, Bits)>,
}

struct Flow<'a> {
    p: &'a Program,
    st: &'a Structured,
    stw: Option<&'a Structured>,
    res: &'a Resources,
    cls: Classes,
    facts: scalar::Facts<'a>,
    /// The block and register of each value written (inputs have none).
    def: HashMap<Value, (usize, Reg)>,
    idom: Vec<usize>,
    regions: Vec<Region>,
    /// Per block: the regions it lies in.
    within: Vec<Vec<usize>>,
    bad: HashMap<Value, Taint>,
    /// Per block: a branch not proven decides whether it runs.
    ctrl: Vec<Option<Taint>>,
    /// SCC values of mask operations: "some lane's bit is set".
    tests: HashSet<Value>,
    /// The views the program writes through; `None` with a write through an unknown one.
    written: Option<HashSet<View>>,
    /// First-lane reads of waterfall loops.
    served: HashSet<Value>,
    seeds: RefCell<HashMap<(usize, Value), Option<bool>>>,
    /// Per region: why a value crossing its border keeps the wave from taking it alone.
    fail: RefCell<Vec<Option<&'static str>>>,
    escapes: Cell<u32>,
}

/// The scalar a vector instruction takes as a lane mask (a pick, a carry in), as
/// `structure.rs` `Lanes::step` reads it.
fn selector(inst: &Inst) -> Option<u8> {
    let Fields::Valu(v) = &inst.fields else { return None };
    let name = inst.name();
    if name.starts_with("v_div_fmas") {
        return Some(VCC);
    }
    if name != "v_cndmask_b32" && !name.contains("_co_ci_") {
        return None;
    }
    match v.src.get(2) {
        Some(&Operand::Scalar { code, .. }) if code != NULL => Some(code),
        _ => None,
    }
}

/// Whether `inst` leaves something behind: a store, an atomic, group memory, a message.
fn effect(inst: &Inst) -> bool {
    let name = inst.name();
    match inst.fields {
        Fields::Ds { .. } => true,
        Fields::Sopp { .. } => name.starts_with("s_sendmsg"),
        Fields::Sop { .. } | Fields::Valu(_) | Fields::Vintrp { .. } => false,
        _ => name.contains("store") || name.contains("atomic"),
    }
}

/// The bit every one of `bits` is, if they are one known bit.
fn agreed(mut bits: impl Iterator<Item = Option<bool>>) -> Option<bool> {
    let first = bits.next().flatten();
    bits.all(|x| x == first).then_some(first).flatten()
}

fn lane_class(inst: &Inst) -> bool {
    !matches!(inst.fields, Fields::Sop { .. } | Fields::Sopp { .. } | Fields::Smem { .. })
}

impl<'a> Flow<'a> {
    fn low(&self, v: Value) -> Option<Value> {
        if self.st.masks.contains_key(&v) { Some(v) } else { self.st.highs.get(&v).copied() }
    }

    fn dominates(&self, a: usize, b: usize) -> bool {
        let mut x = b;
        loop {
            if x == a {
                return true;
            }
            let up = self.idom[x];
            if up == x || up == usize::MAX {
                return false;
            }
            x = up;
        }
    }

    /// Rule 6: the bit mask `m` has, where region `k`'s branch stands, in every lane that
    /// waits there: from what the per-lane form knows of a lane that takes that side.
    fn seed(&self, k: usize, m: Value) -> Option<bool> {
        if let Some(&s) = self.seeds.borrow().get(&(k, m)) {
            return s;
        }
        let r = &self.regions[k];
        let known = || {
            let LaneExit::Branch { when, .. } = self.st.exits[r.d] else { return None };
            let &bit = self.st.masks.get(&m)?;
            if !self.def.get(&m).is_none_or(|d| self.dominates(d.0, r.d)) {
                return None;
            }
            let meets = |holds| self.st.bools.meet(&[(self.st.reach[r.d], true), (when, r.holds), (bit, holds)]);
            if !meets(true) {
                Some(false)
            } else if !meets(false) {
                Some(true)
            } else {
                None
            }
        };
        let s = known();
        self.seeds.borrow_mut().insert((k, m), s);
        s
    }

    /// The bit of `m` among `bits`; one not written since the branch is as the branch left it.
    fn bit(&self, k: usize, bits: &Bits, m: Value) -> Option<bool> {
        match bits.get(&m) {
            Some(&b) => b,
            None => self.seed(k, m),
        }
    }

    /// Rule 6: through region `k`, the bit of each lane mask in the lanes that wait at its
    /// branch, as the wave goes on without them. A mask an instruction writes has a known
    /// bit where the wave form's masks ([`wave_form`]) say so of the bits it reads. Each
    /// pass of the branch adds the lanes that wait from then on, with what they hold there.
    fn settle(&self, k: usize, order: &[usize]) -> (HashSet<Site>, Vec<(usize, Bits)>) {
        let (r, p) = (&self.regions[k], self.p);
        let Some(stw) = self.stw else { return Default::default() };
        let inner = |q: usize| r.blocks[q] || q == r.d;
        let mut out: HashMap<usize, Bits> = HashMap::from([(r.d, Bits::new())]);
        let mut clear = HashSet::new();
        loop {
            let mut changed = false;
            clear.clear();
            for &b in order.iter().filter(|&&b| r.blocks[b]) {
                let block = &p.blocks[b];
                let ins: Vec<(usize, &Bits)> = block.preds.iter().filter(|&&q| inner(q)).filter_map(|&q| Some((q, out.get(&q)?))).collect();
                if ins.is_empty() {
                    continue;
                }
                let mut cur = Bits::new();
                for &m in ins.iter().flat_map(|(_, s)| s.keys()) {
                    cur.entry(m).or_insert_with(|| agreed(ins.iter().map(|(_, s)| self.bit(k, s, m))));
                }
                let joined: Vec<(Value, Option<bool>)> = block
                    .phis
                    .iter()
                    .filter(|f| stw.masks.contains_key(&f.value))
                    .map(|f| {
                        // (a mask the tables do not hold, a constant, is known by what the
                        // join takes of it: no lane's bit, or every lane's)
                        let brought = |n: usize| match stw.phi_masks.get(&f.value).map(|m| m[n]) {
                            Some(Bool::FALSE) => Some(false),
                            Some(Bool::TRUE) => Some(true),
                            _ => None,
                        };
                        let bit = |q: usize, s: &Bits| {
                            let n = block.preds.iter().position(|&x| x == q).expect("a predecessor");
                            self.bit(k, s, f.args[n]).or_else(|| brought(n))
                        };
                        (f.value, agreed(ins.iter().map(|&(q, s)| bit(q, s))))
                    })
                    .collect();
                cur.extend(joined);
                for (i, inst) in block.insts.iter().enumerate() {
                    let exec = inst.read(Reg::S(EXEC)).and_then(|e| self.low(e));
                    if lane_class(inst) && exec.is_some_and(|e| self.bit(k, &cur, e) == Some(false)) {
                        clear.insert((b, i));
                    }
                    for &(_, w) in &inst.writes {
                        let Some(&made) = stw.masks.get(&w) else { continue };
                        let mut known: Vec<(Bool, bool)> =
                            inst.reads.iter().filter_map(|&(_, u)| Some((*stw.masks.get(&u)?, self.bit(k, &cur, u)?))).collect();
                        let mut meets = |holds| {
                            known.push((made, holds));
                            let some = stw.bools.meet(&known);
                            known.pop();
                            some
                        };
                        let bit = if !meets(true) {
                            Some(false)
                        } else if !meets(false) {
                            Some(true)
                        } else {
                            None
                        };
                        cur.insert(w, bit);
                    }
                }
                if b == r.d {
                    // The lanes that wait from this pass on hold what the per-lane form says.
                    for (&m, bit) in cur.iter_mut() {
                        *bit = bit.filter(|&x| self.seed(k, m) == Some(x));
                    }
                }
                if out.get(&b) != Some(&cur) {
                    out.insert(b, cur);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        let leaves = |q: usize| inner(q) && p.blocks[q].exit.successors().iter().any(|&t| !r.blocks[t]);
        let exits = out.into_iter().filter(|(q, _)| leaves(*q)).collect();
        (clear, exits)
    }

    /// Rule 6: whether mask `wave`, which the wave brings out of region `k` (over the edge
    /// from `q`, or by any), has in the lanes that waited the bit they hold in `alone`.
    fn crossing(&self, k: usize, q: Option<usize>, wave: Value, alone: Value) -> bool {
        let Some(want) = self.seed(k, alone) else { return false };
        let mut exits = self.regions[k].exits.iter().filter(|e| q.is_none_or(|q| q == e.0)).peekable();
        exits.peek().is_some() && exits.all(|e| self.bit(k, &e.1, wave) == Some(want))
    }

    fn fails(&self, k: usize, why: &'static str) -> Option<Taint> {
        self.fail.borrow_mut()[k].get_or_insert(why);
        if why == ESCAPE {
            self.escapes.set(self.escapes.get() + 1);
            return coll(why);
        }
        unknown(why)
    }

    /// What reading `v` in block `at` brings; `as_mask`: the reader takes it as a lane mask.
    fn read(&self, v: Value, at: usize, as_mask: bool) -> Option<Taint> {
        if self.cls.uniform.contains(&v) {
            return None;
        }
        let mut t = self.bad.get(&v).copied();
        let low = self.low(v);
        if !as_mask && low.is_some() {
            t = worse(t, coll(MASK_NUMBER));
        }
        if !as_mask && self.tests.contains(&v) {
            t = worse(t, coll(WAVE_TEST));
        }
        let Some(&(from, reg)) = self.def.get(&v) else { return t };
        if matches!(reg, Reg::V(_)) {
            return t;
        }
        // Rules 3 and 6: written in a region the reader is outside of.
        for &k in self.within[from].iter().filter(|&&k| !self.regions[k].blocks[at]) {
            t = worse(t, match low {
                Some(m) if as_mask && self.crossing(k, None, m, m) => None,
                Some(_) if as_mask => self.fails(k, CROSSING),
                _ => self.fails(k, ESCAPE),
            });
        }
        t
    }

    /// What the join `phi` of block `b` brings.
    fn join(&self, b: usize, phi: &Phi) -> Option<Taint> {
        let block = &self.p.blocks[b];
        let mask = self.low(phi.value).is_some();
        let mut t = None;
        for (&q, &a) in block.preds.iter().zip(&phi.args) {
            t = worse(t, self.read(a, q, mask));
            if matches!(phi.reg, Reg::V(_)) {
                continue;
            }
            // The lanes that waited through a region `q` lies in come back here.
            for &k in self.within[q].iter().filter(|&&k| !self.regions[k].blocks[b]) {
                let d = self.regions[k].d;
                let alone = block.preds.iter().position(|&x| x == d).map(|n| phi.args[n]);
                let same = mask && self.low(a).zip(alone.and_then(|x| self.low(x))).is_some_and(|(w, x)| self.crossing(k, Some(q), w, x));
                if !same {
                    t = worse(t, self.fails(k, if mask { CROSSING } else { ESCAPE }));
                }
            }
        }
        t
    }

    /// Whether `inst` is an operation on lane masks: it writes one, or EXEC, or the SCC of one.
    fn mask_op(&self, inst: &Inst) -> bool {
        inst.writes.iter().any(|&(r, w)| matches!(r, Reg::S(_)) && (scalar::is_exec(r) || self.low(w).is_some()))
            || inst.write(Reg::Scc).is_some_and(|s| self.st.scc_some.contains_key(&s))
    }

    fn view(&self, site: Site) -> Option<View> {
        let d = self.res.descriptors.iter().find(|d| d.site == site && d.role == Role::Resource)?;
        let Source::Loaded { load, first } = d.source else { return None };
        let a = self.res.scalar.iter().find(|s| s.0 == load)?.1;
        (a.dynamic.is_none() && a.param != CODE && a.param != BY_ADDRESS).then_some((a, first))
    }

    /// Rule 8: the access at `site` goes through a view the program writes through nowhere.
    fn read_only(&self, site: Site) -> bool {
        self.written.as_ref().zip(self.view(site)).is_some_and(|(w, v)| !w.contains(&v))
    }

    /// Rule 5: the lanes a vector instruction runs in.
    fn lanes(&self, (b, i): Site, inst: &Inst) -> Option<Taint> {
        let Some(exec) = inst.read(Reg::S(EXEC)) else {
            return if self.within[b].is_empty() { None } else { unknown(REVIVED) };
        };
        let mut t = self.read(exec, b, true);
        if self.low(exec).is_none() {
            t = worse(t, unknown(EXEC_WRITE));
        }
        if self.within[b].iter().any(|&k| !self.regions[k].clear.contains(&(b, i))) {
            t = worse(t, unknown(REVIVED));
        }
        t
    }

    /// What `inst` at `site` writes, or as an effect leaves, is made of.
    fn inst(&self, site: Site, inst: &Inst) -> Option<Taint> {
        let (name, b) = (inst.name(), site.0);
        if sites::Synthetic::of(&inst.machine).is_some() {
            return unknown(INSTRUCTION);
        }
        let regs = sites::reads_of(self.p, inst);
        let read = |t: Option<Taint>, reg: Reg, as_mask: bool| match inst.read(reg) {
            Some(v) => worse(t, self.read(v, b, as_mask)),
            None => t,
        };
        match &inst.fields {
            Fields::Sop { src, .. } => {
                let special = match src.iter().find(|op| scalar::special(op)) {
                    Some(Operand::Const(251 | 252)) => coll(WAVE_TEST),
                    Some(_) => unknown(INSTRUCTION),
                    None if name == "s_getreg_b32" => unknown(INSTRUCTION),
                    None => None,
                };
                let masks = self.mask_op(inst);
                regs.iter().fold(special, |t, &r| read(t, r, masks && r != Reg::Scc))
            }
            Fields::Sopp { .. } => name.starts_with("s_sendmsg").then_some(unknown(INSTRUCTION)).flatten(),
            Fields::Smem { .. } => {
                let loads = name.starts_with("s_load_dword") || name.starts_with("s_buffer_load_dword");
                let fixed = loads && (self.facts.fixed(site, name) || name.starts_with("s_buffer") && self.read_only(site));
                regs.iter().fold(if fixed { None } else { unknown(MEMORY) }, |t, &r| read(t, r, false))
            }
            fields => {
                let own = match fields {
                    Fields::Valu(v) => {
                        let by_lane = v.dpp.is_some()
                            || name.contains("lane") && name != "v_readfirstlane_b32"
                            || ["mbcnt", "movrel", "swaprel"].iter().any(|n| name.contains(n));
                        let first = name == "v_readfirstlane_b32" && !inst.writes.iter().all(|w| self.served.contains(&w.1));
                        if by_lane {
                            coll(LANE_INDEX)
                        } else if v.src.iter().any(scalar::names_exec) {
                            coll(EXEC_DATA)
                        } else if v.src.iter().any(scalar::special) {
                            unknown(INSTRUCTION)
                        } else if first {
                            coll(FIRST_LANE)
                        } else if scalar::takes_mask(name) && selector(inst).is_none() {
                            coll(NUMBER_MASK)
                        } else {
                            None
                        }
                    }
                    Fields::Ds { .. } | Fields::Buffer { lds: true, .. } => unknown(SHARED),
                    Fields::Buffer { .. } | Fields::Image { .. } if name.contains("atomic") => unknown(ATOMIC),
                    Fields::Buffer { .. } | Fields::Image { .. } if name.contains("store") => None,
                    Fields::Image { .. } if super::lower::implicit_derivatives(name) => coll(LANE_INDEX),
                    Fields::Buffer { .. } | Fields::Image { .. } if self.read_only(site) => None,
                    Fields::Buffer { .. } | Fields::Image { .. } | Fields::Flat { .. } => unknown(MEMORY),
                    _ => unknown(INSTRUCTION),
                };
                let pick = selector(inst);
                let mut t = worse(self.lanes(site, inst), own);
                for &r in regs.iter().filter(|&&r| !scalar::is_exec(r)) {
                    let picks = matches!(r, Reg::S(c) if pick.is_some_and(|s| c == s || c == s + 1));
                    if picks && inst.read(r).is_some_and(|v| self.low(v).is_none()) {
                        t = worse(t, coll(NUMBER_MASK));
                    }
                    t = read(t, r, picks);
                }
                // A write some arriving lanes do not make keeps what they held.
                if self.st.guards[site.0][site.1].is_some() {
                    t = inst.writes.iter().filter(|w| matches!(w.0, Reg::V(_))).fold(t, |t, w| read(t, w.0, false));
                }
                t
            }
        }
    }

    /// Rule 4: what the lane mask `w` written to `reg` is made of.
    fn made(&self, reg: Reg, w: Value) -> Option<Taint> {
        let Some(&bit) = self.st.masks.get(&w) else {
            let lost = scalar::is_exec(reg) && !self.st.highs.contains_key(&w);
            return lost.then_some(unknown(EXEC_WRITE)).flatten();
        };
        self.st.bools.support(bit).into_iter().fold(None, |t, a| {
            worse(t, match a {
                Atom::Constant(_) | Atom::Opaque(..) => coll(NUMBER_MASK),
                Atom::Quad(_) | Atom::QuadLive(_) => unknown(INSTRUCTION),
                _ => None,
            })
        })
    }

    /// Rule 7: the first-lane reads of block `b` if it is a waterfall loop: one block that
    /// branches back to itself while lanes wait, its reads compared for equality with each
    /// lane's own value, every other vector instruction run in the lanes that match (they
    /// are served, each once, when the first lane's value is theirs), and the lanes that
    /// go around the waiting ones not served. No scalar is carried from pass to pass.
    fn waterfall(&self, b: usize, block: &Block) -> Option<Vec<Value>> {
        let st = self.st;
        let exit = block.insts.last()?;
        if !matches!(st.exits[b], LaneExit::Branch { taken, not_taken, .. } if taken == b && not_taken != b) || exit.name() != "s_cbranch_execnz" {
            return None;
        }
        if block.phis.iter().any(|f| !matches!(f.reg, Reg::V(_)) && self.low(f.value).is_none()) {
            return None;
        }
        let exec = |inst: &Inst| {
            let high = if self.p.wave64 { Some(inst.read(Reg::S(EXEC + 1))?) } else { None };
            st.mask_bits(inst.read(Reg::S(EXEC))?, high)
        };
        // (the scalar read, the lanes' value, the lanes waiting)
        let mut reads: Vec<(Value, Value, Bool)> = Vec::new();
        let (mut matched, mut compared) = (Vec::new(), Vec::new());
        let mut selected = None;
        for inst in &block.insts[..block.insts.len() - 1] {
            let name = inst.name();
            match &inst.fields {
                Fields::Sop { .. } | Fields::Smem { .. } => {}
                Fields::Valu(v) if name == "v_readfirstlane_b32" => {
                    let (Some(&Operand::Vector { reg, .. }), [(_, s)]) = (v.src.first(), &inst.writes[..]) else { return None };
                    let lane = inst.read(Reg::V(reg))?;
                    if self.def.get(&lane).is_some_and(|d| d.0 == b) {
                        return None;
                    }
                    reads.push((*s, lane, exec(inst)?));
                }
                Fields::Valu(v) if matches!(name, "v_cmp_eq_u32" | "v_cmp_eq_i32" | "v_cmpx_eq_u32" | "v_cmpx_eq_i32") => {
                    if v.abs != 0 || v.neg != 0 || v.sdwa.is_some() || v.dpp.is_some() {
                        return None;
                    }
                    let held: Vec<Value> = sites::reads_of(self.p, inst).into_iter().filter(|&r| !scalar::is_exec(r)).filter_map(|r| inst.read(r)).collect();
                    let pair = reads.iter().find(|r| held.len() == 2 && held.contains(&r.0) && held.contains(&r.1))?;
                    if exec(inst)? != pair.2 {
                        return None;
                    }
                    let made = inst.writes.iter().find_map(|w| st.masks.get(&w.1))?;
                    matched.push(*made);
                    compared.push(pair.0);
                }
                _ => {
                    let e = exec(inst)?;
                    if selected.is_some_and(|s| s != e) {
                        return None;
                    }
                    selected = Some(e);
                }
            }
        }
        let (selected, remaining, retry) = (selected?, reads.first()?.2, exec(exit)?);
        let reach = (st.reach[b], true);
        let meet = |all: &[(Bool, bool)]| st.bools.meet(all);
        let all: Vec<(Bool, bool)> = [reach, (remaining, true), (selected, false)].into_iter().chain(matched.iter().map(|&m| (m, true))).collect();
        let served = reads.iter().all(|r| r.2 == remaining)
            && !matched.iter().any(|&m| meet(&[reach, (selected, true), (m, false)]))
            && !meet(&[reach, (selected, true), (remaining, false)])
            && !meet(&all)
            && !meet(&[reach, (retry, true), (remaining, false)])
            && !meet(&[reach, (retry, true), (selected, true)])
            && !meet(&[reach, (remaining, true), (selected, false), (retry, false)]);
        served.then_some(compared)
    }

    /// The branches not proven, and the blocks that run or not by them.
    fn control(&mut self, succ: &[Vec<usize>], pdom: &[Vec<bool>]) {
        let n = succ.len();
        let mut ctrl = vec![None; n];
        for d in 0..n {
            let LaneExit::Branch { when, taken, not_taken } = self.st.exits[d] else { continue };
            let Some(last) = self.p.blocks[d].insts.last().filter(|_| taken != not_taken) else { continue };
            let region = self.regions.iter().find(|r| r.d == d);
            let mut t = last.reads.iter().fold(None, |t, &(_, v)| worse(t, self.read(v, d, region.is_some())));
            let scalar = self.st.bools.support(when).iter().all(|a| matches!(a, Atom::Uniform(_)));
            match region {
                Some(r) if !r.rejoin => t = worse(t, unknown(REJOIN)),
                None if !scalar => t = worse(t, unknown(BRANCH)),
                _ => {}
            }
            if t.is_none() {
                continue;
            }
            let inside = scalar::reach(succ, d, |b| b != d && pdom[d][b]);
            for b in (0..n).filter(|&b| inside[b]) {
                ctrl[b] = worse(ctrl[b], t);
                succ[b].iter().for_each(|&s| ctrl[s] = worse(ctrl[s], t));
            }
        }
        self.ctrl = ctrl;
    }

    fn taint(&mut self, v: Value, t: Option<Taint>) -> bool {
        let Some(t) = t.filter(|_| !self.cls.uniform.contains(&v)) else { return false };
        if self.bad.get(&v).is_some_and(|old| old.coll || !t.coll) {
            return false;
        }
        self.bad.insert(v, t);
        true
    }

    /// One round over the program; whether a value's class changed.
    fn round(&mut self, order: &[usize], succ: &[Vec<usize>], pdom: &[Vec<bool>]) -> bool {
        let p = self.p;
        self.control(succ, pdom);
        let mut changed = false;
        for &b in order {
            for phi in &p.blocks[b].phis {
                let t = worse(self.ctrl[b], self.join(b, phi));
                changed |= self.taint(phi.value, t);
            }
            for (i, inst) in p.blocks[b].insts.iter().enumerate() {
                let t = worse(self.ctrl[b], self.inst((b, i), inst));
                for &(reg, w) in &inst.writes {
                    let t = if matches!(reg, Reg::S(_)) { worse(t, self.made(reg, w)) } else { t };
                    changed |= self.taint(w, t);
                }
            }
        }
        changed
    }

    /// Why the whole wave may not take region `k` on its own, if so.
    fn narrow(&self, k: usize) -> Option<&'static str> {
        let (r, p) = (&self.regions[k], self.p);
        if !r.rejoin {
            return Some(REJOIN);
        }
        if let Some(why) = self.fail.borrow()[k] {
            return Some(why);
        }
        let outer = |reg: Reg, v: Value| {
            let scalar = !matches!(reg, Reg::V(_)) && self.low(v).is_none();
            scalar && !self.cls.uniform.contains(&v) && self.def.get(&v).is_none_or(|d| !r.blocks[d.0])
        };
        for (b, block) in p.blocks.iter().enumerate().filter(|(b, _)| r.blocks[*b]) {
            if let Some(t) = self.ctrl[b] {
                return Some(t.why);
            }
            for phi in &block.phis {
                if let Some(t) = self.bad.get(&phi.value).filter(|_| !self.cls.uniform.contains(&phi.value)) {
                    return Some(t.why);
                }
                if phi.args.iter().any(|&a| outer(phi.reg, a)) {
                    return Some(OUTER);
                }
            }
            for (i, inst) in block.insts.iter().enumerate() {
                if let Some(t) = self.inst((b, i), inst) {
                    return Some(t.why);
                }
                if let Some(t) = inst.writes.iter().find_map(|&(reg, w)| self.made(reg, w)) {
                    return Some(t.why);
                }
                if lane_class(inst) && !r.clear.contains(&(b, i)) {
                    return Some(REVIVED);
                }
                if inst.name() == "v_readfirstlane_b32" && !inst.writes.iter().all(|w| self.cls.uniform.contains(&w.1)) {
                    return Some(FIRST_LANE);
                }
                if inst.reads.iter().any(|&(reg, v)| outer(reg, v)) {
                    return Some(OUTER);
                }
            }
        }
        None
    }
}

/// Proves what it can of `p` (the module's rules): `st` is its per-lane form, `stw` the form
/// the whole wave takes ([`wave_form`]; without it no region is proven).
pub(crate) fn prove(native: &NativeProgram, p: &Program, st: &Structured, stw: Option<&Structured>, io: &Io, res: &Resources) -> Proof {
    if native.stage != HwStage::Cs {
        return Proof::unknown(STAGE);
    }
    let Some(succ) = scalar::successors(st) else { return Proof::unknown(EXITS) };
    let Some(pdom) = scalar::post_dominators(&succ) else { return Proof::unknown(EXITS) };
    let n = p.blocks.len();
    let order = crate::ir::reverse_postorder(&p.blocks);
    let mut index = vec![usize::MAX; n];
    for (k, &b) in order.iter().enumerate() {
        index[b] = k;
    }
    let mut def = HashMap::new();
    for (b, block) in p.blocks.iter().enumerate() {
        def.extend(block.phis.iter().map(|f| (f.value, (b, f.reg))));
        def.extend(block.insts.iter().flat_map(|i| &i.writes).map(|&(reg, w)| (w, (b, reg))));
    }
    let regions: Vec<Region> = (0..n)
        .filter_map(|d| {
            let LaneExit::Branch { taken, not_taken, .. } = st.exits[d] else { return None };
            let any = st.wave_any.get(d).copied().flatten().filter(|_| taken != not_taken)?;
            let parked = if any { not_taken } else { taken };
            // (the branch's own block too where it is reached again: a loop's test)
            let blocks = scalar::reach(&succ, d, |b| b != d && pdom[d][b]);
            Some(Region { d, blocks, holds: !any, rejoin: pdom[d][parked], clear: HashSet::new(), exits: Vec::new() })
        })
        .collect();
    let within = (0..n).map(|b| (0..regions.len()).filter(|&k| regions[k].blocks[b]).collect()).collect();
    let mut f = Flow {
        p,
        st,
        stw,
        res,
        cls: scalar::classes(p, st, res, &native.layout),
        facts: scalar::Facts::new(p, st, res, &native.layout),
        def,
        idom: crate::ir::idoms(&p.blocks, &order, &index),
        fail: RefCell::new(vec![stw.is_none().then_some(WAVE_FORM); regions.len()]),
        regions,
        within,
        bad: HashMap::new(),
        ctrl: vec![None; n],
        tests: HashSet::new(),
        written: Some(HashSet::new()),
        served: res.waterfall.reads.iter().copied().collect(),
        seeds: RefCell::new(HashMap::new()),
        escapes: Cell::new(0),
    };
    let insts = || p.blocks.iter().enumerate().flat_map(|(b, block)| block.insts.iter().enumerate().map(move |(i, inst)| ((b, i), inst)));
    for (site, inst) in insts() {
        if matches!(inst.fields, Fields::Sop { .. }) && (f.mask_op(inst) || inst.reads.iter().any(|r| f.low(r.1).is_some())) {
            f.tests.extend(inst.write(Reg::Scc));
        }
        if effect(inst) {
            f.written = f.written.take().zip(f.view(site)).map(|(mut w, v)| {
                w.insert(v);
                w
            });
        }
    }
    for (b, block) in p.blocks.iter().enumerate() {
        let served = f.waterfall(b, block).unwrap_or_default();
        f.served.extend(served);
    }
    for k in 0..f.regions.len() {
        let (clear, exits) = f.settle(k, &order);
        f.regions[k].clear = clear;
        f.regions[k].exits = exits;
    }
    // Rule 2.
    let params: HashSet<Value> = res.params.iter().map(|x| x.0).collect();
    for &(reg, v) in &p.inputs {
        let t = match io.inputs.iter().find(|i| i.0 == v).map(|i| i.1) {
            Some(Input::GroupId(_) | Input::ThreadIdInGroup(_)) => None,
            Some(Input::GroupInfo) => coll(GROUP_INFO),
            _ if params.contains(&v) || scalar::is_exec(reg) => None,
            _ => unknown(INPUT),
        };
        f.taint(v, t);
    }
    while f.round(&order, &succ, &pdom) {}
    f.escapes.set(0);
    f.round(&order, &succ, &pdom);
    let effects: Vec<Option<Taint>> = insts().filter(|(_, inst)| effect(inst)).map(|(site, inst)| worse(f.ctrl[site.0], f.inst(site, inst))).collect();
    let first = effects.iter().fold(None, |t, &e| worse(t, e));
    let narrow: Vec<Option<&'static str>> = (0..f.regions.len()).map(|k| f.narrow(k)).collect();
    let wide: Vec<usize> = (0..f.regions.len()).filter(|&k| narrow[k].is_none()).map(|k| f.regions[k].d).collect();
    let mut proof = Proof {
        report: Partition {
            verdict: match first {
                None => Verdict::Invariant,
                Some(t) if t.coll => Verdict::ConsoleWaves,
                Some(_) => Verdict::Unknown,
            },
            why: first.map_or("", |t| t.why),
            draw: 0,
            own: 0,
            own_mask: 0,
            cons: 0,
            coll: 0,
            unproven: 0,
            regions: f.regions.len() as u32,
            regions_wide: wide.len() as u32,
            wave_scalars: f.escapes.get(),
            effects: effects.len() as u32,
        },
        wide,
        carried: (0..n).map(|b| f.within[b].iter().any(|&k| narrow[k].is_none())).collect(),
        #[cfg(test)]
        narrow: narrow.into_iter().flatten().collect(),
        masks: f.def.keys().copied().filter(|&v| f.low(v).is_some()).collect(),
        lanes: f.def.iter().filter(|d| matches!(d.1.1, Reg::V(_))).map(|d| *d.0).collect(),
        uniform: std::mem::take(&mut f.cls.uniform),
        bad: std::mem::take(&mut f.bad),
    };
    for &v in f.def.keys() {
        *match proof.class(v) {
            Class::Draw => &mut proof.report.draw,
            Class::Own => &mut proof.report.own,
            Class::OwnMask => &mut proof.report.own_mask,
            Class::Cons => &mut proof.report.cons,
            Class::Coll(_) => &mut proof.report.coll,
            Class::Unproven(_) => &mut proof.report.unproven,
        } += 1;
    }
    proof
}
