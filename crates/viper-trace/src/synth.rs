//! A synthetic title: what a trace of a real one holds, in miniature, from
//! a seed. Two frames in flight. A main thread submits to two direct
//! queues and presents; an update thread waits for the frame two back,
//! writes the frame's constants, uploads and descriptors, makes and
//! destroys resources, maps scratch memory and calls hooks; a copy thread
//! records and submits a copy of the uploads into a resource on the copy
//! queue; recording threads record lists, one of them for the second
//! direct queue. Queues wait for each other through fences, sometimes
//! before the value is signalled. The threads' calls are interleaved at
//! random, within what keeps the title free of races.

use crate::event::{Command, DESCRIPTOR, ObjectId, Op, PageId, QueueKind, ThreadId, Trace};
use crate::rng::Rng;

#[derive(Clone, Debug)]
pub struct Shape {
    pub seed: u64,
    pub frames: u32,
    pub recorders: u32,
    pub draws: u32,
    pub page_size: usize,
}

impl Shape {
    pub fn new(seed: u64) -> Self {
        Self {
            seed,
            frames: 4,
            recorders: 3,
            draws: 6,
            page_size: 4096,
        }
    }
}

pub const MAIN: ThreadId = 1;
pub const UPDATE: ThreadId = 2;
pub const COPY: ThreadId = 3;
pub const FIRST_RECORDER: ThreadId = 4;

pub const CONSTANTS: u64 = 0x1000_0000;
pub const DESCRIPTORS: u64 = 0x2000_0000;
pub const UPLOAD: u64 = 0x3000_0000;
pub const HEAP: u64 = 0x4000_0000;
pub const RESULTS: u64 = 0x5000_0000;
pub const SCRATCH: u64 = 0x6000_0000;

/// Pages of constants and of uploads per frame slot.
const SLOT_PAGES: u64 = 2;
const HEAP_PAGES: u64 = 48;
const PIPELINES: usize = 4;
const PATTERNS: usize = 4;

#[derive(Clone, Default)]
struct Resource {
    id: ObjectId,
    address: u64,
    pages: u64,
    last_used: Option<u32>,
}

struct Title {
    shape: Shape,
    rng: Rng,
    trace: Trace,
    next_id: ObjectId,
    freed_ids: Vec<ObjectId>,
    /// Direct (graphics), direct (compute), copy.
    queues: [ObjectId; 3],
    /// Copy done, graphics done, frame done, CPU ready.
    fences: [ObjectId; 4],
    pipelines: Vec<ObjectId>,
    /// Per recorder, a list per frame slot; recorder 0 records for the
    /// second direct queue.
    lists: Vec<[ObjectId; 2]>,
    copy_lists: [ObjectId; 2],
    /// Resources the copy queue writes, one per slot.
    targets: [Resource; 2],
    resources: Vec<Resource>,
    patterns: Vec<Vec<u8>>,
}

const COPY_DONE: usize = 0;
const GRAPHICS_DONE: usize = 1;
const FRAME_DONE: usize = 2;
const CPU_READY: usize = 3;

pub fn generate(shape: &Shape) -> Trace {
    let mut rng = Rng::new(shape.seed);
    let patterns = (0..PATTERNS).map(|_| rng.bytes(shape.page_size)).collect();
    let mut title = Title {
        shape: shape.clone(),
        rng,
        trace: Trace::new(shape.page_size),
        next_id: 0x1000,
        freed_ids: Vec::new(),
        queues: [0; 3],
        fences: [0; 4],
        pipelines: Vec::new(),
        lists: Vec::new(),
        copy_lists: [0; 2],
        targets: Default::default(),
        resources: Vec::new(),
        patterns,
    };
    title.setup();
    for f in 0..shape.frames {
        title.frame(f);
    }
    title.trace
}

/// The items of `sources` merged in a random order that keeps each one's:
/// `(source, item)`.
pub fn merge<T>(rng: &mut Rng, sources: Vec<Vec<T>>) -> Vec<(usize, T)> {
    let mut left: Vec<std::vec::IntoIter<T>> = sources.into_iter().map(Vec::into_iter).collect();
    let mut remaining: Vec<usize> = left.iter().map(ExactSizeIterator::len).collect();
    let mut out = Vec::with_capacity(remaining.iter().sum());
    loop {
        let total: usize = remaining.iter().sum();
        if total == 0 {
            return out;
        }
        let mut at = rng.below(total as u64) as usize;
        let mut source = 0;
        while at >= remaining[source] {
            at -= remaining[source];
            source += 1;
        }
        remaining[source] -= 1;
        out.push((source, left[source].next().expect("counted")));
    }
}

impl Title {
    fn page_size(&self) -> u64 {
        self.shape.page_size as u64
    }

    fn id(&mut self) -> ObjectId {
        if !self.freed_ids.is_empty() && self.rng.chance(25) {
            let at = self.rng.below(self.freed_ids.len() as u64) as usize;
            return self.freed_ids.swap_remove(at);
        }
        self.next_id += 0x40;
        self.next_id
    }

    fn page(&mut self) -> PageId {
        let bytes = if self.rng.chance(40) {
            self.rng.pick(&self.patterns).clone()
        } else {
            self.rng.bytes(self.shape.page_size)
        };
        self.trace.pages.insert(&bytes)
    }

    fn write(&mut self, address: u64, pages: u64) -> Op {
        let pages = (0..pages).map(|_| self.page()).collect();
        Op::MemoryWrite { address, pages }
    }

    fn slot_base(&self, region: u64, slot: usize) -> u64 {
        region + slot as u64 * SLOT_PAGES * self.page_size()
    }

    fn setup(&mut self) {
        let p = self.page_size();
        for (address, pages) in [
            (CONSTANTS, 2 * SLOT_PAGES),
            (DESCRIPTORS, 2),
            (UPLOAD, 2 * SLOT_PAGES),
            (HEAP, HEAP_PAGES),
            (RESULTS, 2),
        ] {
            self.trace.push(
                MAIN,
                Op::Map {
                    address,
                    size: pages * p,
                },
            );
        }
        for (i, kind) in [QueueKind::Direct, QueueKind::Direct, QueueKind::Copy]
            .into_iter()
            .enumerate()
        {
            self.queues[i] = self.id();
            self.trace.push(
                MAIN,
                Op::CreateQueue {
                    queue: self.queues[i],
                    kind,
                },
            );
        }
        for i in 0..self.fences.len() {
            self.fences[i] = self.id();
            self.trace.push(
                MAIN,
                Op::CreateFence {
                    fence: self.fences[i],
                    initial: 0,
                },
            );
        }
        for _ in 0..PIPELINES {
            let (pipeline, program) = (self.id(), self.rng.u64());
            self.pipelines.push(pipeline);
            self.trace
                .push(MAIN, Op::CreatePipeline { pipeline, program });
        }
        for _ in 0..self.shape.recorders {
            let pair = [self.list(QueueKind::Direct), self.list(QueueKind::Direct)];
            self.lists.push(pair);
        }
        self.copy_lists = [self.list(QueueKind::Copy), self.list(QueueKind::Copy)];
        for slot in 0..2 {
            let target = self.resource(SLOT_PAGES).expect("room in the heap");
            self.targets[slot] = target;
        }
        for _ in 0..4 {
            let pages = 1 + self.rng.below(2);
            let usable = self.resource(pages).expect("room in the heap");
            self.resources.push(usable);
        }
    }

    fn list(&mut self, kind: QueueKind) -> ObjectId {
        let list = self.id();
        self.trace.push(MAIN, Op::CreateList { list, kind });
        self.trace.push(MAIN, Op::Close { list });
        list
    }

    /// A resource of `pages` made and filled on the main thread at setup.
    fn resource(&mut self, pages: u64) -> Option<Resource> {
        let (created, ops) = self.make_resource(pages)?;
        for op in ops {
            self.trace.push(MAIN, op);
        }
        Some(created)
    }

    fn make_resource(&mut self, pages: u64) -> Option<(Resource, Vec<Op>)> {
        let p = self.page_size();
        let taken: Vec<(u64, u64)> = self
            .resources
            .iter()
            .chain(&self.targets)
            .filter(|r| r.pages > 0)
            .map(|r| ((r.address - HEAP) / p, (r.address - HEAP) / p + r.pages))
            .collect();
        let start = self.rng.below(HEAP_PAGES);
        let free = (0..HEAP_PAGES - pages + 1)
            .map(|i| (start + i) % (HEAP_PAGES - pages + 1))
            .find(|&at| taken.iter().all(|&(a, b)| at + pages <= a || b <= at))?;
        let resource = Resource {
            id: self.id(),
            address: HEAP + free * p,
            pages,
            last_used: None,
        };
        let ops = vec![
            Op::CreateResource {
                resource: resource.id,
                address: resource.address,
                size: pages * p,
            },
            self.write(resource.address, pages),
        ];
        Some((resource, ops))
    }

    fn frame(&mut self, f: u32) {
        let slot = (f % 2) as usize;
        let (update, made) = self.update(f, slot);
        let usable: Vec<usize> = (0..self.resources.len()).collect();
        let mut scripts = vec![(UPDATE, update), (COPY, self.copy_recording(f, slot))];
        for r in 0..self.shape.recorders as usize {
            let recording = self.recording(r, f, slot, &usable);
            scripts.push((FIRST_RECORDER + r as ThreadId, recording));
        }
        self.resources.extend(made);
        self.interleave(scripts);
        let submissions = vec![
            (MAIN, self.submissions(f, slot)),
            (COPY, self.copy_submission(f, slot)),
        ];
        self.interleave(submissions);
        self.trace.push(
            MAIN,
            Op::Present {
                queue: self.queues[0],
            },
        );
    }

    fn interleave(&mut self, scripts: Vec<(ThreadId, Vec<Op>)>) {
        let (threads, ops): (Vec<ThreadId>, Vec<Vec<Op>>) = scripts.into_iter().unzip();
        for (source, op) in merge(&mut self.rng, ops) {
            self.trace.push(threads[source], op);
        }
    }

    /// The update thread's frame, and the resource it makes, which the
    /// recorders of this frame do not use yet.
    fn update(&mut self, f: u32, slot: usize) -> (Vec<Op>, Option<Resource>) {
        let p = self.page_size();
        let mut ops = Vec::new();
        if f >= 2 {
            ops.push(Op::CpuWait {
                fence: self.fences[FRAME_DONE],
                value: u64::from(f - 1),
            });
        }
        ops.push(self.write(self.slot_base(CONSTANTS, slot), SLOT_PAGES));
        ops.push(self.write(self.slot_base(UPLOAD, slot), SLOT_PAGES));
        for _ in 0..1 + self.rng.below(3) {
            let at = DESCRIPTORS + slot as u64 * p + DESCRIPTOR as u64 * self.rng.below(8);
            let record = self.rng.bytes(DESCRIPTOR).try_into().expect("a descriptor");
            ops.push(Op::DescriptorWrite {
                address: at,
                record,
            });
        }
        let pages = 1 + self.rng.below(2);
        let made = if self.rng.chance(50) {
            self.make_resource(pages)
        } else {
            None
        };
        let old = self
            .resources
            .iter()
            .position(|r| r.last_used.is_none_or(|u| u + 2 <= f));
        if let Some(i) = old.filter(|_| self.rng.chance(50)) {
            let gone = self.resources.swap_remove(i);
            self.freed_ids.push(gone.id);
            ops.push(Op::Destroy { object: gone.id });
        }
        let made = made.map(|(resource, making)| {
            ops.extend(making);
            resource
        });
        if self.rng.chance(30) {
            ops.push(Op::Map {
                address: SCRATCH,
                size: 2 * p,
            });
            ops.push(self.write(SCRATCH, 1));
            ops.push(Op::Hook {
                kind: 2,
                address: SCRATCH,
                len: p,
                args: vec![u64::from(f)],
            });
            ops.push(Op::Unmap {
                address: SCRATCH,
                size: 2 * p,
            });
        }
        let constants = self.slot_base(CONSTANTS, slot);
        ops.push(Op::Hook {
            kind: 1,
            address: constants,
            len: SLOT_PAGES * p,
            args: vec![u64::from(f)],
        });
        ops.push(Op::CpuSignal {
            fence: self.fences[CPU_READY],
            value: u64::from(f) + 1,
        });
        (ops, made)
    }

    fn constants(&mut self) -> Command {
        let values = (0..1 + self.rng.below(4))
            .map(|_| self.rng.u64() as u32)
            .collect();
        Command::SetConstants { slot: 1, values }
    }

    fn pipeline(&mut self) -> Command {
        Command::SetPipeline {
            pipeline: *self.rng.pick(&self.pipelines),
        }
    }

    /// A recorder's list for the frame; recorder 0's runs on the second
    /// direct queue and writes results the next frame's draws read.
    fn recording(&mut self, r: usize, f: u32, slot: usize, usable: &[usize]) -> Vec<Op> {
        let p = self.page_size();
        let compute = r == 0;
        let table = DESCRIPTORS + slot as u64 * p + DESCRIPTOR as u64 * self.rng.below(4);
        let view = self.slot_base(CONSTANTS, slot) + 64 * self.rng.below(8);
        let mut commands = vec![
            self.pipeline(),
            Command::SetTable {
                slot: 0,
                address: table,
                len: DESCRIPTOR as u32 * (1 + self.rng.below(4) as u32),
            },
            self.constants(),
            Command::SetView {
                slot: 2,
                address: view,
                len: 256,
            },
        ];
        if !compute {
            let other = RESULTS + (1 - slot) as u64 * p;
            commands.push(Command::SetView {
                slot: 4,
                address: other,
                len: 64,
            });
            commands.push(Command::SetView {
                slot: 5,
                address: self.targets[slot].address,
                len: 256,
            });
        }
        for _ in 0..self.shape.draws {
            if !usable.is_empty() && self.rng.chance(40) {
                let resource = &mut self.resources[*self.rng.pick(usable)];
                resource.last_used = Some(f);
                let (id, address, len) = (
                    resource.id,
                    resource.address,
                    (resource.pages * p).min(512) as u32,
                );
                commands.push(Command::SetView {
                    slot: 3,
                    address,
                    len,
                });
                if self.rng.chance(30) {
                    commands.push(Command::Barrier {
                        resources: vec![id],
                    });
                }
            }
            if self.rng.chance(20) {
                commands.push(self.constants());
            }
            if self.rng.chance(10) {
                commands.push(self.pipeline());
            }
            commands.push(match compute {
                true => Command::Dispatch {
                    x: 1 + self.rng.below(64) as u32,
                    y: 1,
                    z: 1,
                },
                false => Command::Draw {
                    vertices: 3 * (1 + self.rng.below(100) as u32),
                    instances: 1,
                },
            });
        }
        if compute {
            for _ in 0..2 {
                let address = RESULTS + slot as u64 * p + 8 * self.rng.below(8);
                commands.push(Command::WriteValue {
                    address,
                    value: self.rng.u64(),
                });
            }
        }
        let list = self.lists[r][slot];
        let mut ops = vec![Op::Reset { list }];
        ops.extend(
            commands
                .into_iter()
                .map(|command| Op::Record { list, command }),
        );
        if self.rng.chance(20) {
            let at = 1 + self.rng.below(ops.len() as u64) as usize;
            ops.insert(
                at,
                Op::Hook {
                    kind: 3,
                    address: 0,
                    len: 0,
                    args: vec![r as u64],
                },
            );
        }
        ops.push(Op::Close { list });
        ops
    }

    fn copy_recording(&mut self, f: u32, slot: usize) -> Vec<Op> {
        let list = self.copy_lists[slot];
        let mut ops = Vec::new();
        if f >= 2 {
            ops.push(Op::CpuWait {
                fence: self.fences[FRAME_DONE],
                value: u64::from(f - 1),
            });
        }
        let copy = Command::CopyMemory {
            dst: self.targets[slot].address,
            src: self.slot_base(UPLOAD, slot),
            len: SLOT_PAGES * self.page_size(),
        };
        ops.extend([
            Op::Reset { list },
            Op::Record {
                list,
                command: copy,
            },
            Op::Close { list },
        ]);
        ops
    }

    fn copy_submission(&mut self, f: u32, slot: usize) -> Vec<Op> {
        let queue = self.queues[2];
        vec![
            Op::Execute {
                queue,
                lists: vec![self.copy_lists[slot]],
            },
            Op::Signal {
                queue,
                fence: self.fences[COPY_DONE],
                value: u64::from(f) + 1,
            },
        ]
    }

    /// The main thread's submissions to both direct queues, merged: the
    /// second may wait for the first's signal before it is made.
    fn submissions(&mut self, f: u32, slot: usize) -> Vec<Op> {
        let [graphics, compute, _] = self.queues;
        let value = u64::from(f) + 1;
        let wait = |queue, fence, value| Op::Wait {
            queue,
            fence,
            value,
        };
        let mut first = vec![
            wait(graphics, self.fences[COPY_DONE], value),
            wait(graphics, self.fences[CPU_READY], value),
        ];
        if f >= 1 {
            first.push(wait(graphics, self.fences[FRAME_DONE], u64::from(f)));
        }
        let lists: Vec<ObjectId> = self.lists[1..].iter().map(|l| l[slot]).collect();
        let cut = if lists.len() > 1 && self.rng.chance(50) {
            1 + self.rng.below(lists.len() as u64 - 1)
        } else {
            0
        };
        let (a, b) = lists.split_at(cut as usize);
        for part in [a, b].into_iter().filter(|part| !part.is_empty()) {
            first.push(Op::Execute {
                queue: graphics,
                lists: part.to_vec(),
            });
        }
        first.push(Op::Signal {
            queue: graphics,
            fence: self.fences[GRAPHICS_DONE],
            value,
        });
        let second = vec![
            wait(compute, self.fences[GRAPHICS_DONE], value),
            Op::Execute {
                queue: compute,
                lists: vec![self.lists[0][slot]],
            },
            Op::Signal {
                queue: compute,
                fence: self.fences[FRAME_DONE],
                value,
            },
        ];
        merge(&mut self.rng, vec![first, second])
            .into_iter()
            .map(|(_, op)| op)
            .collect()
    }
}
