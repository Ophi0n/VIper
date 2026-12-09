//! Budgets: the limits of a run in evaluations and wall time.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// A run's limits; evaluations found in the journal cost nothing.
pub struct Limits {
    max_evals: Option<usize>,
    deadline: Option<Instant>,
    used: AtomicUsize,
}

impl Limits {
    pub fn new(max_evals: Option<usize>, max_seconds: Option<f64>) -> Limits {
        Limits {
            max_evals,
            deadline: max_seconds.map(|s| Instant::now() + Duration::from_secs_f64(s)),
            used: AtomicUsize::new(0),
        }
    }

    /// Whether one more evaluation is allowed, counting it if so.
    pub fn take(&self) -> bool {
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            return false;
        }
        let max = self.max_evals.unwrap_or(usize::MAX);
        self.used
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < max).then_some(n + 1)
            })
            .is_ok()
    }

    pub fn used(&self) -> usize {
        self.used.load(Ordering::Relaxed)
    }

    /// Which limit ended the run, if one did.
    pub fn reached(&self) -> Option<&'static str> {
        if self.deadline.is_some_and(|d| Instant::now() >= d) {
            return Some("wall time");
        }
        (Some(self.used()) == self.max_evals).then_some("evaluations")
    }
}
