//! Descriptive statistics of one run's samples. Every function takes the
//! samples in any order and gives NaN for none.

use crate::dist::normal_quantile;

fn sorted(values: &[f64]) -> Vec<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted
}

pub fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

/// The sample standard deviation (n - 1).
pub fn std_dev(values: &[f64]) -> f64 {
    let m = mean(values);
    let squares: f64 = values.iter().map(|v| (v - m) * (v - m)).sum();
    (squares / (values.len() as f64 - 1.0)).sqrt()
}

/// The quantile of already sorted values, between the two nearest order
/// statistics (Hyndman and Fan type 7, R's default).
fn quantile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let at = (sorted.len() - 1) as f64 * p.clamp(0.0, 1.0);
    let (low, high) = (sorted[at.floor() as usize], sorted[at.ceil() as usize]);
    low + (high - low) * at.fract()
}

pub fn quantile(values: &[f64], p: f64) -> f64 {
    quantile_sorted(&sorted(values), p)
}

pub fn median(values: &[f64]) -> f64 {
    quantile(values, 0.5)
}

/// The median absolute deviation from the median, unscaled (multiply by
/// 1.4826 for a normal standard deviation).
pub fn mad(values: &[f64]) -> f64 {
    let center = median(values);
    let deviations: Vec<f64> = values.iter().map(|v| (v - center).abs()).collect();
    median(&deviations)
}

/// The confidence interval of the median by ranks (Le Boudec, as Hoefler
/// and Belli give it): the order statistics of ranks ⌊(n − z√n)/2⌋ and
/// ⌈1 + (n + z√n)/2⌉. None for five values or fewer.
pub fn median_ci(values: &[f64], level: f64) -> Option<[f64; 2]> {
    let n = values.len();
    if n <= 5 {
        return None;
    }
    let z = normal_quantile(0.5 + level / 2.0);
    let spread = z * (n as f64).sqrt();
    let low = ((n as f64 - spread) / 2.0).floor().max(1.0) as usize;
    let high = (1.0 + (n as f64 + spread) / 2.0).ceil().min(n as f64) as usize;
    let sorted = sorted(values);
    Some([sorted[low - 1], sorted[high - 1]])
}

/// The autocorrelation at `lag` of a series, about its mean.
pub fn autocorrelation(series: &[f64], lag: usize) -> f64 {
    if lag >= series.len() {
        return f64::NAN;
    }
    let m = mean(series);
    let spread: f64 = series.iter().map(|v| (v - m) * (v - m)).sum();
    let product: f64 = series
        .iter()
        .zip(&series[lag..])
        .map(|(a, b)| (a - m) * (b - m))
        .sum();
    product / spread
}

/// The size of a sample of independent values whose mean is as precise as
/// the series': n / (1 + 2 Σ ρₖ), the sum cut at the first lag whose
/// autocorrelation is not positive, and the result between 1 and n.
pub fn effective_size(series: &[f64]) -> f64 {
    let n = series.len() as f64;
    let positive = (1..series.len() / 2)
        .map(|lag| autocorrelation(series, lag))
        .take_while(|rho| *rho > 0.0)
        .sum::<f64>();
    (n / (1.0 + 2.0 * positive)).max(1.0).min(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::SplitMix64;

    #[test]
    fn quantiles_as_r_gives_them() {
        assert_eq!(quantile(&[4.0, 1.0, 3.0, 2.0], 0.25), 1.75);
        assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), 2.5);
        assert_eq!(median(&[5.0, 1.0, 3.0]), 3.0);
        assert!(median(&[]).is_nan());
    }

    #[test]
    fn mad_of_the_textbook_example() {
        assert_eq!(mad(&[1.0, 1.0, 2.0, 2.0, 4.0, 6.0, 9.0]), 1.0);
        assert_eq!(
            std_dev(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]),
            (32.0f64 / 7.0).sqrt()
        );
    }

    #[test]
    fn the_median_interval_takes_the_ranks_of_le_boudec() {
        let values: Vec<f64> = (1..=20).map(f64::from).collect();
        // z√n = 1.96 × 4.472 = 8.765: ranks ⌊5.62⌋ = 5 and ⌈15.38⌉ = 16.
        assert_eq!(median_ci(&values, 0.95), Some([5.0, 16.0]));
        assert_eq!(median_ci(&values[..5], 0.95), None);
    }

    #[test]
    fn lag_one_autocorrelation_by_hand() {
        // Deviations -2 -1 0 1 2: products 2 + 0 + 0 + 2 = 4 over 10.
        assert_eq!(autocorrelation(&[1.0, 2.0, 3.0, 4.0, 5.0], 1), 0.4);
        let alternating = [1.0, -1.0, 1.0, -1.0, 1.0, -1.0];
        assert!(autocorrelation(&alternating, 1) < 0.0);
        assert_eq!(effective_size(&alternating), 6.0);
    }

    #[test]
    fn effective_size_of_an_autoregressive_series() {
        let mut rng = SplitMix64::new(11);
        let (rho, n) = (0.9, 20_000);
        let mut x = 0.0;
        let series: Vec<f64> = (0..n)
            .map(|_| {
                x = rho * x + rng.normal();
                x
            })
            .collect();
        assert!((autocorrelation(&series, 1) - rho).abs() < 0.02);
        // AR(1): n (1 − ρ) / (1 + ρ) = 20 000 × 0.1 / 1.9 ≈ 1 053.
        let expected = n as f64 * (1.0 - rho) / (1.0 + rho);
        let found = effective_size(&series);
        assert!(
            (found / expected - 1.0).abs() < 0.25,
            "{found} against {expected}"
        );
    }
}
