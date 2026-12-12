//! What a written module holds, for measuring the translator from outside
//! the layer: its blocks, its instructions by kind, its calls by callee,
//! an estimate of how many values are alive at once, and what a driver's
//! compiler could prove uniform of it (`divergence.rs`: a model).
//! Read-only: nothing here changes a translation.

use std::cell::RefCell;
use std::collections::BTreeMap;

pub use super::divergence::{Assumptions, Phis, Split};
use super::{Module, Op, Term, TypeDef, V, for_each_operand};
use crate::ShaderError;
use crate::emit::HostShader;

/// The counts of one module as [`Module::write`] writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    /// Blocks reached from the entry (an empty latch the writer folds into
    /// its predecessor counts).
    pub blocks: u32,
    /// Instructions written, terminators aside, by kind: `binary`, `cast`,
    /// `compare`, `select`, `extract`, `call`, `phi`, `gep`, `load`,
    /// `store`, `atomic`.
    pub kinds: BTreeMap<&'static str, u32>,
    /// Calls by callee, without its `dx.op.` and with the DXIL opcode it is
    /// called with: `rawBufferLoad.i32#139`, `binary.i32#40`.
    pub calls: BTreeMap<String, u32>,
    /// The most values alive at one place of the program.
    pub max_live: Live,
    /// What the divergence analysis predicts of the module.
    pub divergence: Divergence,
}

/// The values, branches, phis and reads of a module by what the divergence
/// analysis found of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Divergence {
    /// Values every lane of a wave holds alike.
    pub uniform: Values,
    /// Values each lane holds of its own: where they are made, or where
    /// they are read after a loop that lanes leave apart.
    pub divergent: Values,
    /// Conditional branches, by their condition.
    pub branches: Split,
    pub phis: Phis,
    /// `dx.op` reads of constant buffers and views, by their handle and
    /// address.
    pub loads: Split,
}

/// Values by type.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Values {
    /// Integers wider than one bit.
    pub int: u32,
    pub float: u32,
    /// `i1`: lane conditions.
    pub bool: u32,
    /// Handles, aggregates and pointers.
    pub other: u32,
}

/// Values alive at once, by what they are. Each class is its own maximum:
/// the classes need not peak at the same place, so they do not add up to
/// `total`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Live {
    pub total: u32,
    /// Integers wider than one bit.
    pub int: u32,
    pub float: u32,
    /// `i1`: lane conditions.
    pub bool: u32,
    /// Handles, aggregates and pointers.
    pub other: u32,
    /// Values predicted in scalar registers: the uniform ones, and every
    /// lane condition (a divergent one is a lane mask, one scalar).
    pub scalar: u32,
    /// Values predicted in vector registers: the divergent ones but lane
    /// conditions.
    pub vector: u32,
}

const INT: usize = 0;
const FLOAT: usize = 1;
const BOOL: usize = 2;
const OTHER: usize = 3;

thread_local! {
    /// While [`translate`] runs on this thread: what it assumes, and every
    /// container finished, by its BLAKE3, with its module's counts.
    static MADE: RefCell<Option<(Assumptions, Vec<([u8; 32], Stats)>)>> =
        const { RefCell::new(None) };
}

/// Keeps the counts of `m`, written as `container`, for the [`translate`]
/// running on this thread; nothing without one.
pub(crate) fn note(m: &Module, container: &[u8]) {
    MADE.with_borrow_mut(|made| {
        if let Some((assumed, made)) = made {
            made.push((*blake3::hash(container).as_bytes(), m.stats(*assumed)));
        }
    });
}

/// [`crate::emit::translate`] with the counts of the module it wrote, its
/// divergence under `assumed`. A translation tries several forms of a
/// program: the counts are those of the form returned, found by its bytes
/// (`None` if none matches).
pub fn translate(
    container: &[u8],
    assumed: Assumptions,
) -> Result<(HostShader, Option<Stats>), ShaderError> {
    struct Restore(Option<(Assumptions, Vec<([u8; 32], Stats)>)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            MADE.set(self.0.take());
        }
    }
    let _restore = Restore(MADE.replace(Some((assumed, Vec::new()))));
    let shader = crate::emit::translate(container)?;
    let made = MADE.take().map(|(_, made)| made).unwrap_or_default();
    let key = *blake3::hash(&shader.dxil).as_bytes();
    let stats = made
        .into_iter()
        .rev()
        .find(|(k, _)| *k == key)
        .map(|(_, s)| s);
    Ok((shader, stats))
}

impl Module {
    pub(crate) fn stats(&self, assumed: Assumptions) -> Stats {
        let written = self.live();
        let order = self.postorder();
        let found = self.divergence(assumed, &written);
        let mut stats = Stats {
            blocks: order.len() as u32,
            ..Stats::default()
        };
        stats.divergence.branches = found.branches;
        stats.divergence.phis = found.phis;
        stats.divergence.loads = found.loads;
        for &b in &order {
            let block = &self.blocks[b];
            for &i in block
                .phis
                .iter()
                .filter(|&&i| written[i as usize])
                .chain(&block.body)
            {
                let op = &self.insts[i as usize].op;
                *stats.kinds.entry(kind(op)).or_default() += 1;
                if let Op::Call(f, args) = op {
                    *stats.calls.entry(self.callee(*f, args)).or_default() += 1;
                }
                let values = if found.per_lane[i as usize] {
                    &mut stats.divergence.divergent
                } else {
                    &mut stats.divergence.uniform
                };
                match self.value_class(i) {
                    Some(INT) => values.int += 1,
                    Some(FLOAT) => values.float += 1,
                    Some(BOOL) => values.bool += 1,
                    Some(_) => values.other += 1,
                    None => {}
                }
            }
        }
        stats.max_live = self.max_live(&order, &written, &found.per_lane);
        stats
    }

    /// The blocks reached from the entry, each after the blocks it leads to
    /// (back edges aside).
    fn postorder(&self) -> Vec<usize> {
        let mut order = Vec::new();
        if self.blocks.is_empty() {
            return order;
        }
        let mut seen = vec![false; self.blocks.len()];
        let mut stack = vec![(0usize, 0usize)];
        seen[0] = true;
        while let Some(top) = stack.last_mut() {
            let (b, k) = *top;
            top.1 += 1;
            match self.successors(b).get(k) {
                Some(&s) if !seen[s] => {
                    seen[s] = true;
                    stack.push((s, 0));
                }
                Some(_) => {}
                None => {
                    order.push(b);
                    stack.pop();
                }
            }
        }
        order
    }

    fn callee(&self, f: u32, args: &[V]) -> String {
        let name = self.funcs[f as usize].name.as_str();
        let name = name.strip_prefix("dx.op.").unwrap_or(name);
        match args.first().and_then(|&a| self.int_value(a)) {
            Some(opcode) => format!("{name}#{opcode}"),
            None => name.to_owned(),
        }
    }

    fn value_class(&self, i: u32) -> Option<usize> {
        match self.types[self.insts[i as usize].ty.0 as usize] {
            TypeDef::Void => None,
            TypeDef::Int(1) => Some(BOOL),
            TypeDef::Int(_) => Some(INT),
            TypeDef::Float | TypeDef::Double => Some(FLOAT),
            _ => Some(OTHER),
        }
    }

    /// A backward liveness over the blocks of `order`: a value is alive
    /// from the instruction that makes it to the last that reads it, a
    /// join's operand to the end of the block it comes from. An estimate of
    /// the registers a compiler needs, before it schedules or folds
    /// anything. `per_lane`: the values the divergence analysis found
    /// divergent, which but lane conditions count as vector registers.
    fn max_live(&self, order: &[usize], written: &[bool], per_lane: &[bool]) -> Live {
        // Values by a dense number: bit sets of that many bits per block.
        // A value's class is its type, and 4 more where a vector holds it.
        let mut number = vec![u32::MAX; self.insts.len()];
        let mut classes = Vec::new();
        for &b in order {
            let block = &self.blocks[b];
            for &i in block
                .phis
                .iter()
                .filter(|&&i| written[i as usize])
                .chain(&block.body)
            {
                if let Some(class) = self.value_class(i) {
                    number[i as usize] = classes.len() as u32;
                    let vector = per_lane[i as usize] && class != BOOL;
                    classes.push(class + 4 * usize::from(vector));
                }
            }
        }
        let value = |v: V| match v {
            V::Inst(i) if number[i as usize] != u32::MAX => Some(number[i as usize] as usize),
            _ => None,
        };
        // What the joins of a block's successors read from it.
        let mut joined: Vec<Vec<usize>> = vec![Vec::new(); self.blocks.len()];
        for &b in order {
            for &phi in self.blocks[b].phis.iter().filter(|&&i| written[i as usize]) {
                let Op::Phi(incoming) = &self.insts[phi as usize].op else {
                    continue;
                };
                for &(v, from) in incoming {
                    joined[from].extend(value(v));
                }
            }
        }
        let words = classes.len().div_ceil(64);
        let mut live_in = vec![vec![0u64; words]; self.blocks.len()];
        let mut max = Live::default();
        // To a fixed point without counting, then once more counting.
        let mut counting = false;
        loop {
            let mut changed = false;
            for &b in order {
                let mut live = vec![0u64; words];
                for &s in self.successors(b).iter() {
                    for (w, from) in live.iter_mut().zip(&live_in[s]) {
                        *w |= from;
                    }
                }
                for &v in &joined[b] {
                    live[v / 64] |= 1 << (v % 64);
                }
                if let Some(Term::CondBr(c, ..)) = self.blocks[b].term
                    && let Some(v) = value(c)
                {
                    live[v / 64] |= 1 << (v % 64);
                }
                let mut alive = [0u32; 8];
                if counting {
                    for (w, &bits) in live.iter().enumerate() {
                        let mut bits = bits;
                        while bits != 0 {
                            alive[classes[w * 64 + bits.trailing_zeros() as usize]] += 1;
                            bits &= bits - 1;
                        }
                    }
                    peak(&mut max, &alive);
                }
                for &i in self.blocks[b].body.iter().rev() {
                    if let Some(v) = value(V::Inst(i))
                        && live[v / 64] >> (v % 64) & 1 != 0
                    {
                        live[v / 64] &= !(1 << (v % 64));
                        alive[classes[v]] = alive[classes[v]].saturating_sub(1);
                    }
                    for_each_operand(&self.insts[i as usize].op, |operand| {
                        if let Some(v) = value(operand)
                            && live[v / 64] >> (v % 64) & 1 == 0
                        {
                            live[v / 64] |= 1 << (v % 64);
                            alive[classes[v]] += 1;
                        }
                    });
                    if counting {
                        peak(&mut max, &alive);
                    }
                }
                for &phi in &self.blocks[b].phis {
                    if let Some(v) = value(V::Inst(phi)) {
                        live[v / 64] &= !(1 << (v % 64));
                    }
                }
                if live != live_in[b] {
                    live_in[b] = live;
                    changed = true;
                }
            }
            if counting {
                break;
            }
            counting = !changed;
        }
        max
    }
}

fn peak(max: &mut Live, alive: &[u32; 8]) {
    let (scalar, vector) = alive.split_at(4);
    let of = |class: usize| scalar[class] + vector[class];
    let now = [
        (&mut max.int, of(INT)),
        (&mut max.float, of(FLOAT)),
        (&mut max.bool, of(BOOL)),
        (&mut max.other, of(OTHER)),
        (&mut max.scalar, scalar.iter().sum()),
        (&mut max.vector, vector.iter().sum()),
        (&mut max.total, alive.iter().sum()),
    ];
    for (most, n) in now {
        *most = (*most).max(n);
    }
}

fn kind(op: &Op) -> &'static str {
    match op {
        Op::Bin(..) => "binary",
        Op::Cast(..) => "cast",
        Op::Cmp(..) => "compare",
        Op::Select(..) => "select",
        Op::Extract(..) => "extract",
        Op::Call(..) => "call",
        Op::Phi(..) => "phi",
        Op::Gep(..) => "gep",
        Op::Load(..) => "load",
        Op::Store(..) => "store",
        Op::AtomicRmw(..) | Op::CmpXchg(..) => "atomic",
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Attr, Bin, pred};
    use super::*;

    /// A loop that counts to a bound read before it, then a use of the
    /// count and of a value made before the loop:
    ///
    /// ```text
    /// entry: a = f(0, 1); n = f(1, 1); x = float(a)      -> head
    /// head:  i = phi [0, entry] [j, head]; j = i + 1; c = j < n
    ///        -> head | exit
    /// exit:  y = float(j); f(a, j); g(x, y)
    /// ```
    fn counted_loop() -> Module {
        let mut m = Module::default();
        let (i32t, float, void) = (m.int(32), m.float(), m.void());
        let fty = m.func_ty(i32t, vec![i32t, i32t]);
        let f = m.function("dx.op.binary.i32", fty, Some(Attr::ReadNone), false);
        let gty = m.func_ty(void, vec![float, float]);
        let g = m.function("dx.op.sink", gty, Some(Attr::NoUnwind), false);
        let main_ty = m.func_ty(void, vec![]);
        m.function("main", main_ty, None, true);
        let (entry, head, exit) = (m.new_block(), m.new_block(), m.new_block());
        let (zero, one) = (m.i32(0), m.i32(1));
        let a = m.call(entry, f, vec![zero, one]);
        let n = m.call(entry, f, vec![one, one]);
        let x = m.cast(entry, super::super::Cast::UiToFp, a, float);
        m.terminate(entry, Term::Br(head));
        let i = m.phi(head, i32t);
        let j = m.bin(head, Bin::Add, i, one);
        let c = m.cmp(head, pred::SLT, j, n);
        m.set_phi(i, vec![(zero, entry), (j, head)]);
        m.terminate(head, Term::CondBr(c, head, exit));
        let y = m.cast(exit, super::super::Cast::UiToFp, j, float);
        m.call(exit, f, vec![a, j]);
        m.call(exit, g, vec![x, y]);
        m.terminate(exit, Term::Ret);
        m
    }

    #[test]
    fn instructions_are_counted_by_kind_and_callee() {
        let stats = counted_loop().stats(Assumptions::default());
        assert_eq!(stats.blocks, 3);
        let kinds: Vec<_> = stats.kinds.iter().map(|(k, n)| (*k, *n)).collect();
        assert_eq!(
            kinds,
            [
                ("binary", 1),
                ("call", 4),
                ("cast", 2),
                ("compare", 1),
                ("phi", 1)
            ]
        );
        let calls: Vec<_> = stats.calls.iter().map(|(k, n)| (k.as_str(), *n)).collect();
        assert_eq!(
            calls,
            [
                ("binary.i32", 1),
                ("binary.i32#0", 1),
                ("binary.i32#1", 1),
                ("sink", 1)
            ]
        );
    }

    /// In the loop `a`, `n` and the count are alive as integers, `x` as a
    /// float and, at its end, the condition: after `c = j < n` the values
    /// alive are a, n, j, x and c. In the exit, x and y are alive together.
    #[test]
    fn values_alive_at_once_are_counted_by_class() {
        let live = counted_loop().stats(Assumptions::default()).max_live;
        assert_eq!(
            live,
            Live {
                total: 5,
                int: 3,
                float: 2,
                bool: 1,
                other: 0,
                scalar: 5,
                vector: 0
            }
        );
    }

    /// `t = threadId(); u = f(1, 1); c = t < u; x = float(t); y = float(u);
    /// s = c ? x : y; g(s, y)`: what follows from the thread's id is each
    /// lane's own, in a vector but the condition, a lane mask. Alive at
    /// once: c, x and u (two scalars, one vector).
    #[test]
    fn values_are_split_by_the_register_predicted() {
        let mut m = Module::default();
        let (i32t, float, void) = (m.int(32), m.float(), m.void());
        let fty = m.func_ty(i32t, vec![i32t, i32t]);
        let f = m.function("dx.op.binary.i32", fty, Some(Attr::ReadNone), false);
        let id_ty = m.func_ty(i32t, vec![i32t]);
        let id = m.function("dx.op.threadId.i32", id_ty, Some(Attr::ReadNone), false);
        let gty = m.func_ty(void, vec![float, float]);
        let g = m.function("dx.op.sink", gty, Some(Attr::NoUnwind), false);
        let entry = m.new_block();
        let one = m.i32(1);
        let t = m.call(entry, id, vec![one]);
        let u = m.call(entry, f, vec![one, one]);
        let c = m.cmp(entry, pred::SLT, t, u);
        let x = m.cast(entry, super::super::Cast::UiToFp, t, float);
        let y = m.cast(entry, super::super::Cast::UiToFp, u, float);
        let s = m.select(entry, c, x, y);
        m.call(entry, g, vec![s, y]);
        m.terminate(entry, Term::Ret);
        let stats = m.stats(Assumptions::default());
        let values = |int, float, bool| Values {
            int,
            float,
            bool,
            other: 0,
        };
        assert_eq!(stats.divergence.uniform, values(1, 1, 0));
        assert_eq!(stats.divergence.divergent, values(1, 2, 1));
        assert_eq!(
            stats.max_live,
            Live {
                total: 3,
                int: 2,
                float: 2,
                bool: 1,
                other: 0,
                scalar: 2,
                vector: 1
            }
        );
    }

    #[test]
    fn a_join_nothing_reads_keeps_nothing_alive() {
        let mut m = Module::default();
        let (i32t, void) = (m.int(32), m.void());
        let fty = m.func_ty(i32t, vec![i32t, i32t]);
        let f = m.function("dx.op.binary.i32", fty, Some(Attr::ReadNone), false);
        let main_ty = m.func_ty(void, vec![]);
        m.function("main", main_ty, None, true);
        let (entry, next) = (m.new_block(), m.new_block());
        let one = m.i32(1);
        let a = m.call(entry, f, vec![one, one]);
        m.terminate(entry, Term::Br(next));
        let unread = m.phi(next, i32t);
        m.set_phi(unread, vec![(a, entry)]);
        m.terminate(next, Term::Ret);
        let stats = m.stats(Assumptions::default());
        assert_eq!(stats.kinds.get("phi"), None);
        assert_eq!(stats.max_live, Live::default());
    }

    #[test]
    fn counts_are_kept_only_for_a_translation_that_asks() {
        let m = counted_loop();
        note(&m, b"container");
        assert!(MADE.with_borrow(|made| made.is_none()));
        assert!(translate(b"not a container", Assumptions::default()).is_err());
        assert!(MADE.with_borrow(|made| made.is_none()));
    }
}
