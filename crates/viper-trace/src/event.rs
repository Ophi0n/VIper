//! What the layer receives from the title: calls on its objects, title
//! memory written and mapped, and the title's own events, in one order.

use std::collections::HashMap;

/// The title's handle of an object: the address of the layer's object.
pub type ObjectId = u64;
pub type ThreadId = u32;
/// A page of the trace's store, by the order it was first stored.
pub type PageId = u32;

/// Bytes of one descriptor as the title writes it (RDNA 2 records).
pub const DESCRIPTOR: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QueueKind {
    Direct,
    Copy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Queue(QueueKind),
    Fence,
    List(QueueKind),
    Resource,
    Pipeline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Taken from one counter by every thread: the global order.
    pub seq: u64,
    pub thread: ThreadId,
    pub op: Op,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Map {
        address: u64,
        size: u64,
    },
    Unmap {
        address: u64,
        size: u64,
    },
    /// Whole pages the title wrote, from `address` (page aligned) on.
    MemoryWrite {
        address: u64,
        pages: Vec<PageId>,
    },
    DescriptorWrite {
        address: u64,
        record: [u8; DESCRIPTOR],
    },
    CreateQueue {
        queue: ObjectId,
        kind: QueueKind,
    },
    CreateFence {
        fence: ObjectId,
        initial: u64,
    },
    CreateList {
        list: ObjectId,
        kind: QueueKind,
    },
    CreateResource {
        resource: ObjectId,
        address: u64,
        size: u64,
    },
    CreatePipeline {
        pipeline: ObjectId,
        program: u64,
    },
    Destroy {
        object: ObjectId,
    },
    Reset {
        list: ObjectId,
    },
    Record {
        list: ObjectId,
        command: Command,
    },
    Close {
        list: ObjectId,
    },
    Execute {
        queue: ObjectId,
        lists: Vec<ObjectId>,
    },
    Signal {
        queue: ObjectId,
        fence: ObjectId,
        value: u64,
    },
    Wait {
        queue: ObjectId,
        fence: ObjectId,
        value: u64,
    },
    CpuSignal {
        fence: ObjectId,
        value: u64,
    },
    /// The title learnt the fence reached `value`: a read of its completed
    /// value, or a wait for an event set on completion.
    CpuWait {
        fence: ObjectId,
        value: u64,
    },
    Present {
        queue: ObjectId,
    },
    /// A detour in the title's code, telling of `[address, address + len)`.
    Hook {
        kind: u32,
        address: u64,
        len: u64,
        args: Vec<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    SetPipeline {
        pipeline: ObjectId,
    },
    /// Descriptors read from title memory when the call is recorded.
    SetTable {
        slot: u32,
        address: u64,
        len: u32,
    },
    SetConstants {
        slot: u32,
        values: Vec<u32>,
    },
    /// Memory read by the GPU when the list runs.
    SetView {
        slot: u32,
        address: u64,
        len: u32,
    },
    Draw {
        vertices: u32,
        instances: u32,
    },
    Dispatch {
        x: u32,
        y: u32,
        z: u32,
    },
    CopyMemory {
        dst: u64,
        src: u64,
        len: u64,
    },
    Barrier {
        resources: Vec<ObjectId>,
    },
    WriteValue {
        address: u64,
        value: u64,
    },
}

impl Command {
    pub fn objects(&self) -> Vec<ObjectId> {
        match self {
            Command::SetPipeline { pipeline } => vec![*pipeline],
            Command::Barrier { resources } => resources.clone(),
            _ => Vec::new(),
        }
    }

    /// Whether the GPU does work for it: what a divergence is searched by.
    pub fn is_work(&self) -> bool {
        matches!(
            self,
            Command::Draw { .. }
                | Command::Dispatch { .. }
                | Command::CopyMemory { .. }
                | Command::WriteValue { .. }
        )
    }
}

impl Op {
    pub fn created(&self) -> Option<(ObjectId, ObjectKind)> {
        match *self {
            Op::CreateQueue { queue, kind } => Some((queue, ObjectKind::Queue(kind))),
            Op::CreateFence { fence, .. } => Some((fence, ObjectKind::Fence)),
            Op::CreateList { list, kind } => Some((list, ObjectKind::List(kind))),
            Op::CreateResource { resource, .. } => Some((resource, ObjectKind::Resource)),
            Op::CreatePipeline { pipeline, .. } => Some((pipeline, ObjectKind::Pipeline)),
            _ => None,
        }
    }

    /// The objects the call names besides one it creates.
    pub fn used(&self) -> Vec<ObjectId> {
        match self {
            Op::Destroy { object } => vec![*object],
            Op::Reset { list } | Op::Close { list } => vec![*list],
            Op::Record { list, command } => [vec![*list], command.objects()].concat(),
            Op::Execute { queue, lists } => [vec![*queue], lists.clone()].concat(),
            Op::Signal { queue, fence, .. } | Op::Wait { queue, fence, .. } => vec![*queue, *fence],
            Op::CpuSignal { fence, .. } | Op::CpuWait { fence, .. } => vec![*fence],
            Op::Present { queue } => vec![*queue],
            _ => Vec::new(),
        }
    }

    pub fn queue(&self) -> Option<ObjectId> {
        match *self {
            Op::Execute { queue, .. }
            | Op::Signal { queue, .. }
            | Op::Wait { queue, .. }
            | Op::Present { queue } => Some(queue),
            _ => None,
        }
    }
}

/// Pages stored once by content (BLAKE3), named by the order they came in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageStore {
    size: usize,
    pages: Vec<Box<[u8]>>,
    by_hash: HashMap<[u8; 32], PageId>,
}

impl PageStore {
    pub fn new(size: usize) -> Self {
        Self {
            size,
            pages: Vec::new(),
            by_hash: HashMap::new(),
        }
    }

    pub fn page_size(&self) -> usize {
        self.size
    }

    /// The page holding `bytes` (one page long), stored if it is new.
    pub fn insert(&mut self, bytes: &[u8]) -> PageId {
        assert_eq!(bytes.len(), self.size, "a page is {} bytes", self.size);
        let hash = *blake3::hash(bytes).as_bytes();
        if let Some(&id) = self.by_hash.get(&hash) {
            return id;
        }
        let id = self.pages.len() as PageId;
        self.pages.push(bytes.into());
        self.by_hash.insert(hash, id);
        id
    }

    pub fn get(&self, id: PageId) -> Option<&[u8]> {
        self.pages.get(id as usize).map(|p| &p[..])
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trace {
    pub pages: PageStore,
    pub events: Vec<Event>,
}

impl Trace {
    pub fn new(page_size: usize) -> Self {
        Self {
            pages: PageStore::new(page_size),
            events: Vec::new(),
        }
    }

    pub fn page_size(&self) -> usize {
        self.pages.page_size()
    }

    /// Appends `op` on `thread` with the next sequence number.
    pub fn push(&mut self, thread: ThreadId, op: Op) -> usize {
        let seq = self.events.last().map_or(0, |e| e.seq + 1);
        self.events.push(Event { seq, thread, op });
        self.events.len() - 1
    }

    /// Per event, its frame: the presents before it. A present ends its
    /// frame.
    pub fn frames(&self) -> Vec<u32> {
        let mut frame = 0;
        self.events
            .iter()
            .map(|e| {
                let this = frame;
                frame += u32::from(matches!(e.op, Op::Present { .. }));
                this
            })
            .collect()
    }

    /// The threads in the order they first appear.
    pub fn threads(&self) -> Vec<ThreadId> {
        let mut seen = Vec::new();
        for e in &self.events {
            if !seen.contains(&e.thread) {
                seen.push(e.thread);
            }
        }
        seen
    }
}
