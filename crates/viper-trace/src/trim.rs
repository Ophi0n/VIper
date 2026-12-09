//! A window of frames cut out of a trace, with what it needs to start.
//!
//! The events before the window run on the mock layer; the state it ends in
//! becomes a prologue, on a thread of its own: the mappings, every page of
//! title memory that is not zero (what the shaders wrote too, as a recorder
//! reads memory when its window opens), the live objects as they were made
//! (a fence at the value it has reached), and the lists the window runs
//! before resetting them, recorded again. The queues must be idle where the
//! window opens, as a recorder waits for them to be.

use std::collections::HashSet;
use std::ops::RangeInclusive;

use crate::deps::Deps;
use crate::event::{ObjectId, Op, PageId, PageStore, ThreadId, Trace};
use crate::mock::{Mock, Snapshot};
use crate::replay::Backend;

pub const SNAPSHOT_THREAD: ThreadId = 0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrimError {
    EmptyWindow,
    /// A queue still holds work where the window opens.
    Busy,
}

pub fn trim(trace: &Trace, frames: RangeInclusive<u32>) -> Result<Trace, TrimError> {
    let frame_of = trace.frames();
    let start = frame_of
        .iter()
        .position(|f| frames.contains(f))
        .ok_or(TrimError::EmptyWindow)?;
    let end = 1 + frame_of
        .iter()
        .rposition(|f| frames.contains(f))
        .expect("a frame found");
    let deps = Deps::build(trace);
    let mock = Mock::new(trace, &deps);
    trace.events[..start]
        .iter()
        .enumerate()
        .for_each(|(i, e)| mock.apply(i, e));
    let snapshot = mock.snapshot();
    if !snapshot.idle {
        return Err(TrimError::Busy);
    }
    let mut out = Trace::new(trace.page_size());
    prologue(
        trace,
        &snapshot,
        &needed_lists(&trace.events[start..end]),
        &mut out,
    );
    for event in &trace.events[start..end] {
        let op = repage(&event.op, &trace.pages, &mut out.pages);
        out.push(event.thread, op);
    }
    Ok(out)
}

/// Lists the window uses before resetting them: their contents are state.
fn needed_lists(window: &[crate::event::Event]) -> HashSet<ObjectId> {
    let mut seen = HashSet::new();
    let mut needed = HashSet::new();
    for op in window.iter().map(|e| &e.op) {
        let lists: Vec<ObjectId> = match op {
            Op::Reset { list } => {
                seen.insert(*list);
                continue;
            }
            Op::Record { list, .. } | Op::Close { list } => vec![*list],
            Op::Execute { lists, .. } => lists.clone(),
            _ => continue,
        };
        for list in lists {
            if seen.insert(list) {
                needed.insert(list);
            }
        }
    }
    needed
}

fn prologue(trace: &Trace, snapshot: &Snapshot, needed: &HashSet<ObjectId>, out: &mut Trace) {
    for &(address, size) in &snapshot.mappings {
        out.push(SNAPSHOT_THREAD, Op::Map { address, size });
    }
    memory(snapshot, out);
    for &e in &snapshot.created {
        let mut op = trace.events[e].op.clone();
        if let Op::CreateFence { fence, initial } = &mut op {
            *initial = snapshot.fences[fence];
        }
        out.push(SNAPSHOT_THREAD, op);
    }
    for (list, closed, commands) in &snapshot.lists {
        let list = *list;
        if needed.contains(&list) {
            for command in commands {
                out.push(
                    SNAPSHOT_THREAD,
                    Op::Record {
                        list,
                        command: command.clone(),
                    },
                );
            }
        }
        if *closed {
            out.push(SNAPSHOT_THREAD, Op::Close { list });
        }
    }
}

/// The pages that are not zero, as one write per run of them.
fn memory(snapshot: &Snapshot, out: &mut Trace) {
    let page = out.page_size() as u64;
    let mut run: Option<(u64, Vec<PageId>)> = None;
    for (address, bytes) in snapshot.memory.pages() {
        if bytes.iter().all(|&b| b == 0) {
            continue;
        }
        let id = out.pages.insert(bytes);
        match &mut run {
            Some((start, ids)) if *start + ids.len() as u64 * page == address => ids.push(id),
            _ => {
                if let Some((address, pages)) = run.replace((address, vec![id])) {
                    out.push(SNAPSHOT_THREAD, Op::MemoryWrite { address, pages });
                }
            }
        }
    }
    if let Some((address, pages)) = run {
        out.push(SNAPSHOT_THREAD, Op::MemoryWrite { address, pages });
    }
}

fn repage(op: &Op, from: &PageStore, to: &mut PageStore) -> Op {
    let Op::MemoryWrite { address, pages } = op else {
        return op.clone();
    };
    let pages = pages
        .iter()
        .map(|&p| to.insert(from.get(p).expect("a stored page")))
        .collect();
    Op::MemoryWrite {
        address: *address,
        pages,
    }
}
