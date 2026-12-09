//! Statistics of the samples: robust summaries, the fit that removes a dispatch's fixed
//! cost, and NVBench's `stdrel` stopping rule (`recherche-gpu.md`, 9 and 12.3).

#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    pub n: usize,
    pub min: f64,
    pub max: f64,
    pub median: f64,
    pub mean: f64,
    pub stddev: f64,
    pub mad: f64,
    pub q1: f64,
    pub q3: f64,
    pub ci95: (f64, f64),
    /// Relative standard deviation, NVBench's noise.
    pub noise: f64,
    /// Rank autocorrelation of neighbouring samples, in the order they were taken.
    pub lag1: f64,
}

fn sorted(samples: &[f64]) -> Vec<f64> {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted
}

/// The `q` quantile of sorted values, by linear interpolation.
pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let at = q.clamp(0.0, 1.0) * (sorted.len() - 1) as f64;
    let (low, high) = (at.floor() as usize, at.ceil() as usize);
    sorted[low] + (sorted[high] - sorted[low]) * (at - low as f64)
}

pub fn median(samples: &[f64]) -> f64 {
    quantile(&sorted(samples), 0.5)
}

pub fn mean(samples: &[f64]) -> f64 {
    samples.iter().sum::<f64>() / samples.len() as f64
}

pub fn stddev(samples: &[f64]) -> f64 {
    if samples.len() < 2 {
        return 0.0;
    }
    let m = mean(samples);
    let sum: f64 = samples.iter().map(|x| (x - m).powi(2)).sum();
    (sum / (samples.len() - 1) as f64).sqrt()
}

/// Relative standard deviation; infinite where the mean is zero.
pub fn noise(samples: &[f64]) -> f64 {
    let m = mean(samples);
    if m == 0.0 {
        return f64::INFINITY;
    }
    stddev(samples) / m.abs()
}

/// A distribution-free 95 % interval of the median: the order statistics at
/// n/2 ± 1.96·√n/2.
fn median_interval(sorted: &[f64]) -> (f64, f64) {
    let n = sorted.len() as f64;
    let half = 1.96 * n.sqrt() / 2.0;
    let low = ((n / 2.0 - half).floor() as isize).clamp(0, sorted.len() as isize - 1);
    let high = ((n / 2.0 + half).ceil() as isize).clamp(0, sorted.len() as isize - 1);
    (sorted[low as usize], sorted[high as usize])
}

fn ranks(samples: &[f64]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..samples.len()).collect();
    order.sort_by(|&a, &b| samples[a].total_cmp(&samples[b]));
    let mut ranks = vec![0.0; samples.len()];
    let mut start = 0;
    while start < order.len() {
        let mut end = start;
        while end + 1 < order.len() && samples[order[end + 1]] == samples[order[start]] {
            end += 1;
        }
        let rank = (start + end) as f64 / 2.0;
        for &at in &order[start..=end] {
            ranks[at] = rank;
        }
        start = end + 1;
    }
    ranks
}

fn correlation(x: &[f64], y: &[f64]) -> f64 {
    let (mx, my) = (mean(x), mean(y));
    let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
    for (a, b) in x.iter().zip(y) {
        sxy += (a - mx) * (b - my);
        sxx += (a - mx).powi(2);
        syy += (b - my).powi(2);
    }
    if sxx == 0.0 || syy == 0.0 {
        return 0.0;
    }
    sxy / (sxx * syy).sqrt()
}

/// Spearman correlation of each sample with the next: near zero for independent
/// samples, positive under a drift.
pub fn lag1(samples: &[f64]) -> f64 {
    if samples.len() < 3 {
        return 0.0;
    }
    let r = ranks(samples);
    correlation(&r[..r.len() - 1], &r[1..])
}

pub fn summary(samples: &[f64]) -> Option<Summary> {
    if samples.is_empty() {
        return None;
    }
    let sorted = sorted(samples);
    let median = quantile(&sorted, 0.5);
    let deviations: Vec<f64> = samples.iter().map(|x| (x - median).abs()).collect();
    Some(Summary {
        n: samples.len(),
        min: sorted[0],
        max: sorted[sorted.len() - 1],
        median,
        mean: mean(samples),
        stddev: stddev(samples),
        mad: self::median(&deviations),
        q1: quantile(&sorted, 0.25),
        q3: quantile(&sorted, 0.75),
        ci95: median_interval(&sorted),
        noise: noise(samples),
        lag1: lag1(samples),
    })
}

/// A least-squares line t = intercept + slope · work: the slope is the cost of a unit of
/// work, the intercept the fixed cost of a dispatch.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    pub slope: f64,
    pub intercept: f64,
    pub r2: f64,
    /// The largest distance of a point from the line, relative to the point.
    pub worst: f64,
    pub points: Vec<(f64, f64)>,
}

pub fn fit(points: &[(f64, f64)]) -> Option<Fit> {
    let xs: Vec<f64> = points.iter().map(|p| p.0).collect();
    let ys: Vec<f64> = points.iter().map(|p| p.1).collect();
    let (mx, my) = (mean(&xs), mean(&ys));
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    if points.len() < 2 || sxx == 0.0 {
        return None;
    }
    let sxy: f64 = points.iter().map(|(x, y)| (x - mx) * (y - my)).sum();
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let line = |x: f64| intercept + slope * x;
    let residual: f64 = points.iter().map(|(x, y)| (y - line(*x)).powi(2)).sum();
    let total: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
    let worst = points
        .iter()
        .map(|(x, y)| {
            if *y == 0.0 {
                0.0
            } else {
                ((y - line(*x)) / y).abs()
            }
        })
        .fold(0.0, f64::max);
    Some(Fit {
        slope,
        intercept,
        r2: if total == 0.0 {
            1.0
        } else {
            1.0 - residual / total
        },
        worst,
        points: points.to_vec(),
    })
}

/// When a variant has enough samples (`recherche-gpu.md` 9, NVBench `stdrel`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StopRule {
    pub noise: f64,
    pub min_samples: usize,
    pub min_time_s: f64,
    pub timeout_s: f64,
}

impl Default for StopRule {
    fn default() -> Self {
        StopRule {
            noise: 0.005,
            min_samples: 10,
            min_time_s: 0.5,
            timeout_s: 15.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Running,
    Converged,
    /// The noise did not fall under the threshold in time; the samples are kept.
    TimedOut,
}

/// What the rule looks at for one variant: its samples (ns) and the noise after each.
#[derive(Debug, Clone)]
pub struct Stopping {
    pub rule: StopRule,
    pub samples: Vec<f64>,
    noises: Vec<f64>,
    /// GPU time measured so far, and wall time since the first sample.
    measured_s: f64,
    elapsed_s: f64,
}

const NOISE_FROM: usize = 5;
const NOISE_HISTORY: usize = 64;
const NOISE_CHECK_EVERY: usize = 16;
const NOISE_OF_NOISE: f64 = 0.05;

impl Stopping {
    pub fn new(rule: StopRule) -> Stopping {
        Stopping {
            rule,
            samples: Vec::new(),
            noises: Vec::new(),
            measured_s: 0.0,
            elapsed_s: 0.0,
        }
    }

    pub fn push(&mut self, ns: f64) {
        self.samples.push(ns);
        self.measured_s += ns * 1e-9;
        if self.samples.len() >= NOISE_FROM {
            self.noises.push(noise(&self.samples));
        }
    }

    pub fn elapse(&mut self, seconds: f64) {
        self.elapsed_s += seconds;
    }

    fn noise_settled(&self) -> bool {
        let n = self.noises.len();
        if n < NOISE_HISTORY || !n.is_multiple_of(NOISE_CHECK_EVERY) {
            return false;
        }
        let recent = &self.noises[n - NOISE_HISTORY..];
        stddev(recent) < NOISE_OF_NOISE * mean(recent)
    }

    pub fn progress(&self) -> Progress {
        let enough =
            self.samples.len() >= self.rule.min_samples && self.measured_s >= self.rule.min_time_s;
        let quiet = self.noises.last().is_some_and(|&n| n < self.rule.noise);
        if enough && (quiet || self.noise_settled()) {
            return Progress::Converged;
        }
        if self.elapsed_s >= self.rule.timeout_s {
            return Progress::TimedOut;
        }
        Progress::Running
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::plan::Rng;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    #[test]
    fn a_summary_holds_the_order_statistics() {
        let s = summary(&[5.0, 1.0, 4.0, 2.0, 3.0]).expect("five samples");
        assert_eq!((s.n, s.min, s.max, s.median), (5, 1.0, 5.0, 3.0));
        assert_eq!((s.q1, s.q3, s.mad), (2.0, 4.0, 1.0));
        assert!(close(s.mean, 3.0) && close(s.stddev, 2.5f64.sqrt()));
        assert!(close(s.noise, 2.5f64.sqrt() / 3.0));
        assert!(s.ci95.0 <= s.median && s.median <= s.ci95.1);
        assert_eq!(summary(&[]), None);
        let one = summary(&[7.0]).expect("one sample");
        assert_eq!((one.median, one.stddev, one.ci95), (7.0, 0.0, (7.0, 7.0)));
    }

    #[test]
    fn a_drift_shows_in_the_rank_autocorrelation() {
        let drift: Vec<f64> = (0..100).map(f64::from).collect();
        assert!(lag1(&drift) > 0.9);
        let mut rng = Rng::new(3);
        let independent: Vec<f64> = (0..2000).map(|_| rng.unit()).collect();
        assert!(lag1(&independent).abs() < 0.1, "{}", lag1(&independent));
        assert_eq!(lag1(&[1.0, 1.0, 1.0, 1.0]), 0.0);
    }

    #[test]
    fn the_fit_separates_the_fixed_cost_from_the_cost_per_unit() {
        let points: Vec<(f64, f64)> = [1024.0, 2048.0, 4096.0, 8192.0]
            .iter()
            .map(|&x| (x, 3000.0 + 0.5 * x))
            .collect();
        let f = fit(&points).expect("a line");
        assert!(close(f.slope, 0.5) && close(f.intercept, 3000.0));
        assert!(close(f.r2, 1.0) && f.worst < 1e-12);
        let noisy = [(1.0, 10.0), (2.0, 21.0), (3.0, 29.0), (4.0, 41.0)];
        let f = fit(&noisy).expect("a line");
        assert!((f.slope - 10.1).abs() < 1e-9 && (f.intercept - 0.0).abs() < 1e-9);
        assert!(f.r2 > 0.99 && f.worst > 0.0);
        assert_eq!(fit(&[(1.0, 2.0)]), None);
        assert_eq!(fit(&[(1.0, 2.0), (1.0, 3.0)]), None);
    }

    fn rule() -> StopRule {
        StopRule {
            noise: 0.01,
            min_samples: 10,
            min_time_s: 1e-6,
            timeout_s: 1.0,
        }
    }

    #[test]
    fn quiet_samples_stop_once_there_are_enough() {
        let mut s = Stopping::new(rule());
        for n in 0..9 {
            s.push(1000.0 + f64::from(n % 2));
            assert_eq!(s.progress(), Progress::Running);
        }
        s.push(1000.0);
        assert_eq!(s.progress(), Progress::Converged);
    }

    #[test]
    fn enough_samples_wait_for_enough_measured_time() {
        let mut s = Stopping::new(StopRule {
            min_time_s: 1e-3,
            ..rule()
        });
        for _ in 0..20 {
            s.push(10_000.0);
        }
        assert_eq!(s.progress(), Progress::Running);
        for _ in 0..80 {
            s.push(10_000.0);
        }
        assert_eq!(s.progress(), Progress::Converged);
    }

    #[test]
    fn noisy_samples_time_out_and_are_kept() {
        let mut s = Stopping::new(rule());
        let mut rng = Rng::new(9);
        for _ in 0..40 {
            s.push(1000.0 * (1.0 + rng.unit()));
            s.elapse(0.01);
        }
        assert_eq!(s.progress(), Progress::Running);
        s.elapse(1.0);
        assert_eq!(s.progress(), Progress::TimedOut);
        assert_eq!(s.samples.len(), 40);
    }

    #[test]
    fn a_steady_noise_above_the_threshold_still_stops() {
        let mut s = Stopping::new(rule());
        let mut rng = Rng::new(11);
        let mut stopped_at = None;
        for n in 0..4000 {
            s.push(1000.0 * (1.0 + 0.2 * rng.unit()));
            if s.progress() == Progress::Converged {
                stopped_at = Some(n + 1);
                break;
            }
        }
        let at = stopped_at.expect("the noise of the noise settles");
        assert!(at >= NOISE_FROM + NOISE_HISTORY - 1, "{at}");
        assert!(s.noises.last().is_some_and(|&n| n > 0.01));
    }
}
