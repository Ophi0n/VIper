//! A layer that does nothing but keep the state a trace changes and say
//! what its work saw: title memory, objects, lists, fences and queues run
//! as the layer runs them (a queue holds what follows a wait for a value
//! not reached). Each draw, dispatch, copy and value write leaves a digest
//! of what it read; a replay is right when its digests are the serial
//! replay's. It also checks, as each event comes, that the events it
//! depends on came first, and that nothing comes in a state that could not
//! happen (a list recorded once closed, a fence waited for ahead of its
//! value, an object named once destroyed).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::deps::Deps;
use crate::event::{Command, Event, ObjectId, Op, PageStore, Trace};
use crate::replay::Backend;

pub type Digest = [u8; 32];

/// What one piece of work saw: the event that submitted it (or the hook),
/// its command among the submission's lists (`u32::MAX` for a hook).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    pub event: usize,
    pub command: u32,
    pub digest: Digest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    Dependency { event: usize, pred: usize },
    FenceNotReached { event: usize },
    ListState { event: usize },
    DeadObject { event: usize, object: ObjectId },
    Stuck { event: usize },
}

#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub work: Vec<Work>,
    pub violations: Vec<Violation>,
    /// The events in the order they were applied.
    pub order: Vec<usize>,
}

/// Title memory by page, zero where never written.
#[derive(Clone, Debug)]
pub struct Memory {
    page: u64,
    pages: BTreeMap<u64, Box<[u8]>>,
}

impl Memory {
    pub fn new(page: usize) -> Self {
        Self {
            page: page as u64,
            pages: BTreeMap::new(),
        }
    }

    pub fn write(&mut self, address: u64, bytes: &[u8]) {
        let mut at = address;
        let mut rest = bytes;
        while !rest.is_empty() {
            let offset = (at % self.page) as usize;
            let n = rest.len().min(self.page as usize - offset);
            let page = self.page as usize;
            let p = self
                .pages
                .entry(at / self.page)
                .or_insert_with(|| vec![0; page].into());
            p[offset..offset + n].copy_from_slice(&rest[..n]);
            at += n as u64;
            rest = &rest[n..];
        }
    }

    pub fn read(&self, address: u64, len: u64) -> Vec<u8> {
        let mut out = vec![0; len as usize];
        let mut at = address;
        let mut filled = 0;
        while filled < out.len() {
            let offset = (at % self.page) as usize;
            let n = (out.len() - filled).min(self.page as usize - offset);
            if let Some(p) = self.pages.get(&(at / self.page)) {
                out[filled..filled + n].copy_from_slice(&p[offset..offset + n]);
            }
            at += n as u64;
            filled += n;
        }
        out
    }

    /// Back to zero, as a fresh mapping or an unmapped range reads.
    pub fn clear(&mut self, address: u64, len: u64) {
        let (first, end) = (address.div_ceil(self.page), (address + len) / self.page);
        let whole: Vec<u64> = self
            .pages
            .range(first..end.max(first))
            .map(|(&k, _)| k)
            .collect();
        for k in whole {
            self.pages.remove(&k);
        }
        let edge = |from: u64, to: u64, memory: &mut Self| {
            if from < to {
                memory.write(from, &vec![0; (to - from) as usize]);
            }
        };
        edge(address, (first * self.page).min(address + len), self);
        edge((end * self.page).max(address), address + len, self);
    }

    /// The pages written, by address, whole.
    pub fn pages(&self) -> impl Iterator<Item = (u64, &[u8])> + '_ {
        self.pages.iter().map(|(&k, p)| (k * self.page, &p[..]))
    }
}

#[derive(Clone, Debug)]
struct Recorded {
    command: Command,
    /// For a table, the descriptors as they were when it was recorded.
    table: Option<Digest>,
}

#[derive(Clone, Debug)]
struct List {
    closed: bool,
    commands: Vec<Recorded>,
}

#[derive(Clone, Debug)]
enum Item {
    Execute(Vec<Vec<Recorded>>),
    Signal { fence: ObjectId, value: u64 },
    Wait { fence: ObjectId, value: u64 },
    Present,
}

#[derive(Clone, Debug)]
struct State {
    memory: Memory,
    mappings: BTreeMap<u64, u64>,
    /// Live objects and the event that created each.
    alive: HashMap<ObjectId, usize>,
    programs: HashMap<ObjectId, u64>,
    lists: HashMap<ObjectId, List>,
    fences: HashMap<ObjectId, u64>,
    queues: BTreeMap<ObjectId, VecDeque<(usize, Item)>>,
    work: Vec<Work>,
    violations: Vec<Violation>,
    order: Vec<usize>,
}

pub struct Mock<'a> {
    trace: &'a Trace,
    deps: &'a Deps,
    applied: Vec<AtomicBool>,
    state: Mutex<State>,
    jitter: bool,
}

/// The state a window opens on: what a trimmed trace sets up first.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub mappings: Vec<(u64, u64)>,
    pub memory: Memory,
    /// The events that created the live objects, in order.
    pub created: Vec<usize>,
    pub fences: HashMap<ObjectId, u64>,
    /// Live lists: whether closed, and what they hold.
    pub lists: Vec<(ObjectId, bool, Vec<Command>)>,
    /// No queue holds work.
    pub idle: bool,
}

impl<'a> Mock<'a> {
    pub fn new(trace: &'a Trace, deps: &'a Deps) -> Self {
        Self {
            trace,
            deps,
            applied: (0..trace.events.len())
                .map(|_| AtomicBool::new(false))
                .collect(),
            state: Mutex::new(State {
                memory: Memory::new(trace.page_size()),
                mappings: BTreeMap::new(),
                alive: HashMap::new(),
                programs: HashMap::new(),
                lists: HashMap::new(),
                fences: HashMap::new(),
                queues: BTreeMap::new(),
                work: Vec::new(),
                violations: Vec::new(),
                order: Vec::new(),
            }),
            jitter: false,
        }
    }

    /// Yields the thread before some events, so parallel replays try more
    /// orders.
    pub fn with_jitter(mut self) -> Self {
        self.jitter = true;
        self
    }

    pub fn finish(self) -> Outcome {
        let mut state = self.state.into_inner().unwrap_or_else(|e| e.into_inner());
        let stuck: Vec<usize> = state
            .queues
            .values()
            .flat_map(|q| q.iter().map(|p| p.0))
            .collect();
        state
            .violations
            .extend(stuck.into_iter().map(|event| Violation::Stuck { event }));
        state.work.sort_by_key(|w| (w.event, w.command));
        Outcome {
            work: state.work,
            violations: state.violations,
            order: state.order,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let mut created: Vec<usize> = state.alive.values().copied().collect();
        created.sort_unstable();
        let mut lists: Vec<(ObjectId, bool, Vec<Command>)> = state
            .lists
            .iter()
            .filter(|(id, _)| state.alive.contains_key(id))
            .map(|(&id, l)| {
                (
                    id,
                    l.closed,
                    l.commands.iter().map(|r| r.command.clone()).collect(),
                )
            })
            .collect();
        lists.sort_by_key(|l| state.alive[&l.0]);
        Snapshot {
            mappings: state
                .mappings
                .iter()
                .map(|(&a, &end)| (a, end - a))
                .collect(),
            memory: state.memory.clone(),
            created,
            fences: state.fences.clone(),
            lists,
            idle: state.queues.values().all(VecDeque::is_empty),
        }
    }
}

impl Backend for Mock<'_> {
    fn apply(&self, index: usize, event: &Event) {
        if self.jitter && blake3::hash(&index.to_le_bytes()).as_bytes()[0].is_multiple_of(3) {
            std::thread::yield_now();
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for &(pred, _) in &self.deps.preds[index] {
            if !self.applied[pred].load(Ordering::Acquire) {
                state
                    .violations
                    .push(Violation::Dependency { event: index, pred });
            }
        }
        state.apply(index, &event.op, &self.trace.pages);
        state.order.push(index);
        self.applied[index].store(true, Ordering::Release);
    }
}

impl State {
    fn apply(&mut self, e: usize, op: &Op, store: &PageStore) {
        for object in op.used() {
            if !self.alive.contains_key(&object) {
                self.violations
                    .push(Violation::DeadObject { event: e, object });
            }
        }
        match op {
            Op::Map { address, size } => {
                self.mappings.insert(*address, address + size);
                self.memory.clear(*address, *size);
            }
            Op::Unmap { address, size } => {
                self.mappings.remove(address);
                self.memory.clear(*address, *size);
            }
            Op::MemoryWrite { address, pages } => {
                for (i, &page) in pages.iter().enumerate() {
                    let bytes = store.get(page).unwrap_or_default();
                    self.memory
                        .write(address + (i * store.page_size()) as u64, bytes);
                }
            }
            Op::DescriptorWrite { address, record } => self.memory.write(*address, record),
            Op::CreateQueue { queue, .. } => {
                self.queues.entry(*queue).or_default();
            }
            Op::CreateFence { fence, initial } => {
                self.fences.insert(*fence, *initial);
            }
            Op::CreateList { list, .. } => {
                self.lists.insert(
                    *list,
                    List {
                        closed: false,
                        commands: Vec::new(),
                    },
                );
            }
            Op::CreatePipeline { pipeline, program } => {
                self.programs.insert(*pipeline, *program);
            }
            Op::CreateResource { .. } => {}
            Op::Destroy { object } => {
                self.alive.remove(object);
            }
            Op::Reset { list } => self.list(e, *list, true, |l| {
                *l = List {
                    closed: false,
                    commands: Vec::new(),
                }
            }),
            Op::Record { list, command } => {
                let table = match command {
                    Command::SetTable { address, len, .. } => {
                        Some(self.digest(*address, u64::from(*len)))
                    }
                    _ => None,
                };
                let recorded = Recorded {
                    command: command.clone(),
                    table,
                };
                self.list(e, *list, false, |l| l.commands.push(recorded));
            }
            Op::Close { list } => self.list(e, *list, false, |l| l.closed = true),
            Op::Execute { queue, lists } => {
                let mut taken = Vec::new();
                for list in lists {
                    match self.lists.get(list) {
                        Some(l) if l.closed => taken.push(l.commands.clone()),
                        _ => self.violations.push(Violation::ListState { event: e }),
                    }
                }
                self.enqueue(*queue, e, Item::Execute(taken));
            }
            Op::Signal {
                queue,
                fence,
                value,
            } => self.enqueue(
                *queue,
                e,
                Item::Signal {
                    fence: *fence,
                    value: *value,
                },
            ),
            Op::Wait {
                queue,
                fence,
                value,
            } => self.enqueue(
                *queue,
                e,
                Item::Wait {
                    fence: *fence,
                    value: *value,
                },
            ),
            Op::Present { queue } => self.enqueue(*queue, e, Item::Present),
            Op::CpuSignal { fence, value } => {
                let v = self.fences.entry(*fence).or_default();
                *v = (*v).max(*value);
                self.pump();
            }
            Op::CpuWait { fence, value } => {
                if self.fences.get(fence).copied().unwrap_or(0) < *value {
                    self.violations
                        .push(Violation::FenceNotReached { event: e });
                }
            }
            Op::Hook { address, len, .. } => {
                if *len > 0 {
                    let digest = self.digest(*address, *len);
                    self.work.push(Work {
                        event: e,
                        command: u32::MAX,
                        digest,
                    });
                }
            }
        }
        if let Some((object, _)) = op.created() {
            self.alive.insert(object, e);
        }
    }

    fn list(&mut self, e: usize, list: ObjectId, reset: bool, change: impl FnOnce(&mut List)) {
        let Some(l) = self.lists.get_mut(&list) else {
            return;
        };
        if l.closed != reset {
            self.violations.push(Violation::ListState { event: e });
        }
        change(l);
    }

    fn digest(&self, address: u64, len: u64) -> Digest {
        *blake3::hash(&self.memory.read(address, len)).as_bytes()
    }

    fn enqueue(&mut self, queue: ObjectId, e: usize, item: Item) {
        self.queues.entry(queue).or_default().push_back((e, item));
        self.pump();
    }

    fn pump(&mut self) {
        loop {
            let ids: Vec<ObjectId> = self.queues.keys().copied().collect();
            let mut moved = false;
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
        let Some((e, item)) = self.queues[&id].front().cloned() else {
            return false;
        };
        match item {
            Item::Wait { fence, value }
                if self.fences.get(&fence).copied().unwrap_or(0) < value =>
            {
                return false;
            }
            Item::Wait { .. } | Item::Present => {}
            Item::Signal { fence, value } => {
                let v = self.fences.entry(fence).or_default();
                *v = (*v).max(value);
            }
            Item::Execute(lists) => self.run(e, &lists),
        }
        self.queues
            .get_mut(&id)
            .expect("the queue stepped")
            .pop_front();
        true
    }

    /// The GPU runs a submission's lists: each starts with no state.
    fn run(&mut self, e: usize, lists: &[Vec<Recorded>]) {
        let mut index = 0u32;
        for list in lists {
            let mut gpu = Gpu::default();
            for recorded in list {
                if let Some(digest) = self.command(&mut gpu, recorded) {
                    self.work.push(Work {
                        event: e,
                        command: index,
                        digest,
                    });
                }
                index += 1;
            }
        }
    }

    fn command(&mut self, gpu: &mut Gpu, recorded: &Recorded) -> Option<Digest> {
        let mut h = blake3::Hasher::new();
        match &recorded.command {
            Command::SetPipeline { pipeline } => {
                gpu.program = self.programs.get(pipeline).copied().unwrap_or(0)
            }
            Command::SetTable { slot, .. } => {
                gpu.tables.insert(*slot, recorded.table.unwrap_or_default());
            }
            Command::SetConstants { slot, values } => {
                gpu.constants.insert(*slot, values.clone());
            }
            Command::SetView { slot, address, len } => {
                gpu.views.insert(*slot, (*address, u64::from(*len)));
            }
            Command::Barrier { .. } => {}
            Command::Draw {
                vertices,
                instances,
            } => {
                h.update(&[0])
                    .update(&vertices.to_le_bytes())
                    .update(&instances.to_le_bytes());
                return Some(self.bound(gpu, h));
            }
            Command::Dispatch { x, y, z } => {
                h.update(&[1])
                    .update(&x.to_le_bytes())
                    .update(&y.to_le_bytes())
                    .update(&z.to_le_bytes());
                return Some(self.bound(gpu, h));
            }
            Command::CopyMemory { dst, src, len } => {
                let bytes = self.memory.read(*src, *len);
                self.memory.write(*dst, &bytes);
                h.update(&[2]).update(&dst.to_le_bytes()).update(&bytes);
                return Some(*h.finalize().as_bytes());
            }
            Command::WriteValue { address, value } => {
                self.memory.write(*address, &value.to_le_bytes());
                h.update(&[3])
                    .update(&address.to_le_bytes())
                    .update(&value.to_le_bytes());
                return Some(*h.finalize().as_bytes());
            }
        }
        None
    }

    fn bound(&self, gpu: &Gpu, mut h: blake3::Hasher) -> Digest {
        h.update(&gpu.program.to_le_bytes());
        for (slot, digest) in &gpu.tables {
            h.update(&slot.to_le_bytes()).update(digest);
        }
        for (slot, values) in &gpu.constants {
            h.update(&slot.to_le_bytes());
            for v in values {
                h.update(&v.to_le_bytes());
            }
        }
        for (slot, &(address, len)) in &gpu.views {
            h.update(&slot.to_le_bytes())
                .update(&self.memory.read(address, len));
        }
        *h.finalize().as_bytes()
    }
}

#[derive(Default)]
struct Gpu {
    program: u64,
    tables: BTreeMap<u32, Digest>,
    constants: BTreeMap<u32, Vec<u32>>,
    views: BTreeMap<u32, (u64, u64)>,
}

/// Per frame, one digest of all the work its events submitted.
pub fn frame_hashes(trace: &Trace, work: &[Work]) -> Vec<Digest> {
    let frames = trace.frames();
    let count = frames.last().map_or(0, |&f| f as usize + 1);
    let mut hashers = vec![blake3::Hasher::new(); count];
    for w in work {
        hashers[frames[w.event] as usize].update(&w.digest);
    }
    hashers.iter().map(|h| *h.finalize().as_bytes()).collect()
}

/// The first piece of work whose digest differs, as `(event, command)`.
pub fn first_divergence(reference: &[Work], candidate: &[Work]) -> Option<(usize, u32)> {
    let differs = reference.iter().zip(candidate).find(|(a, b)| a != b);
    match differs {
        Some((a, b)) => Some((a.event, a.command).min((b.event, b.command))),
        None if reference.len() == candidate.len() => None,
        None => {
            let longer = if reference.len() > candidate.len() {
                reference
            } else {
                candidate
            };
            longer
                .get(reference.len().min(candidate.len()))
                .map(|w| (w.event, w.command))
        }
    }
}
