//! Replaying a trace's events on a backend, in one of three modes.
//!
//! Serial: one thread, the global order; the reference. Relay: one thread
//! per recorded thread, a turn passed in the global order: still one event
//! at a time, but each on its own thread, so state a backend keeps per
//! thread is used as it was. Parallel: each thread runs its events in its
//! order and waits only for the edges of [`Deps`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

use crate::deps::Deps;
use crate::event::{Event, Trace};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Serial,
    Relay,
    Parallel,
}

pub const MODES: [Mode; 3] = [Mode::Serial, Mode::Relay, Mode::Parallel];

pub trait Backend: Sync {
    fn apply(&self, index: usize, event: &Event);
}

pub fn replay(trace: &Trace, deps: &Deps, mode: Mode, backend: &impl Backend) {
    match mode {
        Mode::Serial => trace
            .events
            .iter()
            .enumerate()
            .for_each(|(i, e)| backend.apply(i, e)),
        Mode::Relay => relay(trace, deps, backend),
        Mode::Parallel => parallel(trace, deps, backend),
    }
}

/// The events of each thread, by its place in `deps.threads`.
fn per_thread(trace: &Trace, deps: &Deps) -> Vec<Vec<usize>> {
    let mut threads = vec![Vec::new(); deps.threads.len()];
    for i in 0..trace.events.len() {
        threads[deps.slot[i]].push(i);
    }
    threads
}

fn relay(trace: &Trace, deps: &Deps, backend: &impl Backend) {
    let turn = Mutex::new(0usize);
    let next = Condvar::new();
    std::thread::scope(|s| {
        for events in per_thread(trace, deps) {
            let (turn, next) = (&turn, &next);
            s.spawn(move || {
                for i in events {
                    drop(
                        next.wait_while(lock(turn), |t| *t != i)
                            .unwrap_or_else(|e| e.into_inner()),
                    );
                    backend.apply(i, &trace.events[i]);
                    *lock(turn) = i + 1;
                    next.notify_all();
                }
            });
        }
    });
}

fn parallel(trace: &Trace, deps: &Deps, backend: &impl Backend) {
    let done: Vec<AtomicBool> = (0..trace.events.len())
        .map(|_| AtomicBool::new(false))
        .collect();
    let gate = Mutex::new(());
    let moved = Condvar::new();
    std::thread::scope(|s| {
        for events in per_thread(trace, deps) {
            let (done, gate, moved) = (&done, &gate, &moved);
            s.spawn(move || {
                for i in events {
                    let ready = || {
                        deps.preds[i]
                            .iter()
                            .all(|&(p, _)| done[p].load(Ordering::Acquire))
                    };
                    drop(
                        moved
                            .wait_while(lock(gate), |_| !ready())
                            .unwrap_or_else(|e| e.into_inner()),
                    );
                    backend.apply(i, &trace.events[i]);
                    done[i].store(true, Ordering::Release);
                    let _held = lock(gate);
                    moved.notify_all();
                }
            });
        }
    });
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
