//! Calls on several threads at once, for Criterion's `iter_custom`: the threads start
//! together behind a barrier and each times its own calls, so their creation is not timed.

use std::sync::Barrier;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

/// Runs `calls(t)` on threads `0..threads` at once, and `beside` on one more thread until
/// they are done (it reads the flag it is given), and gives the mean of the time each
/// calling thread took. Criterion divides it by its iteration count: the time per call
/// and per thread. The calls of all the threads together go `threads` times as fast.
pub fn per_thread(threads: usize, beside: Option<&(dyn Fn(&AtomicBool) + Sync)>, calls: impl Fn(usize) + Sync) -> Duration {
    let start = Barrier::new(threads);
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        if let Some(beside) = beside {
            s.spawn(|| beside(&done));
        }
        let timed: Vec<_> = (0..threads)
            .map(|t| {
                let (start, calls) = (&start, &calls);
                s.spawn(move || {
                    start.wait();
                    let begun = Instant::now();
                    calls(t);
                    begun.elapsed()
                })
            })
            .collect();
        let total: Duration = timed.into_iter().map(|t| t.join().expect("a calling thread")).sum();
        done.store(true, Relaxed);
        total / threads as u32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_thread_calls_and_the_one_beside_stops() {
        let called = std::sync::atomic::AtomicUsize::new(0);
        let beside = |done: &AtomicBool| while !done.load(Relaxed) {};
        let took = per_thread(4, Some(&beside), |t| {
            called.fetch_add(t + 1, Relaxed);
            std::thread::sleep(Duration::from_millis(2));
        });
        assert_eq!(called.load(Relaxed), 1 + 2 + 3 + 4);
        assert!(took >= Duration::from_millis(2), "{took:?}");
    }
}
