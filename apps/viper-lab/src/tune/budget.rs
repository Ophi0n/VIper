//! Budgets: the limits of a run in evaluations and wall time, and what a GPU
//! measurement of a program is worth, after Ansor's task scheduler: the program's
//! time in the game × the gain predicted for it × the chance that the gain shows
//! above the noise of the passes measured.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use viper_record::dist::{normal_cdf, normal_quantile};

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

/// The chance that a two-sided paired test at 5 % over `passes` rounds finds a time
/// of `ms` changed by the fraction `gain`, its passes spread by `cv` (relative) and by
/// `floor_ms` at least (the log gives three decimals).
pub fn detectability(ms: f64, gain: f64, cv: f64, floor_ms: f64, passes: usize) -> f64 {
    if ms <= 0.0 || gain <= 0.0 || passes < 2 {
        return 0.0;
    }
    let spread = cv.max(floor_ms / ms);
    let error = spread * (2.0 / passes as f64).sqrt();
    normal_cdf(gain / error - normal_quantile(0.975))
}

/// What measuring a program is worth: ms × predicted gain × detectability.
pub fn priority(ms: f64, gain: f64, detect: f64) -> f64 {
    ms * gain * detect
}
