//! From what a session measured to records: samples screened by the reference kernel of
//! their round, the drift of the CPU-GPU calibration, and the fit of each series over its
//! work axis (`recherche-gpu.md` 12.3 and 12.4). Portable: the session hands over plain
//! numbers.

use std::collections::BTreeMap;

use crate::lab::json::Json;
use crate::lab::record::{self, Fields, Run, Status, num, object, text};
use crate::lab::spec::{Params, Spec};
use crate::lab::stats;

/// A round's reference beyond this distance from the session's marks its samples.
pub const FLAG: f64 = 0.03;
/// Beyond this one, its samples are left out.
pub const DISCARD: f64 = 0.10;

/// What one variant (or the reference kernel) came to.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub name: String,
    pub series: String,
    pub params: Params,
    pub work: Option<f64>,
    pub status: Status,
    pub reason: Option<String>,
    /// Nanoseconds a dispatch, in the order taken, and the round of each.
    pub samples: Vec<f64>,
    pub rounds: Vec<u32>,
    /// The queue's timestamp and `QueryPerformanceCounter` before each block.
    pub calibrations: Vec<(u64, u64)>,
    pub counters: Fields,
    pub settings: Fields,
    pub conditions: Fields,
    /// Threads a dispatch, and the measured operations a thread makes an iteration.
    pub threads: u64,
    pub ops: u64,
}

impl Outcome {
    pub fn new(name: &str, series: &str, params: &Params, work: Option<f64>) -> Outcome {
        Outcome {
            name: name.to_owned(),
            series: series.to_owned(),
            params: params.clone(),
            work,
            status: Status::Ok,
            reason: None,
            samples: Vec::new(),
            rounds: Vec::new(),
            calibrations: Vec::new(),
            counters: Fields::new(),
            settings: Fields::new(),
            conditions: Fields::new(),
            threads: 0,
            ops: 0,
        }
    }

    pub fn refuse(&mut self, status: Status, reason: String) {
        self.status = status;
        self.reason = Some(reason);
    }

    pub fn counter(&mut self, key: &str, value: Json) {
        self.counters.insert(key.to_owned(), value);
    }
}

/// Each round's reference median, relative to the median of them all, less one.
pub fn deviations(reference: &Outcome) -> BTreeMap<u32, f64> {
    let mut by_round: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    for (&round, &ns) in reference.rounds.iter().zip(&reference.samples) {
        by_round.entry(round).or_default().push(ns);
    }
    let medians: BTreeMap<u32, f64> = by_round
        .into_iter()
        .map(|(round, s)| (round, stats::median(&s)))
        .collect();
    let all: Vec<f64> = medians.values().copied().collect();
    let session = stats::median(&all);
    medians
        .into_iter()
        .map(|(round, m)| (round, m / session - 1.0))
        .collect()
}

/// The samples kept, and how many were flagged and left out, by their round's reference.
pub fn screen(
    samples: &[f64],
    rounds: &[u32],
    deviations: &BTreeMap<u32, f64>,
) -> (Vec<f64>, usize, usize) {
    let (mut kept, mut flagged, mut discarded) = (Vec::new(), 0, 0);
    for (&ns, round) in samples.iter().zip(rounds) {
        let off = deviations.get(round).map_or(0.0, |d| d.abs());
        if off > DISCARD {
            discarded += 1;
            continue;
        }
        flagged += usize::from(off > FLAG);
        kept.push(ns);
    }
    (kept, flagged, discarded)
}

/// How far the GPU's timestamps run from the CPU's counter between two calibrations, in
/// parts per million: the median of every neighbouring pair.
pub fn drift_ppm(calibrations: &[(u64, u64)], gpu_hz: u64, cpu_hz: u64) -> Option<f64> {
    let rates: Vec<f64> = calibrations
        .windows(2)
        .filter_map(|w| {
            let gpu = w[1].0.wrapping_sub(w[0].0) as f64 / gpu_hz as f64;
            let cpu = w[1].1.wrapping_sub(w[0].1) as f64 / cpu_hz as f64;
            (cpu > 0.0).then(|| (gpu / cpu - 1.0) * 1e6)
        })
        .collect();
    (!rates.is_empty()).then(|| stats::median(&rates))
}

fn plan_fields(spec: &Spec, repetition: u32, position: usize) -> Fields {
    [
        ("id", text(&spec.name)),
        ("seed", num(spec.rounds.seed as f64)),
        ("repetition", num(repetition)),
        ("position", num(position as f64)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

/// The record of one outcome, its samples screened by `deviations`.
pub fn record(
    spec: &Spec,
    o: &Outcome,
    deviations: &BTreeMap<u32, f64>,
    repetition: u32,
    position: usize,
    clock: (u64, u64),
) -> Run {
    let (kept, flagged, discarded) = screen(&o.samples, &o.rounds, deviations);
    let mut counters = o.counters.clone();
    counters.insert(
        "reference".to_owned(),
        object([
            ("flagged", num(flagged as f64)),
            ("discarded", num(discarded as f64)),
        ]),
    );
    counters.insert("threads".to_owned(), num(o.threads as f64));
    counters.insert("ops_per_iteration".to_owned(), num(o.ops as f64));
    if let Some(drift) = drift_ppm(&o.calibrations, clock.0, clock.1) {
        counters.insert("calibration_drift_ppm".to_owned(), num(drift));
    }
    if !o.calibrations.is_empty() {
        let pairs = o
            .calibrations
            .iter()
            .map(|&(g, c)| Json::List(vec![num(g as f64), num(c as f64)]));
        counters.insert("calibrations".to_owned(), Json::List(pairs.collect()));
    }
    let summary = stats::summary(&kept)
        .map(|s| record::summary(&s))
        .unwrap_or_default();
    let (status, reason) = match (o.status, kept.is_empty()) {
        (Status::Ok | Status::Timeout, true) => (
            Status::Invalidated,
            Some("every sample was left out by its round's reference".to_owned()),
        ),
        _ => (o.status, o.reason.clone()),
    };
    Run {
        plan: plan_fields(spec, repetition, position),
        bench_id: spec.id.clone(),
        bench_version: spec.version,
        params: o.params.clone(),
        variant: o.name.clone(),
        settings: o.settings.clone(),
        status,
        reason,
        unit: "ns".to_owned(),
        samples: kept,
        counters,
        summary,
        conditions: o.conditions.clone(),
    }
}

/// A record per series with two work values or more: the line through each value's
/// median. Over iterations, what an iteration and an operation cost; over groups, what a
/// group costs; the intercept is the fixed cost either way.
pub fn fits(spec: &Spec, runs: &[Run], outcomes: &[Outcome], repetition: u32) -> Vec<Run> {
    let Some(work) = &spec.work else {
        return Vec::new();
    };
    let mut series: BTreeMap<&str, Vec<(f64, &Run, &Outcome)>> = BTreeMap::new();
    for (run, o) in runs.iter().zip(outcomes) {
        let median = run.summary.get("median").and_then(Json::as_f64);
        let measured = matches!(run.status, Status::Ok | Status::Timeout);
        if let (Some(x), Some(_), true) = (o.work, median, measured) {
            series.entry(&o.series).or_default().push((x, run, o));
        }
    }
    series
        .into_iter()
        .filter(|(_, points)| points.len() >= 2)
        .map(|(name, points)| {
            let line: Vec<(f64, f64)> = points
                .iter()
                .map(|(x, run, _)| {
                    (
                        *x,
                        run.summary
                            .get("median")
                            .and_then(Json::as_f64)
                            .unwrap_or(0.0),
                    )
                })
                .collect();
            let (_, first, o) = points[0];
            let mut params = first.params.clone();
            params.remove(&work.axis);
            params.insert("fit_axis".to_owned(), text(&work.axis));
            let fit = stats::fit(&line);
            let mut summary = Fields::new();
            if let Some(f) = &fit {
                let mut put = |k: &str, v: f64| {
                    summary.insert(k.to_owned(), num(v));
                };
                put("slope", f.slope);
                put("intercept", f.intercept);
                put("r2", f.r2);
                put("worst", f.worst);
                if work.axis == "iterations" && o.ops > 0 && f.slope > 0.0 {
                    put("ns_per_op", f.slope / o.ops as f64);
                    put("ops_per_ns", (o.threads * o.ops) as f64 / f.slope);
                }
                summary.insert(
                    "points".to_owned(),
                    Json::List(
                        f.points
                            .iter()
                            .map(|&(x, y)| Json::List(vec![num(x), num(y)]))
                            .collect(),
                    ),
                );
            }
            Run {
                plan: plan_fields(spec, repetition, 0),
                bench_id: spec.id.clone(),
                bench_version: spec.version,
                params,
                variant: format!("{name}/fit"),
                settings: first.settings.clone(),
                status: if fit.is_some() {
                    Status::Ok
                } else {
                    Status::Skipped
                },
                reason: fit
                    .is_none()
                    .then(|| "the work values do not differ".to_owned()),
                unit: "ns".to_owned(),
                samples: Vec::new(),
                counters: Fields::from([
                    ("threads".to_owned(), num(o.threads as f64)),
                    ("ops_per_iteration".to_owned(), num(o.ops as f64)),
                ]),
                summary,
                conditions: first.conditions.clone(),
            }
        })
        .collect()
}

/// A line a record for people: the variant, its status, its median and noise.
pub fn line(run: &Run) -> String {
    let get = |k: &str| run.summary.get(k).and_then(Json::as_f64);
    let measure = match (get("median"), get("noise"), get("slope")) {
        (_, _, Some(slope)) => format!(
            "slope {slope:.3} ns, intercept {:.1} ns, r2 {:.4}",
            get("intercept").unwrap_or(0.0),
            get("r2").unwrap_or(0.0)
        ),
        (Some(m), Some(n), _) => format!(
            "median {m:.1} ns, noise {:.2} %, n {}",
            100.0 * n,
            run.samples.len()
        ),
        _ => String::new(),
    };
    let reason = run
        .reason
        .as_deref()
        .map_or(String::new(), |r| format!(" ({r})"));
    format!(
        "{:<48} {:<11} {measure}{reason}",
        run.variant,
        run.status.word()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::record::Session;

    fn spec() -> Spec {
        Spec::parse(r#"{"workload": "valu", "axes": {"chains": [1, 8]}, "work": {"axis": "iterations", "values": [100, 200, 400]}}"#)
            .expect("a spec")
    }

    fn outcome(chains: u32, iterations: f64, ns: f64) -> Outcome {
        let params = Params::from([
            ("chains".to_owned(), num(chains)),
            ("iterations".to_owned(), num(iterations)),
        ]);
        let mut o = Outcome::new(
            &format!("chains={chains}/iterations={iterations}"),
            &format!("chains={chains}"),
            &params,
            Some(iterations),
        );
        o.samples = vec![ns, ns * 1.001, ns * 0.999, ns];
        o.rounds = vec![0, 1, 2, 3];
        o.threads = 1000;
        o.ops = 8;
        o
    }

    #[test]
    fn a_round_whose_reference_strays_marks_or_drops_its_samples() {
        let mut reference = outcome(8, 100.0, 1000.0);
        reference.samples = vec![1000.0, 1000.0, 1050.0, 1200.0, 1000.0];
        reference.rounds = vec![0, 1, 2, 3, 4];
        let d = deviations(&reference);
        assert!((d[&2] - 0.05).abs() < 1e-12 && (d[&3] - 0.2).abs() < 1e-12 && d[&0] == 0.0);
        let (kept, flagged, discarded) = screen(&[1.0, 2.0, 3.0, 4.0, 5.0], &[0, 1, 2, 3, 4], &d);
        assert_eq!((kept, flagged, discarded), (vec![1.0, 2.0, 3.0, 5.0], 1, 1));
        let (kept, ..) = screen(&[1.0], &[9], &d);
        assert_eq!(
            kept,
            vec![1.0],
            "a round without a reference keeps its samples"
        );
    }

    #[test]
    fn the_drift_is_the_ratio_of_the_two_clocks() {
        let gpu_hz = 100_000_000;
        let cpu_hz = 10_000_000;
        let even = [(0, 0), (100_000_000, 10_000_000), (200_000_000, 20_000_000)];
        assert_eq!(drift_ppm(&even, gpu_hz, cpu_hz), Some(0.0));
        let fast = [(0, 0), (100_000_100, 10_000_000)];
        assert!((drift_ppm(&fast, gpu_hz, cpu_hz).expect("a drift") - 1.0).abs() < 1e-6);
        assert_eq!(drift_ppm(&even[..1], gpu_hz, cpu_hz), None);
    }

    #[test]
    fn records_and_fits_are_well_formed() {
        let s = spec();
        let outcomes: Vec<Outcome> = [1, 8]
            .iter()
            .flat_map(|&c| {
                [100.0, 200.0, 400.0].map(|i| outcome(c, i, 5000.0 + f64::from(c) * 10.0 * i))
            })
            .collect();
        let no_reference = BTreeMap::new();
        let runs: Vec<Run> = outcomes
            .iter()
            .enumerate()
            .map(|(n, o)| record(&s, o, &no_reference, 0, n, (100_000_000, 10_000_000)))
            .collect();
        let fits = fits(&s, &runs, &outcomes, 0);
        assert_eq!(fits.len(), 2);
        let eight = fits
            .iter()
            .find(|f| f.variant == "chains=8/fit")
            .expect("a fit");
        let slope = eight
            .summary
            .get("slope")
            .and_then(Json::as_f64)
            .expect("a slope");
        assert!((slope - 80.0).abs() < 1e-6, "{slope}");
        let intercept = eight
            .summary
            .get("intercept")
            .and_then(Json::as_f64)
            .expect("an intercept");
        assert!((intercept - 5000.0).abs() < 1e-6, "{intercept}");
        assert_eq!(
            eight.summary.get("ns_per_op").and_then(Json::as_f64),
            Some(10.0)
        );
        assert_eq!(eight.params.get("fit_axis"), Some(&text("iterations")));
        assert!(!eight.params.contains_key("iterations"));
        let session = Session::default();
        for run in runs.iter().chain(&fits) {
            record::check(&run.line(&session)).unwrap_or_else(|e| panic!("{e}"));
        }
        assert!(line(eight).contains("slope 80.000 ns"));
        assert!(line(&runs[0]).contains("median 6000.0 ns"));
    }

    #[test]
    fn what_was_not_measured_keeps_its_status_and_has_no_fit() {
        let s = spec();
        let mut failed = outcome(1, 100.0, 1.0);
        failed.samples.clear();
        failed.rounds.clear();
        failed.refuse(Status::Failed, "dword 0 differs".to_owned());
        let run = record(&s, &failed, &BTreeMap::new(), 0, 0, (1, 1));
        assert_eq!(
            (run.status, run.reason.as_deref()),
            (Status::Failed, Some("dword 0 differs"))
        );
        assert!(fits(&s, &[run], &[failed], 0).is_empty());
        let mut lost = outcome(1, 100.0, 1.0);
        lost.rounds = vec![7; 4];
        let d = BTreeMap::from([(7, 0.5)]);
        let run = record(&s, &lost, &d, 0, 0, (1, 1));
        assert_eq!(run.status, Status::Invalidated);
    }
}
