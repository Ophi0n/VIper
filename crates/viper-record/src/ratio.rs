//! The ratio B/A of a candidate to its reference with its confidence
//! interval, and the verdict against the practical threshold δ
//! (`recherche-mesure.md`, 8.6).

use serde::{Deserialize, Serialize};

use crate::dist::student_quantile;
use crate::rng::SplitMix64;
use crate::stats::{mean, median, quantile, std_dev};

pub const RESAMPLES: usize = 10_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    pub estimate: f64,
    pub low: f64,
    pub high: f64,
    pub level: f64,
    pub method: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Better {
    Lower,
    Higher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Improved,
    Regressed,
    Equivalent,
    Inconclusive,
}

fn percentile(mut draws: Vec<f64>, estimate: f64, level: f64, method: &str) -> Interval {
    draws.sort_by(f64::total_cmp);
    let tail = (1.0 - level) / 2.0;
    Interval {
        estimate,
        low: quantile(&draws, tail),
        high: quantile(&draws, 1.0 - tail),
        level,
        method: method.to_owned(),
    }
}

/// The percentile bootstrap of `statistic` over `values`.
pub fn bootstrap(
    values: &[f64],
    statistic: impl Fn(&[f64]) -> f64,
    resamples: usize,
    level: f64,
    rng: &mut SplitMix64,
) -> Interval {
    let draws = (0..resamples)
        .map(|_| {
            let drawn: Vec<f64> = (0..values.len())
                .map(|_| values[rng.below(values.len())])
                .collect();
            statistic(&drawn)
        })
        .collect();
    percentile(draws, statistic(values), level, "percentile-bootstrap")
}

/// A side's location: the mean of its runs' medians.
fn location(runs: &[Vec<f64>]) -> f64 {
    mean(&runs.iter().map(|run| median(run)).collect::<Vec<_>>())
}

/// Runs drawn with replacement, then each run's samples drawn with
/// replacement inside it.
fn resample(runs: &[Vec<f64>], rng: &mut SplitMix64) -> Vec<Vec<f64>> {
    (0..runs.len())
        .map(|_| {
            let run = &runs[rng.below(runs.len())];
            (0..run.len()).map(|_| run[rng.below(run.len())]).collect()
        })
        .collect()
}

/// B/A of the sides' locations, its interval by the hierarchical bootstrap
/// of Kalibera and Jones: processes, then samples inside each.
pub fn hierarchical_ratio(
    a: &[Vec<f64>],
    b: &[Vec<f64>],
    resamples: usize,
    level: f64,
    rng: &mut SplitMix64,
) -> Interval {
    let draws = (0..resamples)
        .map(|_| location(&resample(b, rng)) / location(&resample(a, rng)))
        .collect();
    let estimate = location(b) / location(a);
    percentile(draws, estimate, level, "hierarchical-bootstrap")
}

/// B/A of paired runs from their log-ratios ln(Bᵢ/Aᵢ): exp of the mean,
/// with Student's interval on the mean (for fewer than ten pairs).
pub fn student_log_ratio(log_ratios: &[f64], level: f64) -> Interval {
    let n = log_ratios.len() as f64;
    let center = mean(log_ratios);
    let half = student_quantile(0.5 + level / 2.0, n - 1.0) * std_dev(log_ratios) / n.sqrt();
    Interval {
        estimate: center.exp(),
        low: (center - half).exp(),
        high: (center + half).exp(),
        level,
        method: "student-log-ratio".to_owned(),
    }
}

/// B/A of paired runs, the percentile bootstrap of the mean log-ratio over
/// the pairs (ten pairs or more).
pub fn bootstrap_log_ratio(
    log_ratios: &[f64],
    resamples: usize,
    level: f64,
    rng: &mut SplitMix64,
) -> Interval {
    let interval = bootstrap(log_ratios, mean, resamples, level, rng);
    Interval {
        estimate: interval.estimate.exp(),
        low: interval.low.exp(),
        high: interval.high.exp(),
        method: "percentile-bootstrap-log-ratio".to_owned(),
        ..interval
    }
}

/// The verdict on B/A against δ (`threshold`, a fraction). Where lower is
/// better: regressed when the interval is above 1 and the estimate above
/// 1 + δ; improved when it is below 1 and the estimate below 1 − δ;
/// equivalent when the whole interval is inside [1 − δ, 1 + δ]; otherwise
/// inconclusive, which never means "no difference". Where higher is
/// better, the same on A/B.
pub fn verdict(ratio: &Interval, threshold: f64, better: Better) -> Verdict {
    let (estimate, low, high) = match better {
        Better::Lower => (ratio.estimate, ratio.low, ratio.high),
        Better::Higher => (1.0 / ratio.estimate, 1.0 / ratio.high, 1.0 / ratio.low),
    };
    if low >= 1.0 - threshold && high <= 1.0 + threshold {
        return Verdict::Equivalent;
    }
    if low > 1.0 && estimate > 1.0 + threshold {
        return Verdict::Regressed;
    }
    if high < 1.0 && estimate < 1.0 - threshold {
        return Verdict::Improved;
    }
    Verdict::Inconclusive
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interval(estimate: f64, low: f64, high: f64) -> Interval {
        Interval {
            estimate,
            low,
            high,
            level: 0.95,
            method: String::new(),
        }
    }

    #[test]
    fn the_four_verdicts_against_two_percent() {
        let of = |e, l, h| verdict(&interval(e, l, h), 0.02, Better::Lower);
        assert_eq!(of(1.05, 1.03, 1.07), Verdict::Regressed);
        assert_eq!(of(0.95, 0.93, 0.97), Verdict::Improved);
        assert_eq!(of(1.00, 0.99, 1.01), Verdict::Equivalent);
        assert_eq!(of(1.01, 1.005, 1.015), Verdict::Equivalent);
        assert_eq!(of(1.015, 1.005, 1.03), Verdict::Inconclusive);
        assert_eq!(of(1.05, 0.98, 1.12), Verdict::Inconclusive);
        assert_eq!(of(1.00, 0.90, 1.10), Verdict::Inconclusive);
    }

    #[test]
    fn where_higher_is_better_a_rise_is_an_improvement() {
        let fps = interval(1.10, 1.06, 1.14);
        assert_eq!(verdict(&fps, 0.02, Better::Higher), Verdict::Improved);
        assert_eq!(verdict(&fps, 0.02, Better::Lower), Verdict::Regressed);
    }

    #[test]
    fn student_interval_of_log_ratios_by_hand() {
        // Ratios 1.10 1.20 1.00 1.15 1.05 1.10: mean log 0.09358234,
        // standard deviation 0.06446265, t(0.975, 5) = 2.5705818.
        let logs: Vec<f64> = [1.10f64, 1.20, 1.00, 1.15, 1.05, 1.10]
            .iter()
            .map(|r| r.ln())
            .collect();
        let found = student_log_ratio(&logs, 0.95);
        let (center, sd, t): (f64, f64, f64) = (0.093_582_34, 0.064_462_65, 2.570_581_8);
        let half = t * sd / 6f64.sqrt();
        assert!((found.estimate - center.exp()).abs() < 1e-6);
        assert!((found.low - (center - half).exp()).abs() < 1e-6);
        assert!((found.high - (center + half).exp()).abs() < 1e-6);
    }

    #[test]
    fn a_bootstrap_is_the_same_for_the_same_seed() {
        let values: Vec<f64> = (1..=30).map(|i| (f64::from(i) * 0.37).sin()).collect();
        let run = |seed| bootstrap(&values, mean, 2000, 0.95, &mut SplitMix64::new(seed));
        assert_eq!(run(5), run(5));
        assert_ne!(run(5), run(6));
        let constant = bootstrap(&[3.0; 10], mean, 200, 0.95, &mut SplitMix64::new(1));
        assert_eq!((constant.low, constant.high), (3.0, 3.0));
    }

    #[test]
    fn the_percentile_bootstrap_of_a_mean_is_near_the_normal_interval() {
        let mut rng = SplitMix64::new(21);
        let values: Vec<f64> = (0..400).map(|_| 10.0 + rng.normal()).collect();
        let found = bootstrap(&values, mean, 4000, 0.95, &mut rng);
        let half = 1.959_964 * std_dev(&values) / 20.0;
        assert!(
            (found.high - found.low - 2.0 * half).abs() < 0.1 * half,
            "{found:?}"
        );
    }

    #[test]
    fn hierarchical_ratio_finds_a_ten_percent_slowdown() {
        let mut rng = SplitMix64::new(42);
        let mut side = |scale: f64| -> Vec<Vec<f64>> {
            (0..6)
                .map(|_| {
                    let process = scale * (1.0 + 0.01 * rng.normal());
                    (0..50)
                        .map(|_| process * (1.0 + 0.03 * rng.normal()))
                        .collect()
                })
                .collect()
        };
        let (a, b) = (side(100.0), side(110.0));
        let found = hierarchical_ratio(&a, &b, 2000, 0.95, &mut SplitMix64::new(9));
        assert!(found.low < 1.10 && 1.10 < found.high, "{found:?}");
        assert!(found.low > 1.0);
        assert_eq!(verdict(&found, 0.02, Better::Lower), Verdict::Regressed);
        let again = hierarchical_ratio(&a, &b, 2000, 0.95, &mut SplitMix64::new(9));
        assert_eq!(found, again);
    }
}
