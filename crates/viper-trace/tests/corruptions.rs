//! Each kind of damage done to valid traces is named by validation, and
//! the replay's digests point at the first piece of work a changed page
//! reaches.

use viper_trace::deps::Deps;
use viper_trace::event::{Command, Event, Op, QueueKind, Trace};
use viper_trace::mock::{Memory, Mock, first_divergence};
use viper_trace::replay::{Mode, replay};
use viper_trace::synth::{HEAP, Shape, generate};
use viper_trace::validate::{Problem, validate};

const SEEDS: u64 = 40;

fn traces() -> impl Iterator<Item = (u64, Trace)> {
    (0..SEEDS).map(|seed| {
        (
            seed,
            generate(&Shape {
                frames: 4,
                ..Shape::new(seed)
            }),
        )
    })
}

fn renumber(trace: &mut Trace) {
    for (i, e) in trace.events.iter_mut().enumerate() {
        e.seq = i as u64;
    }
}

fn find(trace: &Trace, nth: usize, wanted: impl Fn(&Op) -> bool) -> usize {
    trace
        .events
        .iter()
        .enumerate()
        .filter(|(_, e)| wanted(&e.op))
        .nth(nth)
        .expect("such an event")
        .0
}

fn insert(trace: &mut Trace, at: usize, thread: u32, op: Op) {
    trace.events.insert(at, Event { seq: 0, thread, op });
    renumber(trace);
}

/// Damages every trace with `damage` and asks for a problem `expected`
/// accepts.
fn caught(damage: impl Fn(&mut Trace), expected: impl Fn(&Problem) -> bool) {
    for (seed, mut trace) in traces() {
        damage(&mut trace);
        let problems = validate(&trace);
        assert!(
            problems.iter().any(&expected),
            "seed {seed}: not caught, found {problems:?}"
        );
    }
}

#[test]
fn an_object_never_created() {
    caught(
        |t| {
            let at = find(t, 0, |op| matches!(op, Op::CreatePipeline { .. }));
            t.events.remove(at);
            renumber(t);
        },
        |p| matches!(p, Problem::Unknown { .. }),
    );
}

#[test]
fn an_object_used_after_its_destruction() {
    caught(
        |t| {
            for pipeline in t
                .events
                .iter()
                .filter_map(|e| match e.op {
                    Op::CreatePipeline { pipeline, .. } => Some(pipeline),
                    _ => None,
                })
                .collect::<Vec<_>>()
            {
                let at = 1 + find(
                    t,
                    0,
                    |op| matches!(op, Op::CreatePipeline { pipeline: p, .. } if *p == pipeline),
                );
                insert(t, at, 1, Op::Destroy { object: pipeline });
            }
        },
        |p| matches!(p, Problem::UsedAfterDestroy { .. }),
    );
}

#[test]
fn an_object_created_twice() {
    caught(
        |t| {
            let at = find(t, 0, |op| matches!(op, Op::CreateQueue { .. }));
            let again = t.events[at].clone();
            insert(t, at + 1, again.thread, again.op);
        },
        |p| matches!(p, Problem::CreatedTwice { .. }),
    );
}

#[test]
fn a_signal_going_back() {
    caught(
        |t| {
            let at = find(t, 1, |op| matches!(op, Op::Signal { .. }));
            if let Op::Signal { value, .. } = &mut t.events[at].op {
                *value = 0;
            }
        },
        |p| matches!(p, Problem::FenceNotMonotonic { .. }),
    );
}

#[test]
fn a_wait_on_the_cpu_ahead_of_its_signal() {
    caught(
        |t| {
            let at = find(t, 0, |op| matches!(op, Op::CpuWait { .. }));
            if let Op::CpuWait { value, .. } = &mut t.events[at].op {
                *value += 1000;
            }
        },
        |p| matches!(p, Problem::WaitedAhead { .. }),
    );
}

#[test]
fn a_queue_wait_never_signalled() {
    caught(
        |t| {
            let at = find(t, 0, |op| matches!(op, Op::Wait { .. }));
            if let Op::Wait { value, .. } = &mut t.events[at].op {
                *value += 1000;
            }
        },
        |p| matches!(p, Problem::WaitNeverSignalled { .. }),
    );
}

#[test]
fn a_write_outside_title_memory() {
    caught(
        |t| {
            let at = find(t, 0, |op| matches!(op, Op::DescriptorWrite { .. }));
            if let Op::DescriptorWrite { address, .. } = &mut t.events[at].op {
                *address = 0x7000_0000;
            }
        },
        |p| matches!(p, Problem::WriteOutsideMemory { .. }),
    );
}

#[test]
fn a_gpu_write_outside_title_memory() {
    caught(
        |t| {
            let at = find(t, 0, |op| {
                matches!(
                    op,
                    Op::Record {
                        command: Command::CopyMemory { .. },
                        ..
                    }
                )
            });
            if let Op::Record {
                command: Command::CopyMemory { dst, .. },
                ..
            } = &mut t.events[at].op
            {
                *dst = 0x7000_0000;
            }
        },
        |p| matches!(p, Problem::WriteOutsideMemory { .. }),
    );
}

#[test]
fn a_page_write_off_its_page() {
    caught(
        |t| {
            let at = find(t, 0, |op| matches!(op, Op::MemoryWrite { .. }));
            if let Op::MemoryWrite { address, .. } = &mut t.events[at].op {
                *address += 8;
            }
        },
        |p| matches!(p, Problem::Misaligned { .. }),
    );
}

#[test]
fn a_page_missing_from_the_store() {
    caught(
        |t| {
            let at = find(t, 0, |op| matches!(op, Op::MemoryWrite { .. }));
            if let Op::MemoryWrite { pages, .. } = &mut t.events[at].op {
                pages[0] = 1 << 30;
            }
        },
        |p| matches!(p, Problem::MissingPage { .. }),
    );
}

#[test]
fn a_list_run_before_it_is_closed() {
    caught(
        |t| {
            let reset = find(t, 0, |op| matches!(op, Op::Reset { .. }));
            let Op::Reset { list } = t.events[reset].op else {
                unreachable!()
            };
            let close = reset
                + find(
                    &Trace {
                        events: t.events[reset..].to_vec(),
                        ..t.clone()
                    },
                    0,
                    |op| matches!(op, Op::Close { list: l } if *l == list),
                );
            t.events.remove(close);
            renumber(t);
        },
        |p| matches!(p, Problem::ListNotClosed { .. }),
    );
}

#[test]
fn a_list_recorded_once_closed() {
    caught(
        |t| {
            let record = find(t, 0, |op| matches!(op, Op::Record { .. }));
            let copy = t.events[record].clone();
            let Op::Record { list, .. } = copy.op else {
                unreachable!()
            };
            let close = record
                + find(
                    &Trace {
                        events: t.events[record..].to_vec(),
                        ..t.clone()
                    },
                    0,
                    |op| matches!(op, Op::Close { list: l } if *l == list),
                );
            insert(t, close + 1, copy.thread, copy.op);
        },
        |p| matches!(p, Problem::ListNotRecording { .. }),
    );
}

#[test]
fn a_list_run_on_the_wrong_queue() {
    caught(
        |t| {
            let copy_queue = t
                .events
                .iter()
                .find_map(|e| match e.op {
                    Op::CreateQueue {
                        queue,
                        kind: QueueKind::Copy,
                    } => Some(queue),
                    _ => None,
                })
                .expect("a copy queue");
            let at = find(
                t,
                0,
                |op| matches!(op, Op::Execute { queue, .. } if *queue != copy_queue),
            );
            if let Op::Execute { queue, .. } = &mut t.events[at].op {
                *queue = copy_queue;
            }
        },
        |p| matches!(p, Problem::ListKindMismatch { .. }),
    );
}

#[test]
fn a_sequence_number_repeated() {
    caught(
        |t| t.events[10].seq = t.events[9].seq,
        |p| matches!(p, Problem::SeqNotIncreasing { .. }),
    );
}

#[test]
fn memory_mapped_twice() {
    caught(
        |t| {
            insert(
                t,
                20,
                1,
                Op::Map {
                    address: HEAP,
                    size: 4096,
                },
            )
        },
        |p| matches!(p, Problem::MapOverlap { .. }),
    );
}

#[test]
fn memory_unmapped_that_was_not_mapped() {
    caught(
        |t| {
            insert(
                t,
                20,
                1,
                Op::Unmap {
                    address: 0x7000_0000,
                    size: 4096,
                },
            )
        },
        |p| matches!(p, Problem::UnmapUnknown { .. }),
    );
}

/// A small title: thread 2 rewrites memory a submission reads while the
/// submission waits for a signal that comes later; with `wait`, thread 2
/// first waits on the CPU for a fence signalled after the submission.
fn held(wait: bool) -> Trace {
    let mut t = Trace::new(4096);
    let page = t.pages.insert(&[7; 4096]);
    let (q1, q2, f, done, list) = (0x10, 0x20, 0x30, 0x40, 0x50);
    let ops = [
        (
            1,
            Op::Map {
                address: 0x1000,
                size: 4096,
            },
        ),
        (
            1,
            Op::CreateQueue {
                queue: q1,
                kind: QueueKind::Direct,
            },
        ),
        (
            1,
            Op::CreateQueue {
                queue: q2,
                kind: QueueKind::Direct,
            },
        ),
        (
            1,
            Op::CreateFence {
                fence: f,
                initial: 0,
            },
        ),
        (
            1,
            Op::CreateFence {
                fence: done,
                initial: 0,
            },
        ),
        (
            1,
            Op::CreateList {
                list,
                kind: QueueKind::Direct,
            },
        ),
        (
            1,
            Op::Record {
                list,
                command: Command::SetView {
                    slot: 0,
                    address: 0x1000,
                    len: 64,
                },
            },
        ),
        (
            1,
            Op::Record {
                list,
                command: Command::Draw {
                    vertices: 3,
                    instances: 1,
                },
            },
        ),
        (1, Op::Close { list }),
        (
            1,
            Op::Wait {
                queue: q1,
                fence: f,
                value: 1,
            },
        ),
        (
            1,
            Op::Execute {
                queue: q1,
                lists: vec![list],
            },
        ),
        (
            1,
            Op::Signal {
                queue: q1,
                fence: done,
                value: 1,
            },
        ),
        (
            1,
            Op::Signal {
                queue: q2,
                fence: f,
                value: 1,
            },
        ),
    ];
    for (thread, op) in ops {
        t.push(thread, op);
    }
    if wait {
        t.push(
            2,
            Op::CpuWait {
                fence: done,
                value: 1,
            },
        );
    }
    t.push(
        2,
        Op::MemoryWrite {
            address: 0x1000,
            pages: vec![page],
        },
    );
    t
}

#[test]
fn a_write_under_a_held_submission_is_a_race() {
    let trace = held(false);
    let problems = validate(&trace);
    assert_eq!(
        problems,
        vec![Problem::Race {
            event: 13,
            execution: 10
        }]
    );
}

#[test]
fn a_write_after_waiting_for_the_submission_is_not() {
    assert_eq!(validate(&held(true)), vec![]);
}

/// The second queue's work writes what the first one's reads; with
/// `wait`, the second queue first waits for the first one's signal.
fn two_queues(wait: bool) -> Trace {
    let mut trace = held(true);
    trace.events.truncate(13);
    let list = 0x60;
    let mut ops = vec![
        Op::CreateList {
            list,
            kind: QueueKind::Direct,
        },
        Op::Record {
            list,
            command: Command::WriteValue {
                address: 0x1000,
                value: 1,
            },
        },
        Op::Close { list },
        Op::Execute {
            queue: 0x20,
            lists: vec![list],
        },
    ];
    if wait {
        ops.insert(
            3,
            Op::Wait {
                queue: 0x20,
                fence: 0x40,
                value: 1,
            },
        );
    }
    for op in ops {
        trace.push(1, op);
    }
    trace
}

#[test]
fn queues_ordered_by_a_fence_do_not_race() {
    assert_eq!(validate(&two_queues(true)), vec![]);
    assert!(
        validate(&two_queues(false))
            .iter()
            .any(|p| matches!(p, Problem::Race { .. }))
    );
}

#[test]
fn a_changed_page_is_found_at_the_first_draw_reading_it() {
    for (seed, trace) in traces() {
        let deps = Deps::build(&trace);
        let run = |t: &Trace| {
            let mock = Mock::new(t, &deps);
            replay(t, &deps, Mode::Serial, &mock);
            mock.finish().work
        };
        let reference = run(&trace);
        let at = find(
            &trace,
            2,
            |op| matches!(op, Op::MemoryWrite { address, .. } if *address < HEAP),
        );
        let mut changed = trace.clone();
        let fresh = changed.pages.insert(&vec![0xa5; trace.page_size()]);
        if let Op::MemoryWrite { pages, .. } = &mut changed.events[at].op {
            pages.fill(fresh);
        }
        let (event, command) = first_divergence(&reference, &run(&changed)).expect("a divergence");
        assert!(
            event > at,
            "seed {seed}: diverged at {event} before the write at {at}"
        );
        let reads = |op: &Op| matches!(op, Op::Execute { .. } | Op::Hook { .. });
        assert!(
            reads(&trace.events[event].op),
            "seed {seed}: {:?} command {command}",
            trace.events[event].op
        );
    }
}

#[test]
fn memory_reads_back_what_was_written_and_cleared() {
    let mut m = Memory::new(64);
    m.write(60, &[1; 10]);
    assert_eq!(m.read(58, 14), [0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0]);
    m.clear(62, 5);
    assert_eq!(m.read(58, 14), [0, 0, 1, 1, 0, 0, 0, 0, 0, 1, 1, 1, 0, 0]);
    m.clear(0, 1 << 20);
    assert_eq!(m.read(0, 256), vec![0; 256]);
    assert!(m.pages().all(|(_, p)| p.iter().all(|&b| b == 0)));
}
