//! The trace on disk: a header, then records prefixed by their length.
//!
//! Header: `VPTRACE\0`, version (u16 LE), page size (u32 LE). Record: body
//! length (u32 LE), then the body: a tag and its fields, integers as LEB128.
//! An event's body starts with the gap to the next sequence number expected
//! (so the order is strictly increasing by construction) and its thread. A
//! page is stored once, by content, in a page record before the first event
//! that names it; events name pages by their order in the file. The last
//! record counts the events and pages. The reader refuses anything else:
//! unknown tags, overlong integers, bytes left in a record, a page whose
//! hash is wrong or seen before, a missing or early end.

use std::collections::BTreeMap;

use crate::event::{Command, DESCRIPTOR, Event, Op, PageId, PageStore, QueueKind, Trace};

pub const MAGIC: [u8; 8] = *b"VPTRACE\0";
pub const VERSION: u16 = 1;
const HEADER: usize = MAGIC.len() + 2 + 4;
const HASH: usize = 32;

const PAGE: u8 = 0x01;
const END: u8 = 0x02;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    BadMagic,
    BadVersion(u16),
    BadPageSize(u32),
    Truncated,
    BadVarint,
    UnknownTag(u8),
    UnknownKind(u8),
    TrailingBytes { tag: u8 },
    CountTooLarge,
    PageHashMismatch(PageId),
    DuplicatePage(PageId),
    MissingPage(PageId),
    EndMissing,
    AfterEnd,
    CountMismatch,
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "trace format: {self:?}")
    }
}

impl std::error::Error for FormatError {}

/// Bytes of the encoded trace by what they hold.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Sizes {
    pub header: u64,
    pub pages: (u64, u64),
    /// Per kind of event: records and bytes.
    pub events: BTreeMap<&'static str, (u64, u64)>,
}

impl Sizes {
    pub fn total(&self) -> u64 {
        self.header + self.pages.1 + self.events.values().map(|v| v.1).sum::<u64>()
    }
}

pub fn encode(trace: &Trace) -> Vec<u8> {
    encode_counted(trace).0
}

pub fn encode_counted(trace: &Trace) -> (Vec<u8>, Sizes) {
    let mut out = Vec::with_capacity(HEADER);
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&(trace.page_size() as u32).to_le_bytes());
    let mut sizes = Sizes {
        header: HEADER as u64,
        ..Sizes::default()
    };
    let mut stored = 0;
    let mut next_seq = 0;
    for event in &trace.events {
        for id in pages_named(&event.op) {
            while stored <= id {
                let bytes = trace.pages.get(stored).expect("a page the trace names");
                let mut body = vec![PAGE];
                body.extend_from_slice(blake3::hash(bytes).as_bytes());
                body.extend_from_slice(bytes);
                sizes.pages.0 += 1;
                sizes.pages.1 += record(&mut out, &body);
                stored += 1;
            }
        }
        let mut body = Vec::new();
        put_event(&mut body, event, next_seq);
        next_seq = event.seq + 1;
        let size = record(&mut out, &body);
        let entry = sizes.events.entry(op_name(&event.op)).or_default();
        entry.0 += 1;
        entry.1 += size;
    }
    let mut body = vec![END];
    put(&mut body, trace.events.len() as u64);
    put(&mut body, u64::from(stored));
    sizes.header += record(&mut out, &body);
    (out, sizes)
}

/// Pages go out in store order, each before the first event naming it.
fn pages_named(op: &Op) -> impl Iterator<Item = PageId> + '_ {
    let pages: &[PageId] = match op {
        Op::MemoryWrite { pages, .. } => pages,
        _ => &[],
    };
    pages.iter().copied()
}

fn record(out: &mut Vec<u8>, body: &[u8]) -> u64 {
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(body);
    4 + body.len() as u64
}

fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn put_all(out: &mut Vec<u8>, values: &[u64]) {
    values.iter().for_each(|&v| put(out, v));
}

fn put_list(out: &mut Vec<u8>, items: impl ExactSizeIterator<Item = u64>) {
    put(out, items.len() as u64);
    items.for_each(|v| put(out, v));
}

fn kind_byte(kind: QueueKind) -> u64 {
    match kind {
        QueueKind::Direct => 0,
        QueueKind::Copy => 1,
    }
}

pub fn op_name(op: &Op) -> &'static str {
    OPS[op_tag(op) as usize - FIRST_OP as usize]
}

const FIRST_OP: u8 = 0x10;
const OPS: [&str; 20] = [
    "map",
    "unmap",
    "memory write",
    "descriptor write",
    "create queue",
    "create fence",
    "create list",
    "create resource",
    "create pipeline",
    "destroy",
    "reset",
    "record",
    "close",
    "execute",
    "signal",
    "wait",
    "cpu signal",
    "cpu wait",
    "present",
    "hook",
];

fn op_tag(op: &Op) -> u8 {
    FIRST_OP
        + match op {
            Op::Map { .. } => 0,
            Op::Unmap { .. } => 1,
            Op::MemoryWrite { .. } => 2,
            Op::DescriptorWrite { .. } => 3,
            Op::CreateQueue { .. } => 4,
            Op::CreateFence { .. } => 5,
            Op::CreateList { .. } => 6,
            Op::CreateResource { .. } => 7,
            Op::CreatePipeline { .. } => 8,
            Op::Destroy { .. } => 9,
            Op::Reset { .. } => 10,
            Op::Record { .. } => 11,
            Op::Close { .. } => 12,
            Op::Execute { .. } => 13,
            Op::Signal { .. } => 14,
            Op::Wait { .. } => 15,
            Op::CpuSignal { .. } => 16,
            Op::CpuWait { .. } => 17,
            Op::Present { .. } => 18,
            Op::Hook { .. } => 19,
        }
}

fn put_event(out: &mut Vec<u8>, event: &Event, next_seq: u64) {
    out.push(op_tag(&event.op));
    put_all(out, &[event.seq - next_seq, u64::from(event.thread)]);
    match &event.op {
        Op::Map { address, size } | Op::Unmap { address, size } => put_all(out, &[*address, *size]),
        Op::MemoryWrite { address, pages } => {
            put(out, *address);
            put_list(out, pages.iter().map(|&p| u64::from(p)));
        }
        Op::DescriptorWrite { address, record } => {
            put(out, *address);
            out.extend_from_slice(record);
        }
        Op::CreateQueue { queue: id, kind } | Op::CreateList { list: id, kind } => {
            put_all(out, &[*id, kind_byte(*kind)])
        }
        Op::CreateFence {
            fence: a,
            initial: b,
        }
        | Op::CreatePipeline {
            pipeline: a,
            program: b,
        } => put_all(out, &[*a, *b]),
        Op::CreateResource {
            resource,
            address,
            size,
        } => put_all(out, &[*resource, *address, *size]),
        Op::Destroy { object: id }
        | Op::Reset { list: id }
        | Op::Close { list: id }
        | Op::Present { queue: id } => put(out, *id),
        Op::Record { list, command } => {
            put(out, *list);
            put_command(out, command);
        }
        Op::Execute { queue, lists } => {
            put(out, *queue);
            put_list(out, lists.iter().copied());
        }
        Op::Signal {
            queue,
            fence,
            value,
        }
        | Op::Wait {
            queue,
            fence,
            value,
        } => put_all(out, &[*queue, *fence, *value]),
        Op::CpuSignal { fence, value } | Op::CpuWait { fence, value } => {
            put_all(out, &[*fence, *value])
        }
        Op::Hook {
            kind,
            address,
            len,
            args,
        } => {
            put_all(out, &[u64::from(*kind), *address, *len]);
            put_list(out, args.iter().copied());
        }
    }
}

fn put_command(out: &mut Vec<u8>, command: &Command) {
    let (tag, fields): (u8, Vec<u64>) = match command {
        Command::SetPipeline { pipeline } => (0, vec![*pipeline]),
        Command::SetTable { slot, address, len } => {
            (1, vec![u64::from(*slot), *address, u64::from(*len)])
        }
        Command::SetConstants { slot, .. } => (2, vec![u64::from(*slot)]),
        Command::SetView { slot, address, len } => {
            (3, vec![u64::from(*slot), *address, u64::from(*len)])
        }
        Command::Draw {
            vertices,
            instances,
        } => (4, vec![u64::from(*vertices), u64::from(*instances)]),
        Command::Dispatch { x, y, z } => (5, vec![u64::from(*x), u64::from(*y), u64::from(*z)]),
        Command::CopyMemory { dst, src, len } => (6, vec![*dst, *src, *len]),
        Command::Barrier { .. } => (7, Vec::new()),
        Command::WriteValue { address, value } => (8, vec![*address, *value]),
    };
    out.push(tag);
    put_all(out, &fields);
    match command {
        Command::SetConstants { values, .. } => put_list(out, values.iter().map(|&v| u64::from(v))),
        Command::Barrier { resources } => put_list(out, resources.iter().copied()),
        _ => {}
    }
}

/// A cursor over one record's body.
struct Reader<'a> {
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], FormatError> {
        if self.bytes.len() < n {
            return Err(FormatError::Truncated);
        }
        let (head, rest) = self.bytes.split_at(n);
        self.bytes = rest;
        Ok(head)
    }

    fn byte(&mut self) -> Result<u8, FormatError> {
        Ok(self.take(1)?[0])
    }

    fn u64(&mut self) -> Result<u64, FormatError> {
        let mut value = 0u64;
        for i in 0..10 {
            let b = self.byte()?;
            if i == 9 && b > 1 {
                return Err(FormatError::BadVarint);
            }
            value |= u64::from(b & 0x7f) << (7 * i);
            if b & 0x80 == 0 {
                return if b == 0 && i > 0 {
                    Err(FormatError::BadVarint)
                } else {
                    Ok(value)
                };
            }
        }
        Err(FormatError::BadVarint)
    }

    fn u32(&mut self) -> Result<u32, FormatError> {
        u32::try_from(self.u64()?).map_err(|_| FormatError::BadVarint)
    }

    /// A count of items each at least a byte long: never more than are left.
    fn count(&mut self) -> Result<usize, FormatError> {
        let n = self.u64()?;
        if n > self.bytes.len() as u64 {
            return Err(FormatError::CountTooLarge);
        }
        Ok(n as usize)
    }

    fn list(&mut self) -> Result<Vec<u64>, FormatError> {
        (0..self.count()?).map(|_| self.u64()).collect()
    }

    fn kind(&mut self) -> Result<QueueKind, FormatError> {
        match self.u64()? {
            0 => Ok(QueueKind::Direct),
            1 => Ok(QueueKind::Copy),
            k => Err(FormatError::UnknownKind(k.min(255) as u8)),
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<Trace, FormatError> {
    let mut file = Reader { bytes };
    if file.take(MAGIC.len()).map_err(|_| FormatError::BadMagic)? != MAGIC {
        return Err(FormatError::BadMagic);
    }
    let version = u16::from_le_bytes(file.take(2)?.try_into().expect("two bytes"));
    if version != VERSION {
        return Err(FormatError::BadVersion(version));
    }
    let page_size = u32::from_le_bytes(file.take(4)?.try_into().expect("four bytes"));
    if !page_size.is_power_of_two() || page_size < DESCRIPTOR as u32 {
        return Err(FormatError::BadPageSize(page_size));
    }
    let mut trace = Trace::new(page_size as usize);
    let mut next_seq = 0;
    loop {
        if file.bytes.is_empty() {
            return Err(FormatError::EndMissing);
        }
        let len = u32::from_le_bytes(file.take(4)?.try_into().expect("four bytes"));
        let mut body = Reader {
            bytes: file.take(len as usize)?,
        };
        let tag = body.byte()?;
        match tag {
            PAGE => read_page(&mut body, &mut trace.pages)?,
            END => {
                let (events, pages) = (body.u64()?, body.u64()?);
                done(&body, tag)?;
                if !file.bytes.is_empty() {
                    return Err(FormatError::AfterEnd);
                }
                if events != trace.events.len() as u64 || pages != trace.pages.len() as u64 {
                    return Err(FormatError::CountMismatch);
                }
                return Ok(trace);
            }
            _ => {
                let event = read_event(&mut body, tag, next_seq, trace.pages.len())?;
                next_seq = event.seq + 1;
                trace.events.push(event);
            }
        }
        done(&body, tag)?;
    }
}

fn done(body: &Reader<'_>, tag: u8) -> Result<(), FormatError> {
    if body.bytes.is_empty() {
        Ok(())
    } else {
        Err(FormatError::TrailingBytes { tag })
    }
}

fn read_page(body: &mut Reader<'_>, store: &mut PageStore) -> Result<(), FormatError> {
    let hash: [u8; HASH] = body.take(HASH)?.try_into().expect("a hash");
    let bytes = body.take(store.page_size())?;
    let id = store.len() as PageId;
    if *blake3::hash(bytes).as_bytes() != hash {
        return Err(FormatError::PageHashMismatch(id));
    }
    if store.insert(bytes) != id {
        return Err(FormatError::DuplicatePage(id));
    }
    Ok(())
}

fn read_event(
    body: &mut Reader<'_>,
    tag: u8,
    next_seq: u64,
    pages: usize,
) -> Result<Event, FormatError> {
    let seq = next_seq
        .checked_add(body.u64()?)
        .ok_or(FormatError::BadVarint)?;
    let thread = body.u32()?;
    let r = body;
    let op = match tag
        .checked_sub(FIRST_OP)
        .ok_or(FormatError::UnknownTag(tag))?
    {
        0 => Op::Map {
            address: r.u64()?,
            size: r.u64()?,
        },
        1 => Op::Unmap {
            address: r.u64()?,
            size: r.u64()?,
        },
        2 => {
            let address = r.u64()?;
            let named = r.list()?;
            let pages = named
                .into_iter()
                .map(|p| {
                    let id = u32::try_from(p).map_err(|_| FormatError::BadVarint)?;
                    if id as usize >= pages {
                        Err(FormatError::MissingPage(id))
                    } else {
                        Ok(id)
                    }
                })
                .collect::<Result<_, _>>()?;
            Op::MemoryWrite { address, pages }
        }
        3 => Op::DescriptorWrite {
            address: r.u64()?,
            record: r.take(DESCRIPTOR)?.try_into().expect("a descriptor"),
        },
        4 => Op::CreateQueue {
            queue: r.u64()?,
            kind: r.kind()?,
        },
        5 => Op::CreateFence {
            fence: r.u64()?,
            initial: r.u64()?,
        },
        6 => Op::CreateList {
            list: r.u64()?,
            kind: r.kind()?,
        },
        7 => Op::CreateResource {
            resource: r.u64()?,
            address: r.u64()?,
            size: r.u64()?,
        },
        8 => Op::CreatePipeline {
            pipeline: r.u64()?,
            program: r.u64()?,
        },
        9 => Op::Destroy { object: r.u64()? },
        10 => Op::Reset { list: r.u64()? },
        11 => Op::Record {
            list: r.u64()?,
            command: read_command(r)?,
        },
        12 => Op::Close { list: r.u64()? },
        13 => Op::Execute {
            queue: r.u64()?,
            lists: r.list()?,
        },
        14 => Op::Signal {
            queue: r.u64()?,
            fence: r.u64()?,
            value: r.u64()?,
        },
        15 => Op::Wait {
            queue: r.u64()?,
            fence: r.u64()?,
            value: r.u64()?,
        },
        16 => Op::CpuSignal {
            fence: r.u64()?,
            value: r.u64()?,
        },
        17 => Op::CpuWait {
            fence: r.u64()?,
            value: r.u64()?,
        },
        18 => Op::Present { queue: r.u64()? },
        19 => Op::Hook {
            kind: r.u32()?,
            address: r.u64()?,
            len: r.u64()?,
            args: r.list()?,
        },
        _ => return Err(FormatError::UnknownTag(tag)),
    };
    Ok(Event { seq, thread, op })
}

fn read_command(r: &mut Reader<'_>) -> Result<Command, FormatError> {
    let tag = r.byte()?;
    Ok(match tag {
        0 => Command::SetPipeline { pipeline: r.u64()? },
        1 => Command::SetTable {
            slot: r.u32()?,
            address: r.u64()?,
            len: r.u32()?,
        },
        2 => {
            let slot = r.u32()?;
            let values = (0..r.count()?).map(|_| r.u32()).collect::<Result<_, _>>()?;
            Command::SetConstants { slot, values }
        }
        3 => Command::SetView {
            slot: r.u32()?,
            address: r.u64()?,
            len: r.u32()?,
        },
        4 => Command::Draw {
            vertices: r.u32()?,
            instances: r.u32()?,
        },
        5 => Command::Dispatch {
            x: r.u32()?,
            y: r.u32()?,
            z: r.u32()?,
        },
        6 => Command::CopyMemory {
            dst: r.u64()?,
            src: r.u64()?,
            len: r.u64()?,
        },
        7 => Command::Barrier {
            resources: r.list()?,
        },
        8 => Command::WriteValue {
            address: r.u64()?,
            value: r.u64()?,
        },
        _ => return Err(FormatError::UnknownTag(tag)),
    })
}
