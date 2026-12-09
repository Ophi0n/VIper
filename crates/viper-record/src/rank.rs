//! Rank tests: Wilcoxon's signed ranks for paired runs, Mann and Whitney's
//! U for unpaired ones, and the Hodges-Lehmann shift. P-values are two-sided.
//!
//! Exact distributions are counted over the ranks as they are, ties sharing
//! their mean rank: with ties that is the exact distribution given the ties
//! (a permutation test), which R and SciPy replace by the normal law.

use serde::{Deserialize, Serialize};

use crate::dist::normal_cdf;
use crate::stats::median;

/// Paired differences up to this many (zeros left out) are tested exactly.
pub const SIGNED_RANK_EXACT: usize = 50;
/// Two samples of up to this many values together are tested exactly.
pub const RANK_SUM_EXACT: usize = 40;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Test {
    pub name: String,
    pub statistic: f64,
    pub p_value: f64,
    pub exact: bool,
}

/// Ranks from 1, ties sharing their mean rank, doubled to stay integers.
fn doubled_ranks(values: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..values.len()).collect();
    order.sort_by(|&a, &b| values[a].total_cmp(&values[b]));
    let mut ranks = vec![0; values.len()];
    let mut start = 0;
    while start < order.len() {
        let tied = order[start..]
            .iter()
            .take_while(|&&i| values[i] == values[order[start]])
            .count();
        let end = start + tied;
        for &i in &order[start..end] {
            ranks[i] = start + 1 + end;
        }
        start = end;
    }
    ranks
}

/// Σ (t³ − t) over the groups of tied values.
fn ties(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted
        .chunk_by(|a, b| a == b)
        .map(|group| {
            let t = group.len() as f64;
            t * t * t - t
        })
        .sum()
}

/// Two-sided: twice the smaller tail of `counts` (outcomes by statistic)
/// at `observed`, at most 1.
fn two_sided(counts: &[f64], observed: usize) -> f64 {
    let total: f64 = counts.iter().sum();
    let lower: f64 = counts[..=observed].iter().sum();
    let upper: f64 = counts[observed..].iter().sum();
    (2.0 * lower.min(upper) / total).min(1.0)
}

/// Two-sided with the normal law, a continuity correction of one half.
fn normal_p(statistic: f64, mean: f64, variance: f64) -> f64 {
    if variance <= 0.0 {
        return 1.0;
    }
    let z = ((statistic - mean).abs() - 0.5).max(0.0) / variance.sqrt();
    (2.0 * (1.0 - normal_cdf(z))).min(1.0)
}

/// Wilcoxon's signed-rank test of paired differences against zero. Zero
/// differences are left out (Wilcoxon's own rule); the statistic is W+.
pub fn wilcoxon_signed_rank(differences: &[f64]) -> Test {
    let nonzero: Vec<f64> = differences.iter().copied().filter(|d| *d != 0.0).collect();
    let magnitudes: Vec<f64> = nonzero.iter().map(|d| d.abs()).collect();
    let ranks = doubled_ranks(&magnitudes);
    let doubled: usize = ranks
        .iter()
        .zip(&nonzero)
        .filter(|(_, d)| **d > 0.0)
        .map(|(rank, _)| rank)
        .sum();
    let test = |p_value, exact| Test {
        name: "wilcoxon-signed-rank".to_owned(),
        statistic: doubled as f64 / 2.0,
        p_value,
        exact,
    };
    let n = nonzero.len();
    if n == 0 {
        return test(1.0, true);
    }
    if n <= SIGNED_RANK_EXACT {
        let mut counts = vec![0.0; ranks.iter().sum::<usize>() + 1];
        counts[0] = 1.0;
        for (high, rank) in ranks.iter().scan(0, |high, r| {
            *high += r;
            Some((*high, *r))
        }) {
            for sum in (rank..=high).rev() {
                counts[sum] += counts[sum - rank];
            }
        }
        return test(two_sided(&counts, doubled), true);
    }
    let n = n as f64;
    let variance = n * (n + 1.0) * (2.0 * n + 1.0) / 24.0 - ties(&magnitudes) / 48.0;
    test(
        normal_p(doubled as f64 / 2.0, n * (n + 1.0) / 4.0, variance),
        false,
    )
}

/// Mann and Whitney's test of two samples; the statistic is U of `a`, the
/// pairs where `a` is the larger, ties counting one half (R's W).
pub fn mann_whitney(a: &[f64], b: &[f64]) -> Test {
    let all: Vec<f64> = a.iter().chain(b).copied().collect();
    let ranks = doubled_ranks(&all);
    let (na, nb) = (a.len(), b.len());
    let least = na * (na + 1);
    let doubled: usize = ranks[..na].iter().sum::<usize>() - least;
    let test = |p_value, exact| Test {
        name: "mann-whitney-u".to_owned(),
        statistic: doubled as f64 / 2.0,
        p_value,
        exact,
    };
    if na == 0 || nb == 0 {
        return test(1.0, true);
    }
    if na + nb <= RANK_SUM_EXACT {
        let top = ranks.iter().sum::<usize>();
        let mut counts = vec![vec![0.0; top + 1]; na + 1];
        counts[0][0] = 1.0;
        for rank in &ranks {
            for k in (1..=na).rev() {
                for sum in (*rank..=top).rev() {
                    counts[k][sum] += counts[k - 1][sum - rank];
                }
            }
        }
        return test(two_sided(&counts[na][least..], doubled), true);
    }
    let (fa, fb, n) = (na as f64, nb as f64, (na + nb) as f64);
    let variance = fa * fb / 12.0 * ((n + 1.0) - ties(&all) / (n * (n - 1.0)));
    test(
        normal_p(doubled as f64 / 2.0, fa * fb / 2.0, variance),
        false,
    )
}

/// The Hodges-Lehmann estimate of the shift from `a` to `b`: the median of
/// every difference b − a.
pub fn hodges_lehmann(a: &[f64], b: &[f64]) -> f64 {
    let differences: Vec<f64> = a
        .iter()
        .flat_map(|x| b.iter().map(move |y| y - x))
        .collect();
    median(&differences)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{a} against {b}");
    }

    #[test]
    #[allow(clippy::approx_constant)]
    fn signed_ranks_of_the_r_documentation() {
        // R, ?wilcox.test: Hollander and Wolfe's depression scores, paired,
        // V = 40 and one-sided p = 0.01953 (10 of the 512 sign patterns).
        let x = [1.83, 0.50, 1.62, 2.48, 1.68, 1.88, 1.55, 3.06, 1.30];
        let y = [0.878, 0.647, 0.598, 2.05, 1.06, 1.29, 1.06, 3.14, 1.29];
        let d: Vec<f64> = x.iter().zip(&y).map(|(x, y)| x - y).collect();
        let test = wilcoxon_signed_rank(&d);
        assert_eq!(test.statistic, 40.0);
        assert!(test.exact);
        close(test.p_value, 20.0 / 512.0);
    }

    #[test]
    fn the_least_p_values_of_few_paired_rounds() {
        let rounds = |n: usize| wilcoxon_signed_rank(&vec![0.1; n]).p_value;
        close(rounds(5), 2.0 / 32.0);
        close(rounds(6), 2.0 / 64.0);
        close(rounds(8), 2.0 / 256.0);
    }

    #[test]
    fn signed_ranks_of_the_table_for_ten_pairs() {
        // Ten pairs, W+ = 8: 25 of the 1 024 sign patterns have W+ ≤ 8, the
        // 0.0244 of the published tables (two-sided 0.0488).
        let d = [-1.0, -2.0, 3.0, -4.0, 5.0, -6.0, -7.0, -8.0, -9.0, -10.0];
        let test = wilcoxon_signed_rank(&d);
        assert_eq!(test.statistic, 8.0);
        close(test.p_value, 50.0 / 1024.0);
    }

    #[test]
    fn signed_ranks_by_the_normal_law_with_ties() {
        // By hand: 55 differences not zero, W+ = 1 045, ties corrected.
        let d: Vec<f64> = (0..60).map(|i| f64::from((i * 7) % 11) - 4.0).collect();
        let test = wilcoxon_signed_rank(&d);
        assert!(!test.exact);
        assert_eq!(test.statistic, 1045.0);
        close(test.p_value, 0.020_921_122_942_308_315);
    }

    #[test]
    fn rank_sum_of_the_r_documentation() {
        // R, ?wilcox.test: permeability constants, W = 35, one-sided
        // p = 0.1272 (382 of the 3 003 splits).
        let x = [0.80, 0.83, 1.89, 1.04, 1.45, 1.38, 1.91, 1.64, 0.73, 1.46];
        let y = [1.15, 0.88, 0.90, 0.74, 1.21];
        let test = mann_whitney(&x, &y);
        assert_eq!(test.statistic, 35.0);
        assert!(test.exact);
        close(test.p_value, 0.254_412_254_412_254_4);
    }

    #[test]
    fn rank_sum_of_the_scipy_documentation() {
        let males = [19.0, 22.0, 16.0, 29.0, 24.0];
        let females = [20.0, 11.0, 17.0, 12.0];
        let test = mann_whitney(&males, &females);
        assert_eq!(test.statistic, 17.0);
        close(test.p_value, 1.0 / 9.0);
    }

    #[test]
    fn the_least_p_values_of_few_runs_a_side() {
        let split = |n: usize| {
            let a: Vec<f64> = (0..n).map(|i| i as f64).collect();
            let b: Vec<f64> = (0..n).map(|i| (i + n) as f64).collect();
            mann_whitney(&a, &b).p_value
        };
        close(split(3), 2.0 / 20.0);
        close(split(4), 2.0 / 70.0);
        close(split(5), 2.0 / 252.0);
    }

    #[test]
    fn rank_sum_by_the_normal_law_with_ties() {
        // By hand: U = 175.5, ties corrected, continuity corrected.
        let a: Vec<f64> = (0..25).map(|i| f64::from(i % 7)).collect();
        let b: Vec<f64> = (0..25).map(|i| f64::from(i % 9 + 1)).collect();
        let test = mann_whitney(&a, &b);
        assert!(!test.exact);
        assert_eq!(test.statistic, 175.5);
        close(test.p_value, 0.007_651_805_341_059_098);
    }

    #[test]
    fn exact_rank_sum_with_ties_counts_the_tied_ranks() {
        // a = {1, 2}, b = {2, 3}: doubled ranks 2, 5, 5, 8; the six splits
        // give U = 0.5, 0.5, 2, 2, 3.5, 3.5, so P(U ≤ 0.5) = 2/6.
        let test = mann_whitney(&[1.0, 2.0], &[2.0, 3.0]);
        assert_eq!(test.statistic, 0.5);
        close(test.p_value, 4.0 / 6.0);
    }

    #[test]
    fn hodges_lehmann_shift() {
        let a: Vec<f64> = (0..25).map(|i| f64::from(i % 7)).collect();
        let b: Vec<f64> = (0..25).map(|i| f64::from(i % 9 + 1)).collect();
        assert_eq!(hodges_lehmann(&a, &b), 2.0);
        assert_eq!(hodges_lehmann(&[1.0, 2.0, 3.0], &[11.0, 12.0, 13.0]), 10.0);
    }
}
