//! Change points of a series by E-Divisive means (Matteson and James, JASA
//! 2014, with α = 1, as MongoDB's `signal-processing-algorithms` uses it):
//! the series is cut where the energy statistic between the two sides is
//! largest, segment after segment, while a permutation test says the cut
//! is significant. The permutations come from a seeded generator, so a
//! history gives the same change points every time.

use serde::{Deserialize, Serialize};

use crate::rng::SplitMix64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EDivisive {
    /// A cut is kept when its permutation p-value is at most this.
    pub significance: f64,
    pub permutations: usize,
    /// The fewest points a segment keeps on each side of a cut (2 or more).
    pub min_size: usize,
    pub seed: u64,
}

impl Default for EDivisive {
    fn default() -> Self {
        EDivisive {
            significance: 0.05,
            permutations: 199,
            min_size: 3,
            seed: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangePoint {
    /// The first point after the change.
    pub index: usize,
    pub statistic: f64,
    pub p_value: f64,
}

/// The best cut of the segment `s`: (index, Q̂). Q̂(τ) = mk/(m+k) Ê with
/// Ê = 2/(mk) Σ|xᵢ − yⱼ| − 2/(m(m−1)) Σ|xᵢ − xₗ| − 2/(k(k−1)) Σ|yⱼ − yₗ|,
/// the sums kept up to date as τ moves, so a segment costs O(n²).
fn best_cut(s: &[f64], offset: usize, min_size: usize) -> Option<(usize, f64)> {
    let n = s.len();
    if n < 2 * min_size {
        return None;
    }
    let distance = |i: usize, j: usize| (s[i] - s[j]).abs();
    let total: f64 = (0..n)
        .flat_map(|i| (i + 1..n).map(move |j| (i, j)))
        .map(|(i, j)| distance(i, j))
        .sum();
    let (mut left, mut right) = (0.0, total);
    let mut best: Option<(usize, f64)> = None;
    for tau in 1..n {
        let point = tau - 1;
        left += (0..point).map(|i| distance(i, point)).sum::<f64>();
        right -= (tau..n).map(|j| distance(point, j)).sum::<f64>();
        let (m, k) = (tau as f64, (n - tau) as f64);
        if tau < min_size || n - tau < min_size {
            continue;
        }
        let between = total - left - right;
        let energy =
            2.0 * between / (m * k) - 2.0 * left / (m * (m - 1.0)) - 2.0 * right / (k * (k - 1.0));
        let q = m * k / (m + k) * energy;
        if best.is_none_or(|(_, top)| q > top) {
            best = Some((offset + tau, q));
        }
    }
    best
}

/// The best cut over every segment between `cuts` (sorted, from 0 to n).
fn best_of(series: &[f64], cuts: &[usize], min_size: usize) -> Option<(usize, f64)> {
    cuts.windows(2)
        .filter_map(|w| best_cut(&series[w[0]..w[1]], w[0], min_size))
        .fold(None, |best, cut| match best {
            Some((_, top)) if top >= cut.1 => best,
            _ => Some(cut),
        })
}

/// The change points of `series`, by index.
pub fn e_divisive(series: &[f64], config: &EDivisive) -> Vec<ChangePoint> {
    let min_size = config.min_size.max(2);
    let mut rng = SplitMix64::new(config.seed);
    let mut cuts = vec![0, series.len()];
    let mut found = Vec::new();
    while let Some((index, statistic)) = best_of(series, &cuts, min_size) {
        let mut shuffled = series.to_vec();
        let mut as_large = 0;
        for _ in 0..config.permutations {
            for w in cuts.windows(2) {
                rng.shuffle(&mut shuffled[w[0]..w[1]]);
            }
            let top = best_of(&shuffled, &cuts, min_size).map_or(f64::MIN, |(_, q)| q);
            as_large += usize::from(top >= statistic);
        }
        let p_value = (as_large + 1) as f64 / (config.permutations + 1) as f64;
        if p_value > config.significance {
            break;
        }
        found.push(ChangePoint {
            index,
            statistic,
            p_value,
        });
        cuts.push(index);
        cuts.sort_unstable();
    }
    found.sort_by_key(|c| c.index);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(rng: &mut SplitMix64, n: usize) -> Vec<f64> {
        (0..n).map(|_| 100.0 + rng.normal()).collect()
    }

    fn config(seed: u64) -> EDivisive {
        EDivisive {
            seed,
            ..EDivisive::default()
        }
    }

    #[test]
    fn the_statistic_by_hand() {
        // [0, 0, 1, 1] cut at 2: between 4 × 1, within 0: Ê = 2, Q̂ = 1 × 2.
        assert_eq!(best_cut(&[0.0, 0.0, 1.0, 1.0], 0, 2), Some((2, 2.0)));
        assert_eq!(best_cut(&[0.0, 0.0, 1.0], 0, 2), None);
    }

    #[test]
    fn a_step_is_found_where_it_is() {
        let mut series = vec![10.0; 15];
        series.extend([20.0; 15]);
        let found = e_divisive(&series, &config(1));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].index, 15);
        assert!(found[0].p_value <= 0.05);
    }

    #[test]
    fn the_same_seed_gives_the_same_change_points() {
        let mut rng = SplitMix64::new(3);
        let mut series = noise(&mut rng, 30);
        series.extend(noise(&mut rng, 30).iter().map(|v| v + 1.5));
        assert_eq!(
            e_divisive(&series, &config(8)),
            e_divisive(&series, &config(8))
        );
    }

    /// An injected shift of 2σ halfway through 60 points, over 100 series.
    #[test]
    fn an_injected_shift_is_found_near_its_place() {
        let mut rng = SplitMix64::new(2026);
        let mut near = 0;
        for seed in 0..100 {
            let mut series = noise(&mut rng, 30);
            series.extend(noise(&mut rng, 30).iter().map(|v| v + 2.0));
            let found = e_divisive(&series, &config(seed));
            near += usize::from(found.iter().any(|c| c.index.abs_diff(30) <= 3));
        }
        println!("injected shift of 2 sigma found within 3 points: {near} of 100 series");
        assert!(near >= 90, "{near}");
    }

    /// Stationary noise, 40 points, over 300 series: the share of series
    /// with any change point is the false-positive rate.
    #[test]
    fn stationary_noise_rarely_gets_a_change_point() {
        let mut rng = SplitMix64::new(7);
        let series = 300;
        let flagged = (0..series)
            .filter(|seed| !e_divisive(&noise(&mut rng, 40), &config(*seed)).is_empty())
            .count();
        let rate = flagged as f64 / series as f64;
        println!(
            "false positives on stationary noise: {flagged} of {series} series ({:.1} %)",
            100.0 * rate
        );
        assert!(rate <= 0.08, "{rate}");
    }
}
