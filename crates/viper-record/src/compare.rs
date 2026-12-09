//! A candidate's runs against a reference's, for one bench instance in one
//! environment (`architecture.md`, "Statistiques retenues"). The unit is
//! the run: its median stands for it in the tests.
//!
//! Paired when both sides' runs carry the rounds of one plan: B/A from the
//! log-ratios of the pairs (Student's interval under ten pairs, a bootstrap
//! from ten), Wilcoxon's signed ranks. Unpaired otherwise: B/A of the mean
//! run medians by hierarchical bootstrap (runs, then samples), Mann and
//! Whitney's U. Never a verdict from fewer than two runs a side.

use std::collections::BTreeMap;

use anyhow::{Result, bail};

use crate::rank::{hodges_lehmann, mann_whitney, wilcoxon_signed_rank};
use crate::ratio::{
    Better, Verdict, bootstrap_log_ratio, hierarchical_ratio, student_log_ratio, verdict,
};
use crate::rng::SplitMix64;
use crate::schema::{Comparison, Design, Run, Side};
use crate::stats::median;

/// Paired designs of fewer rounds than this take Student's interval.
pub const STUDENT_BELOW: usize = 10;

#[derive(Debug, Clone)]
pub struct Settings {
    /// `variant` or `commit`.
    pub by: String,
    pub threshold_pct: f64,
    pub better: Better,
    pub seed: u64,
    pub resamples: usize,
    pub level: f64,
}

/// The pairs of runs of one plan's rounds, a run a side in each round.
fn pairs<'a>(a: &[&'a Run], b: &[&'a Run]) -> Option<Vec<(&'a Run, &'a Run)>> {
    let rounds = |runs: &[&'a Run]| -> Option<BTreeMap<(String, usize), &'a Run>> {
        let mut by_round = BTreeMap::new();
        for run in runs {
            let plan = run.plan.as_ref()?;
            if by_round
                .insert((plan.id.clone(), plan.round?), *run)
                .is_some()
            {
                return None;
            }
        }
        Some(by_round)
    };
    let (a, b) = (rounds(a)?, rounds(b)?);
    let pairs: Vec<_> = a
        .iter()
        .filter_map(|(round, run)| Some((*run, *b.get(round)?)))
        .collect();
    (pairs.len() >= 2).then_some(pairs)
}

fn side(label: &str, runs: &[&Run]) -> Side {
    let medians: Vec<f64> = runs.iter().filter_map(|r| r.location()).collect();
    Side {
        label: label.to_owned(),
        runs: runs.iter().map(|r| r.run_id.clone()).collect(),
        median: median(&medians),
    }
}

/// The comparison of `candidate` (B) with `reference` (A), each a label and
/// its runs; all of one bench instance and one fingerprint.
pub fn compare(
    reference: (&str, &[&Run]),
    candidate: (&str, &[&Run]),
    settings: &Settings,
) -> Result<Comparison> {
    let (a, b) = (reference.1, candidate.1);
    let Some(first) = a.first().or(b.first()) else {
        bail!("no runs");
    };
    let located =
        |runs: &[&Run]| -> Option<Vec<f64>> { runs.iter().map(|r| r.location()).collect() };
    let (Some(values_a), Some(values_b)) = (located(a), located(b)) else {
        bail!("a run has no value");
    };
    if values_a.is_empty() || values_b.is_empty() {
        bail!("one side has no run");
    }
    if values_a
        .iter()
        .chain(&values_b)
        .any(|v| !(v.is_finite() && *v > 0.0))
    {
        bail!("a run's value is not positive: no ratio");
    }
    let mut rng = SplitMix64::new(settings.seed);
    let paired = pairs(a, b);
    let (design, ratio, test, used_a, used_b) = match &paired {
        Some(pairs) => {
            let logs: Vec<f64> = pairs
                .iter()
                .map(|(a, b)| (b.location().unwrap() / a.location().unwrap()).ln())
                .collect();
            let ratio = if pairs.len() < STUDENT_BELOW {
                student_log_ratio(&logs, settings.level)
            } else {
                bootstrap_log_ratio(&logs, settings.resamples, settings.level, &mut rng)
            };
            let (used_a, used_b): (Vec<&Run>, Vec<&Run>) = pairs.iter().copied().unzip();
            (
                Design::Paired,
                ratio,
                wilcoxon_signed_rank(&logs),
                used_a,
                used_b,
            )
        }
        None => {
            let samples = |runs: &[&Run]| runs.iter().map(|r| r.values()).collect::<Vec<_>>();
            let ratio = hierarchical_ratio(
                &samples(a),
                &samples(b),
                settings.resamples,
                settings.level,
                &mut rng,
            );
            let test = mann_whitney(&values_a, &values_b);
            (Design::Unpaired, ratio, test, a.to_vec(), b.to_vec())
        }
    };
    let left_out = a.len() + b.len() - used_a.len() - used_b.len();
    let too_few = used_a.len() < 2 || used_b.len() < 2;
    let reason = match (too_few, left_out) {
        (true, _) => Some("fewer than two runs a side: no verdict".to_owned()),
        (false, 0) => None,
        (false, n) => Some(format!(
            "{n} runs without a partner in their round left out"
        )),
    };
    let verdict = if too_few {
        Verdict::Inconclusive
    } else {
        verdict(&ratio, settings.threshold_pct / 100.0, settings.better)
    };
    Ok(Comparison {
        comparison_id: String::new(),
        bench: first.bench.clone(),
        fingerprint: first.fingerprint(),
        unit: first.unit.clone(),
        better: settings.better,
        by: settings.by.clone(),
        reference: side(reference.0, &used_a),
        candidate: side(candidate.0, &used_b),
        design,
        ratio,
        test,
        shift: Some(hodges_lehmann(&values_a, &values_b)),
        threshold_pct: settings.threshold_pct,
        verdict,
        reason,
        seed: settings.seed,
    }
    .sealed())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Host;
    use crate::schema::{BenchRef, PlanRef, Provenance, Status, Summary, Variant};

    fn run(variant: &str, round: Option<usize>, samples: Vec<f64>) -> Run {
        Run {
            run_id: String::new(),
            plan: round.map(|round| PlanRef {
                id: "p".to_owned(),
                seed: Some(1),
                position: None,
                round: Some(round),
            }),
            bench: BenchRef {
                id: "cpu.x".to_owned(),
                version: 1,
                params: BTreeMap::new(),
            },
            variant: Variant {
                name: variant.to_owned(),
                settings: BTreeMap::new(),
            },
            provenance: Provenance {
                tool: "test".to_owned(),
                ..Provenance::default()
            },
            host: Host::default(),
            toolchain: BTreeMap::new(),
            conditions: BTreeMap::new(),
            status: Status::Ok,
            reason: None,
            unit: "ns".to_owned(),
            summary: Summary::of(&samples),
            samples,
            counters: BTreeMap::new(),
        }
        .sealed()
    }

    fn settings() -> Settings {
        Settings {
            by: "variant".to_owned(),
            threshold_pct: 2.0,
            better: Better::Lower,
            seed: 4,
            resamples: 2000,
            level: 0.95,
        }
    }

    fn sides(shift: f64, rounds: bool) -> (Vec<Run>, Vec<Run>) {
        let mut rng = SplitMix64::new(77);
        let mut side = |name: &str, scale: f64| -> Vec<Run> {
            (1..=8)
                .map(|round| {
                    let drift = 1.0 + 0.002 * round as f64;
                    let samples = (0..30)
                        .map(|_| scale * drift * (1.0 + 0.01 * rng.normal()))
                        .collect();
                    run(name, rounds.then_some(round), samples)
                })
                .collect()
        };
        (side("A", 100.0), side("B", 100.0 * shift))
    }

    fn compared(a: &[Run], b: &[Run]) -> Comparison {
        let a: Vec<&Run> = a.iter().collect();
        let b: Vec<&Run> = b.iter().collect();
        compare(("A", &a), ("B", &b), &settings()).unwrap()
    }

    #[test]
    fn paired_rounds_find_a_five_percent_slowdown() {
        let (a, b) = sides(1.05, true);
        let found = compared(&a, &b);
        assert_eq!(found.design, Design::Paired);
        assert_eq!(found.ratio.method, "student-log-ratio");
        assert_eq!(found.test.name, "wilcoxon-signed-rank");
        assert!(
            (found.ratio.estimate - 1.05).abs() < 0.01,
            "{:?}",
            found.ratio
        );
        assert_eq!(found.verdict, Verdict::Regressed);
        assert!((found.test.p_value - 2.0 / 256.0).abs() < 1e-12);
    }

    #[test]
    fn unpaired_runs_take_the_hierarchical_bootstrap() {
        let (a, b) = sides(0.95, false);
        let found = compared(&a, &b);
        assert_eq!(found.design, Design::Unpaired);
        assert_eq!(found.ratio.method, "hierarchical-bootstrap");
        assert_eq!(found.test.name, "mann-whitney-u");
        assert_eq!(found.verdict, Verdict::Improved);
        assert!(found.shift.unwrap() < 0.0);
    }

    #[test]
    fn the_same_runs_both_sides_are_equivalent() {
        let (a, _) = sides(1.0, true);
        let found = compared(&a, &a);
        assert_eq!(found.verdict, Verdict::Equivalent);
        assert_eq!(found.ratio.estimate, 1.0);
    }

    #[test]
    fn one_run_a_side_never_gives_a_verdict() {
        let (a, b) = sides(1.5, false);
        let found = compared(&a[..1], &b[..1]);
        assert_eq!(found.verdict, Verdict::Inconclusive);
        assert!(found.reason.unwrap().contains("fewer than two"));
    }

    #[test]
    fn a_comparison_is_the_same_for_the_same_seed_and_its_id_follows_its_content() {
        let (a, b) = sides(1.01, false);
        let first = compared(&a, &b);
        assert_eq!(first, compared(&a, &b));
        assert_eq!(first.comparison_id.len(), 16);
    }

    #[test]
    fn runs_without_a_partner_are_left_out_and_said() {
        let (a, mut b) = sides(1.05, true);
        b.pop();
        let found = compared(&a, &b);
        assert_eq!(found.design, Design::Paired);
        assert_eq!(found.reference.runs.len(), 7);
        assert!(found.reason.unwrap().contains("1 runs without a partner"));
    }

    #[test]
    fn values_that_are_not_positive_have_no_ratio() {
        let a = [run("A", None, vec![0.0, 0.0]), run("A", None, vec![0.0])];
        let b = [run("B", None, vec![1.0]), run("B", None, vec![1.0])];
        let (a, b): (Vec<&Run>, Vec<&Run>) = (a.iter().collect(), b.iter().collect());
        assert!(compare(("A", &a), ("B", &b), &settings()).is_err());
    }
}
