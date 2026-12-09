//! Whether a trace can be replayed as it stands: objects live when named,
//! lists recorded, closed and run in that order, fences moving forward and
//! every wait met, title memory written only where it is mapped, and no
//! race between the title and the GPU that the replay would settle another
//! way.

use std::collections::{BTreeMap, HashMap};

use crate::deps::{Deps, Key};
use crate::event::{Command, ObjectId, ObjectKind, Op, PageId, Trace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    SeqNotIncreasing {
        event: usize,
    },
    MissingPage {
        event: usize,
        page: PageId,
    },
    Misaligned {
        event: usize,
    },
    CreatedTwice {
        event: usize,
        object: ObjectId,
    },
    Unknown {
        event: usize,
        object: ObjectId,
    },
    UsedAfterDestroy {
        event: usize,
        object: ObjectId,
    },
    WrongKind {
        event: usize,
        object: ObjectId,
    },
    ListNotRecording {
        event: usize,
        list: ObjectId,
    },
    ListNotClosed {
        event: usize,
        list: ObjectId,
    },
    ListKindMismatch {
        event: usize,
        list: ObjectId,
    },
    FenceNotMonotonic {
        event: usize,
        fence: ObjectId,
    },
    /// The title saw a value no signal before it had reached.
    WaitedAhead {
        event: usize,
        fence: ObjectId,
    },
    WaitNeverSignalled {
        event: usize,
        fence: ObjectId,
    },
    WriteOutsideMemory {
        event: usize,
        address: u64,
    },
    MapOverlap {
        event: usize,
    },
    UnmapUnknown {
        event: usize,
    },
    /// `event` touches memory a submission's work touches too, with
    /// nothing making one come before the other in every replay.
    Race {
        event: usize,
        execution: usize,
    },
}

impl Problem {
    pub fn event(&self) -> usize {
        match *self {
            Problem::SeqNotIncreasing { event }
            | Problem::MissingPage { event, .. }
            | Problem::Misaligned { event }
            | Problem::CreatedTwice { event, .. }
            | Problem::Unknown { event, .. }
            | Problem::UsedAfterDestroy { event, .. }
            | Problem::WrongKind { event, .. }
            | Problem::ListNotRecording { event, .. }
            | Problem::ListNotClosed { event, .. }
            | Problem::ListKindMismatch { event, .. }
            | Problem::FenceNotMonotonic { event, .. }
            | Problem::WaitedAhead { event, .. }
            | Problem::WaitNeverSignalled { event, .. }
            | Problem::WriteOutsideMemory { event, .. }
            | Problem::MapOverlap { event }
            | Problem::UnmapUnknown { event }
            | Problem::Race { event, .. } => event,
        }
    }
}

pub fn validate(trace: &Trace) -> Vec<Problem> {
    validate_with(trace, &Deps::build(trace))
}

pub fn validate_with(trace: &Trace, deps: &Deps) -> Vec<Problem> {
    let mut check = Check {
        trace,
        deps,
        problems: Vec::new(),
        objects: HashMap::new(),
        lists: HashMap::new(),
        signalled: HashMap::new(),
        mappings: BTreeMap::new(),
    };
    for e in 0..trace.events.len() {
        check.event(e);
    }
    check.waits();
    check.races();
    check.problems.sort_by_key(Problem::event);
    check.problems
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ListState {
    Recording,
    Closed,
}

#[derive(Clone, Copy)]
enum Role {
    Any,
    Queue,
    List,
    Fence,
    Pipeline,
    Resource,
}

impl Role {
    fn admits(self, kind: ObjectKind) -> bool {
        matches!(
            (self, kind),
            (Role::Any, _)
                | (Role::Queue, ObjectKind::Queue(_))
                | (Role::List, ObjectKind::List(_))
                | (Role::Fence, ObjectKind::Fence)
                | (Role::Pipeline, ObjectKind::Pipeline)
                | (Role::Resource, ObjectKind::Resource)
        )
    }
}

struct Check<'a> {
    trace: &'a Trace,
    deps: &'a Deps,
    problems: Vec<Problem>,
    /// Every object created so far, and whether it is alive.
    objects: HashMap<ObjectId, (ObjectKind, bool)>,
    lists: HashMap<ObjectId, ListState>,
    signalled: HashMap<ObjectId, u64>,
    mappings: BTreeMap<u64, u64>,
}

impl Check<'_> {
    fn event(&mut self, e: usize) {
        let event = &self.trace.events[e];
        if e > 0 && event.seq <= self.trace.events[e - 1].seq {
            self.problems.push(Problem::SeqNotIncreasing { event: e });
        }
        for (object, role) in roles(&event.op) {
            self.named(e, object, role);
        }
        if let Some((object, kind)) = event.op.created() {
            self.create(e, object, kind);
        }
        match &event.op {
            Op::Destroy { object } => {
                if let Some(entry) = self.objects.get_mut(object) {
                    entry.1 = false;
                }
            }
            Op::Map { address, size } => self.map(e, *address, *size),
            Op::Unmap { address, size } => {
                if self.mappings.get(address) == Some(&address.saturating_add(*size)) {
                    self.mappings.remove(address);
                } else {
                    self.problems.push(Problem::UnmapUnknown { event: e });
                }
            }
            Op::MemoryWrite { address, pages } => self.memory_write(e, *address, pages),
            Op::DescriptorWrite { address, record } => self.write(e, *address, record.len() as u64),
            Op::Signal { fence, value, .. } | Op::CpuSignal { fence, value } => {
                self.signal(e, *fence, *value)
            }
            _ => {}
        }
        self.lists(e);
        if matches!(event.op, Op::Execute { .. }) {
            self.gpu_writes(e);
        }
    }

    fn named(&mut self, e: usize, object: ObjectId, role: Role) {
        match self.objects.get(&object) {
            None => self.problems.push(Problem::Unknown { event: e, object }),
            Some((_, false)) => self
                .problems
                .push(Problem::UsedAfterDestroy { event: e, object }),
            Some(&(kind, true)) if !role.admits(kind) => {
                self.problems.push(Problem::WrongKind { event: e, object })
            }
            Some(_) => {}
        }
    }

    fn create(&mut self, e: usize, object: ObjectId, kind: ObjectKind) {
        if self
            .objects
            .insert(object, (kind, true))
            .is_some_and(|(_, alive)| alive)
        {
            self.problems
                .push(Problem::CreatedTwice { event: e, object });
        }
        match self.trace.events[e].op {
            Op::CreateList { .. } => {
                self.lists.insert(object, ListState::Recording);
            }
            Op::CreateFence { initial, .. } => {
                self.signalled.insert(object, initial);
            }
            _ => {}
        }
    }

    fn lists(&mut self, e: usize) {
        let (needs, after, lists): (ListState, Option<ListState>, Vec<ObjectId>) =
            match &self.trace.events[e].op {
                Op::Reset { list } => (ListState::Closed, Some(ListState::Recording), vec![*list]),
                Op::Record { list, .. } => (ListState::Recording, None, vec![*list]),
                Op::Close { list } => (ListState::Recording, Some(ListState::Closed), vec![*list]),
                Op::Execute { queue, lists } => {
                    self.list_kinds(e, *queue, lists);
                    (ListState::Closed, None, lists.clone())
                }
                _ => return,
            };
        for list in lists {
            let Some(state) = self.lists.get_mut(&list) else {
                continue;
            };
            if *state != needs {
                let problem = match needs {
                    ListState::Recording => Problem::ListNotRecording { event: e, list },
                    ListState::Closed => Problem::ListNotClosed { event: e, list },
                };
                self.problems.push(problem);
            }
            if let Some(after) = after {
                *state = after;
            }
        }
    }

    fn list_kinds(&mut self, e: usize, queue: ObjectId, lists: &[ObjectId]) {
        let kind_of = |id: &ObjectId| self.objects.get(id).map(|o| o.0);
        let Some(ObjectKind::Queue(kind)) = kind_of(&queue) else {
            return;
        };
        for list in lists {
            if matches!(kind_of(list), Some(ObjectKind::List(k)) if k != kind) {
                self.problems.push(Problem::ListKindMismatch {
                    event: e,
                    list: *list,
                });
            }
        }
    }

    fn signal(&mut self, e: usize, fence: ObjectId, value: u64) {
        let last = self.signalled.entry(fence).or_insert(0);
        if value <= *last {
            self.problems
                .push(Problem::FenceNotMonotonic { event: e, fence });
        }
        *last = (*last).max(value);
    }

    fn map(&mut self, e: usize, address: u64, size: u64) {
        let end = address.saturating_add(size);
        let overlaps = self
            .mappings
            .range(..end)
            .next_back()
            .is_some_and(|(_, &mapped_end)| mapped_end > address);
        if overlaps || size == 0 {
            self.problems.push(Problem::MapOverlap { event: e });
            return;
        }
        self.mappings.insert(address, end);
    }

    fn mapped(&self, address: u64, len: u64) -> bool {
        let end = address.saturating_add(len);
        self.mappings
            .range(..=address)
            .next_back()
            .is_some_and(|(_, &mapped_end)| end <= mapped_end)
    }

    fn write(&mut self, e: usize, address: u64, len: u64) {
        if !self.mapped(address, len) {
            self.problems
                .push(Problem::WriteOutsideMemory { event: e, address });
        }
    }

    fn memory_write(&mut self, e: usize, address: u64, pages: &[PageId]) {
        let page = self.trace.page_size() as u64;
        if !address.is_multiple_of(page) {
            self.problems.push(Problem::Misaligned { event: e });
        }
        if let Some(&missing) = pages
            .iter()
            .find(|&&p| p as usize >= self.trace.pages.len())
        {
            self.problems.push(Problem::MissingPage {
                event: e,
                page: missing,
            });
        }
        self.write(e, address, pages.len() as u64 * page);
    }

    fn gpu_writes(&mut self, e: usize) {
        let writes: Vec<(u64, u64)> = self.deps.accesses[e]
            .iter()
            .filter_map(|a| match a.key {
                Key::Memory { start, end } if a.write && a.gpu => Some((start, end - start)),
                _ => None,
            })
            .collect();
        for (address, len) in writes {
            self.write(e, address, len);
        }
    }

    fn waits(&mut self) {
        let fence_of = |e: usize| match self.trace.events[e].op {
            Op::Wait { fence, .. } | Op::CpuWait { fence, .. } => Some(fence),
            _ => None,
        };
        for &e in &self.deps.unreached {
            if let Some(fence) = fence_of(e) {
                self.problems.push(Problem::WaitedAhead { event: e, fence });
            }
        }
        for &e in &self.deps.stuck {
            if let Some(fence) = fence_of(e) {
                self.problems
                    .push(Problem::WaitNeverSignalled { event: e, fence });
            }
        }
    }

    fn races(&mut self) {
        let deps = self.deps;
        for (i, x) in deps.executions.iter().enumerate() {
            let gpu: Vec<_> = deps.accesses[x.event]
                .iter()
                .filter(|a| a.gpu && is_memory(a.key))
                .collect();
            if gpu.is_empty() {
                continue;
            }
            for e in x.event + 1..self.trace.events.len() {
                let cpu = deps.accesses[e]
                    .iter()
                    .filter(|a| !a.gpu && is_memory(a.key));
                if !cpu.clone().any(|c| gpu.iter().any(|g| g.conflicts(c))) {
                    continue;
                }
                if !deps.ran_before(x, &deps.clocks[e]) {
                    self.problems.push(Problem::Race {
                        event: e,
                        execution: x.event,
                    });
                }
            }
            for later in &deps.executions[i + 1..] {
                if later.queue == x.queue {
                    continue;
                }
                let theirs = deps.accesses[later.event]
                    .iter()
                    .filter(|a| a.gpu && is_memory(a.key));
                if !theirs.clone().any(|t| gpu.iter().any(|g| g.conflicts(t))) {
                    continue;
                }
                let ordered = match (&x.done, &later.done) {
                    (Some(a), Some(b)) => deps.ran_before(x, b) || deps.ran_before(later, a),
                    _ => true,
                };
                if !ordered {
                    self.problems.push(Problem::Race {
                        event: later.event,
                        execution: x.event,
                    });
                }
            }
        }
    }
}

fn is_memory(key: Key) -> bool {
    matches!(key, Key::Memory { .. })
}

/// The objects a call names and what each must be.
fn roles(op: &Op) -> Vec<(ObjectId, Role)> {
    match op {
        Op::Destroy { object } => vec![(*object, Role::Any)],
        Op::Reset { list } | Op::Close { list } => vec![(*list, Role::List)],
        Op::Record { list, command } => {
            let mut all = vec![(*list, Role::List)];
            match command {
                Command::SetPipeline { pipeline } => all.push((*pipeline, Role::Pipeline)),
                Command::Barrier { resources } => {
                    all.extend(resources.iter().map(|&r| (r, Role::Resource)))
                }
                _ => {}
            }
            all
        }
        Op::Execute { queue, lists } => [
            vec![(*queue, Role::Queue)],
            lists.iter().map(|&l| (l, Role::List)).collect(),
        ]
        .concat(),
        Op::Signal { queue, fence, .. } | Op::Wait { queue, fence, .. } => {
            vec![(*queue, Role::Queue), (*fence, Role::Fence)]
        }
        Op::CpuSignal { fence, .. } | Op::CpuWait { fence, .. } => vec![(*fence, Role::Fence)],
        Op::Present { queue } => vec![(*queue, Role::Queue)],
        _ => Vec::new(),
    }
}
