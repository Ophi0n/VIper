//! `results history`: a series for each bench instance (id, version and
//! parameters), variant and environment fingerprint, never two of them in
//! one; the runs in the order they started, each standing by its median;
//! and the change points E-Divisive finds in each series.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use viper_record::changepoint::{EDivisive, e_divisive};
use viper_record::stats::median;
use viper_record::store::Loaded;
use viper_record::{Better, Run};

use super::{better, environment, number, ok_runs};

#[derive(Debug, Serialize)]
pub struct Point {
    pub run_id: String,
    pub label: String,
    pub value: f64,
}

/// A change point: the first point after it, the medians of the segments
/// on each side.
#[derive(Debug, Serialize)]
pub struct Shift {
    pub index: usize,
    pub at: String,
    pub before: f64,
    pub after: f64,
    pub change_pct: f64,
    pub p_value: f64,
}

#[derive(Debug, Serialize)]
pub struct Series {
    pub instance: String,
    pub variant: String,
    pub fingerprint: String,
    pub environment: String,
    pub unit: String,
    pub better: Better,
    pub points: Vec<Point>,
    pub changes: Vec<Shift>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The first `n` characters of `text`.
fn head(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

fn label(run: &Run) -> String {
    let commit = run.provenance.commit.as_deref().map(|c| head(c, 8));
    let started = run.provenance.started.as_deref().map(|s| head(s, 10));
    match (commit, started) {
        (Some(commit), Some(day)) => format!("{commit} {day}"),
        (Some(text), None) | (None, Some(text)) => text,
        (None, None) => head(&run.run_id, 8),
    }
}

/// The medians of the segments between `cuts` (from 0 to n).
fn segments(values: &[f64], cuts: &[usize]) -> Vec<f64> {
    cuts.windows(2)
        .map(|w| median(&values[w[0]..w[1]]))
        .collect()
}

fn one(loaded: &Loaded, mut runs: Vec<&Run>, config: &EDivisive) -> Series {
    runs.sort_by(|a, b| a.provenance.started.cmp(&b.provenance.started));
    let points: Vec<Point> = runs
        .iter()
        .filter_map(|run| {
            Some(Point {
                run_id: run.run_id.clone(),
                label: label(run),
                value: run.location()?,
            })
        })
        .collect();
    let values: Vec<f64> = points.iter().map(|p| p.value).collect();
    let found = e_divisive(&values, config);
    let cuts: Vec<usize> = [0]
        .into_iter()
        .chain(found.iter().map(|c| c.index))
        .chain([values.len()])
        .collect();
    let levels = segments(&values, &cuts);
    let changes = found
        .iter()
        .enumerate()
        .map(|(n, change)| Shift {
            index: change.index,
            at: points[change.index].label.clone(),
            before: levels[n],
            after: levels[n + 1],
            change_pct: 100.0 * (levels[n + 1] / levels[n] - 1.0),
            p_value: change.p_value,
        })
        .collect();
    let shortest = 2 * config.min_size.max(2);
    let first = runs[0];
    Series {
        instance: first.bench.instance(),
        variant: first.variant.name.clone(),
        fingerprint: first.fingerprint(),
        environment: environment(first),
        unit: first.unit.clone(),
        better: better(loaded, first),
        note: (values.len() < shortest).then(|| {
            format!(
                "{} points: change points need {shortest} at least",
                values.len()
            )
        }),
        points,
        changes,
    }
}

pub fn series(loaded: &Loaded, config: &EDivisive) -> Vec<Series> {
    let mut groups: BTreeMap<(String, String, String), Vec<&Run>> = BTreeMap::new();
    for run in ok_runs(loaded) {
        let key = (
            run.bench.instance(),
            run.variant.name.clone(),
            run.fingerprint(),
        );
        groups.entry(key).or_default().push(run);
    }
    groups
        .into_values()
        .map(|runs| one(loaded, runs, config))
        .collect()
}

fn page(all: &[Series], config: &EDivisive) -> String {
    let mut md = format!(
        "# History\n\nA series is one bench instance, one variant, one environment; a point is a run's \
         median. Change points by E-Divisive means, permutation test at {} with {} permutations, seed {}, \
         at least {} points a side. A change point is a hypothesis to confirm by an A/B.\n\n\
         | bench instance | variant | environment | unit | points | last | change points |\n\
         |---|---|---|---|---:|---:|---|\n",
        config.significance, config.permutations, config.seed, config.min_size
    );
    if all.is_empty() {
        md.push_str("\nNo run with status ok: no series.\n");
    }
    for s in all {
        let last = s.points.last().map_or("-".to_owned(), |p| number(p.value));
        let changes = match (&s.note, s.changes.is_empty()) {
            (Some(note), _) => note.clone(),
            (None, true) => "none".to_owned(),
            (None, false) => s
                .changes
                .iter()
                .map(|c| {
                    format!(
                        "at {} ({}): {} → {} ({:+.1} %, p={:.3})",
                        c.index,
                        c.at,
                        number(c.before),
                        number(c.after),
                        c.change_pct,
                        c.p_value
                    )
                })
                .collect::<Vec<_>>()
                .join("; "),
        };
        writeln!(
            md,
            "| {} | {} | {} | {} | {} | {last} | {changes} |",
            s.instance,
            s.variant,
            s.environment,
            s.unit,
            s.points.len()
        )
        .unwrap();
    }
    md
}

pub fn run(loaded: &Loaded, config: &EDivisive, out: Option<&Path>) -> Result<()> {
    let all = series(loaded, config);
    let md = page(&all, config);
    print!("{md}");
    let Some(out) = out else { return Ok(()) };
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("history.md"), &md)?;
    let json = serde_json::json!({ "change_points": config, "series": all });
    std::fs::write(
        out.join("history.json"),
        serde_json::to_string_pretty(&json)? + "\n",
    )?;
    println!("wrote history.md and history.json in {}", out.display());
    Ok(())
}
