//! What each event must wait for when threads replay apart.
//!
//! Four rules give the edges, each from an earlier event to a later one:
//! program order on a thread; hazards on objects (a call that changes an
//! object, such as recording into a list, closing, executing on a queue,
//! signalling a fence or destroying, against every other call naming it);
//! hazards on title memory (read after write, write after read, write
//! after write, by address range), where a submission carries what its
//! lists' commands read and write on the GPU; and fences. Queues are run in
//! the global order as the layer runs them, holding what follows a wait
//! for a value not reached. What each queue's work needed is a vector
//! clock over the threads and the queues: per thread the last event it
//! could not run before, per queue the last work run there first. A title's
//! wait on the CPU for a value then waits for the clock of the signal that
//! reached it, and a queue's wait for a value already reached when it was
//! called, for the same.

use std::collections::{BTreeMap, HashMap, VecDeque};

use crate::event::{Command, ObjectId, Op, Trace};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Why {
    Program,
    Object,
    Memory,
    Fence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Object(ObjectId),
    Memory { start: u64, end: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Access {
    pub key: Key,
    pub write: bool,
    /// Made by the GPU when a submission's lists run.
    pub gpu: bool,
}

impl Access {
    pub fn conflicts(&self, other: &Access) -> bool {
        (self.write || other.write)
            && match (self.key, other.key) {
                (Key::Object(a), Key::Object(b)) => a == b,
                (Key::Memory { start: a, end: b }, Key::Memory { start: c, end: d }) => {
                    a < d && c < b
                }
                _ => false,
            }
    }
}

/// Per thread (by its place in [`Deps::threads`]) the last event needed,
/// then per queue (by its place in [`Deps::queues`]) the last submission,
/// signal or wait run there, by the event that made it.
pub type Frontier = Vec<Option<usize>>;

fn join(into: &mut Frontier, other: &Frontier) {
    for (a, b) in into.iter_mut().zip(other) {
        *a = (*a).max(*b);
    }
}

/// A submission as the queues ran it: `done` is what its work needed, or
/// `None` if its queue never got to it.
#[derive(Clone, Debug)]
pub struct Execution {
    pub event: usize,
    pub queue: ObjectId,
    pub done: Option<Frontier>,
}

#[derive(Clone, Debug)]
pub struct Deps {
    pub threads: Vec<u32>,
    pub queues: Vec<ObjectId>,
    /// Per event, its thread's place in `threads`.
    pub slot: Vec<usize>,
    /// Per event, the earlier events it waits for, by index.
    pub preds: Vec<Vec<(usize, Why)>>,
    /// Per event, what is ordered before it (itself for its own thread).
    pub clocks: Vec<Frontier>,
    pub accesses: Vec<Vec<Access>>,
    pub executions: Vec<Execution>,
    /// Waits on the CPU for a value not reached when they were made.
    pub unreached: Vec<usize>,
    /// Events left in a queue at the end: what follows a wait never met.
    pub stuck: Vec<usize>,
}

impl Deps {
    pub fn build(trace: &Trace) -> Deps {
        Builder::new(trace).run()
    }

    /// Whether `a` happens before `b` in every replay that keeps the edges.
    pub fn ordered(&self, a: usize, b: usize) -> bool {
        a == b || self.clocks[b][self.slot[a]].is_some_and(|last| last >= a)
    }

    /// Whether the queues ran `x` before what `clock` stands for, in every
    /// replay that keeps the edges.
    pub fn ran_before(&self, x: &Execution, clock: &Frontier) -> bool {
        let slot = self.threads.len() + self.queues.iter().position(|&q| q == x.queue).unwrap_or(0);
        x.done.is_some() && clock[slot].is_some_and(|last| last >= x.event)
    }
}

#[derive(Clone, Default)]
struct Hazard {
    write: Option<usize>,
    /// The last read per thread since the write: a later write orders after
    /// each, and program order after the thread's earlier ones.
    reads: Vec<(usize, usize)>,
}

impl Hazard {
    fn access(&mut self, event: usize, slot: usize, write: bool, deps: &mut Vec<usize>) {
        deps.extend(self.write);
        if !write {
            match self.reads.iter_mut().find(|r| r.0 == slot) {
                Some(r) => r.1 = event,
                None => self.reads.push((slot, event)),
            }
            return;
        }
        deps.extend(self.reads.iter().map(|r| r.1));
        self.write = Some(event);
        self.reads.clear();
    }
}

struct Segment {
    end: u64,
    hazard: Hazard,
}

#[derive(Clone, Copy)]
enum Item {
    Execute,
    Signal { fence: ObjectId, value: u64 },
    Wait { fence: ObjectId, value: u64 },
    Present,
}

#[derive(Default)]
struct Queue {
    pending: VecDeque<(usize, Item)>,
    last: Frontier,
}

struct Builder<'a> {
    trace: &'a Trace,
    deps: Deps,
    objects: HashMap<ObjectId, Hazard>,
    memory: BTreeMap<u64, Segment>,
    lists: HashMap<ObjectId, Vec<Command>>,
    queues: BTreeMap<ObjectId, Queue>,
    /// Per fence, the values reached in the order they were, with what
    /// reaching each needed.
    fences: HashMap<ObjectId, Vec<(u64, Frontier)>>,
    execution_of: HashMap<usize, usize>,
    /// The clock of the signal that met the current event's wait.
    met: Option<Frontier>,
}

impl<'a> Builder<'a> {
    fn new(trace: &'a Trace) -> Self {
        let threads = trace.threads();
        let slot = trace
            .events
            .iter()
            .map(|e| threads.iter().position(|&t| t == e.thread).unwrap_or(0))
            .collect();
        let mut queues = Vec::new();
        for q in trace.events.iter().filter_map(|e| e.op.queue()) {
            if !queues.contains(&q) {
                queues.push(q);
            }
        }
        let n = trace.events.len();
        Self {
            trace,
            deps: Deps {
                threads,
                queues,
                slot,
                preds: vec![Vec::new(); n],
                clocks: Vec::with_capacity(n),
                accesses: Vec::with_capacity(n),
                executions: Vec::new(),
                unreached: Vec::new(),
                stuck: Vec::new(),
            },
            objects: HashMap::new(),
            memory: BTreeMap::new(),
            lists: HashMap::new(),
            queues: BTreeMap::new(),
            fences: HashMap::new(),
            execution_of: HashMap::new(),
            met: None,
        }
    }

    fn width(&self) -> usize {
        self.deps.threads.len() + self.deps.queues.len()
    }

    fn queue_slot(&self, queue: ObjectId) -> usize {
        self.deps.threads.len()
            + self
                .deps
                .queues
                .iter()
                .position(|&q| q == queue)
                .expect("a queue of the trace")
    }

    fn run(mut self) -> Deps {
        let mut last_on_thread = vec![None; self.deps.threads.len()];
        for e in 0..self.trace.events.len() {
            let slot = self.deps.slot[e];
            if let Some(prev) = last_on_thread[slot].replace(e) {
                self.deps.preds[e].push((prev, Why::Program));
            }
            let accesses = self.accesses(e);
            for access in &accesses {
                self.hazard(e, access);
            }
            self.deps.accesses.push(accesses);
            self.waits(e);
            let preds = &mut self.deps.preds[e];
            preds.sort_unstable();
            preds.dedup_by_key(|p| p.0);
            let clock = self.clock_of(e);
            self.deps.clocks.push(clock);
            self.queue_effects(e);
        }
        self.deps.stuck = self
            .queues
            .values()
            .flat_map(|q| q.pending.iter().map(|p| p.0))
            .collect();
        self.deps.stuck.sort_unstable();
        self.deps
    }

    fn clock_of(&mut self, e: usize) -> Frontier {
        let mut clock = self.met.take().unwrap_or_else(|| vec![None; self.width()]);
        for &(p, _) in &self.deps.preds[e] {
            join(&mut clock, &self.deps.clocks[p]);
        }
        clock[self.deps.slot[e]] = Some(e);
        clock
    }

    fn accesses(&mut self, e: usize) -> Vec<Access> {
        let object = |id, write| Access {
            key: Key::Object(id),
            write,
            gpu: false,
        };
        let memory = |start: u64, len: u64, write| Access {
            key: Key::Memory {
                start,
                end: start.saturating_add(len),
            },
            write,
            gpu: false,
        };
        let page = self.trace.page_size() as u64;
        match &self.trace.events[e].op {
            Op::Map { address, size } | Op::Unmap { address, size } => {
                vec![memory(*address, *size, true)]
            }
            Op::MemoryWrite { address, pages } => {
                vec![memory(*address, pages.len() as u64 * page, true)]
            }
            Op::DescriptorWrite { address, record } => {
                vec![memory(*address, record.len() as u64, true)]
            }
            Op::Hook { address, len, .. } => vec![memory(*address, *len, false)],
            Op::Record { list, command } => {
                self.lists.entry(*list).or_default().push(command.clone());
                let mut all = vec![object(*list, true)];
                all.extend(command.objects().into_iter().map(|o| object(o, false)));
                if let Command::SetTable { address, len, .. } = command {
                    all.push(memory(*address, u64::from(*len), false));
                }
                all
            }
            Op::Reset { list } => {
                self.lists.insert(*list, Vec::new());
                vec![object(*list, true)]
            }
            Op::Execute { queue, lists } => {
                let mut all = vec![object(*queue, true)];
                for list in lists {
                    all.push(object(*list, false));
                    let commands = self.lists.get(list).map_or(&[][..], Vec::as_slice);
                    all.extend(commands.iter().flat_map(gpu_accesses));
                }
                all
            }
            Op::Signal { queue, fence, .. } => vec![object(*queue, true), object(*fence, true)],
            Op::Wait { queue, fence, .. } => vec![object(*queue, true), object(*fence, false)],
            Op::CpuSignal { fence, .. } => vec![object(*fence, true)],
            Op::CpuWait { fence, .. } => vec![object(*fence, false)],
            op => {
                let mut all: Vec<Access> = op.used().into_iter().map(|o| object(o, true)).collect();
                all.extend(op.created().map(|(o, _)| object(o, true)));
                all
            }
        }
    }

    fn hazard(&mut self, e: usize, access: &Access) {
        let slot = self.deps.slot[e];
        let mut found = Vec::new();
        let why = match access.key {
            Key::Object(id) => {
                self.objects
                    .entry(id)
                    .or_default()
                    .access(e, slot, access.write, &mut found);
                Why::Object
            }
            Key::Memory { start, end } => {
                self.memory_access(start, end, e, slot, access.write, &mut found);
                Why::Memory
            }
        };
        let preds = &mut self.deps.preds[e];
        preds.extend(found.into_iter().filter(|&p| p != e).map(|p| (p, why)));
    }

    fn memory_access(
        &mut self,
        start: u64,
        end: u64,
        e: usize,
        slot: usize,
        write: bool,
        deps: &mut Vec<usize>,
    ) {
        if start >= end {
            return;
        }
        self.split(start);
        self.split(end);
        let mut gaps = Vec::new();
        let mut at = start;
        for (&s, seg) in self.memory.range(start..end) {
            if s > at {
                gaps.push((at, s));
            }
            at = seg.end;
        }
        if at < end {
            gaps.push((at, end));
        }
        for (s, end) in gaps {
            self.memory.insert(
                s,
                Segment {
                    end,
                    hazard: Hazard::default(),
                },
            );
        }
        for seg in self.memory.range_mut(start..end).map(|(_, seg)| seg) {
            seg.hazard.access(e, slot, write, deps);
        }
    }

    fn split(&mut self, at: u64) {
        let Some((&start, seg)) = self.memory.range(..at).next_back() else {
            return;
        };
        if seg.end <= at {
            return;
        }
        let tail = Segment {
            end: seg.end,
            hazard: seg.hazard.clone(),
        };
        self.memory.get_mut(&start).expect("the segment found").end = at;
        self.memory.insert(at, tail);
    }

    /// A wait for a value already reached waits for what reaching it
    /// needed.
    fn waits(&mut self, e: usize) {
        let (Op::CpuWait { fence, value } | Op::Wait { fence, value, .. }) =
            self.trace.events[e].op
        else {
            return;
        };
        let Some(needs) = self.reached(fence, value) else {
            if matches!(self.trace.events[e].op, Op::CpuWait { .. }) {
                self.deps.unreached.push(e);
            }
            return;
        };
        let (thread, threads) = (self.deps.slot[e], self.deps.threads.len());
        let preds = &mut self.deps.preds[e];
        for (slot, need) in needs.iter().enumerate().take(threads) {
            if let Some(n) = *need
                && slot != thread
                && n < e
            {
                preds.push((n, Why::Fence));
            }
        }
        self.met = Some(needs);
    }

    fn queue_effects(&mut self, e: usize) {
        match self.trace.events[e].op {
            Op::CreateFence { fence, initial } => {
                self.fences
                    .insert(fence, vec![(initial, vec![None; self.width()])]);
            }
            Op::CpuSignal { fence, value } => {
                let own = self.deps.clocks[e].clone();
                self.fences.entry(fence).or_default().push((value, own));
                self.pump();
            }
            Op::Wait {
                queue,
                fence,
                value,
            } => self.enqueue(queue, e, Item::Wait { fence, value }),
            Op::Signal {
                queue,
                fence,
                value,
            } => self.enqueue(queue, e, Item::Signal { fence, value }),
            Op::Execute { queue, .. } => {
                self.execution_of.insert(e, self.deps.executions.len());
                self.deps.executions.push(Execution {
                    event: e,
                    queue,
                    done: None,
                });
                self.enqueue(queue, e, Item::Execute);
            }
            Op::Present { queue } => self.enqueue(queue, e, Item::Present),
            _ => {}
        }
    }

    fn reached(&self, fence: ObjectId, value: u64) -> Option<Frontier> {
        self.fences
            .get(&fence)?
            .iter()
            .find(|r| r.0 >= value)
            .map(|r| r.1.clone())
    }

    fn enqueue(&mut self, queue: ObjectId, e: usize, item: Item) {
        let n = self.width();
        let q = self.queues.entry(queue).or_insert_with(|| Queue {
            pending: VecDeque::new(),
            last: vec![None; n],
        });
        q.pending.push_back((e, item));
        self.pump();
    }

    /// Runs every queue as far as it can, until none moves.
    fn pump(&mut self) {
        loop {
            let mut moved = false;
            let ids: Vec<ObjectId> = self.queues.keys().copied().collect();
            for id in ids {
                while self.step(id) {
                    moved = true;
                }
            }
            if !moved {
                return;
            }
        }
    }

    fn step(&mut self, id: ObjectId) -> bool {
        let Some(&(e, item)) = self.queues[&id].pending.front() else {
            return false;
        };
        let mut needs = self.queues[&id].last.clone();
        join(&mut needs, &self.deps.clocks[e]);
        needs[self.queue_slot(id)] = Some(e);
        match item {
            Item::Wait { fence, value } => {
                let Some(met) = self.reached(fence, value) else {
                    return false;
                };
                join(&mut needs, &met);
            }
            Item::Signal { fence, value } => self
                .fences
                .entry(fence)
                .or_default()
                .push((value, needs.clone())),
            Item::Execute => {
                let x = self.execution_of[&e];
                self.deps.executions[x].done = Some(needs.clone());
            }
            Item::Present => {}
        }
        let q = self.queues.get_mut(&id).expect("the queue stepped");
        q.pending.pop_front();
        q.last = needs;
        true
    }
}

/// What a recorded command reads and writes when its list runs.
pub fn gpu_accesses(command: &Command) -> Vec<Access> {
    let memory = |start: u64, len: u64, write| Access {
        key: Key::Memory {
            start,
            end: start.saturating_add(len),
        },
        write,
        gpu: true,
    };
    let mut all: Vec<Access> = command
        .objects()
        .into_iter()
        .map(|o| Access {
            key: Key::Object(o),
            write: false,
            gpu: true,
        })
        .collect();
    match *command {
        Command::SetView { address, len, .. } => all.push(memory(address, u64::from(len), false)),
        Command::CopyMemory { dst, src, len } => {
            all.push(memory(src, len, false));
            all.push(memory(dst, len, true));
        }
        Command::WriteValue { address, .. } => all.push(memory(address, 8, true)),
        _ => {}
    }
    all
}
