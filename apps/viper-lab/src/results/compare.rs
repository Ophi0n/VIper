//! `results compare`: the runs of a reference and of a candidate, by
//! variant or by commit, compared for each bench instance and environment
//! (never across two environments), as `viper.comparison/1` records and a
//! table.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use anyhow::Result;
use clap::ValueEnum;
use viper_record::compare::{Settings, compare};
use viper_record::store::{Loaded, append_new};
use viper_record::{Comparison, Record, Run};

use super::{better, environment, number, ok_runs};

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum By {
    Variant,
    Commit,
}

pub struct Ask {
    pub by: By,
    pub reference: String,
    pub candidate: String,
    pub threshold_pct: Option<f64>,
    pub seed: u64,
    pub resamples: usize,
}

/// A run's side: 0 for the reference, 1 for the candidate.
fn side(run: &Run, ask: &Ask) -> Option<usize> {
    let matches = |wanted: &str| match ask.by {
        By::Variant => run.variant.name == wanted,
        By::Commit => run
            .provenance
            .commit
            .as_deref()
            .is_some_and(|commit| !wanted.is_empty() && commit.starts_with(wanted)),
    };
    [&ask.reference, &ask.candidate]
        .iter()
        .position(|wanted| matches(wanted))
}

/// The runs to compare, by bench instance, environment and (comparing
/// commits) variant: reference and candidate.
type Groups<'a> = BTreeMap<(String, String, String), [Vec<&'a Run>; 2]>;

fn groups<'a>(loaded: &'a Loaded, ask: &Ask) -> Groups<'a> {
    let mut groups: Groups = BTreeMap::new();
    for run in ok_runs(loaded) {
        let Some(side) = side(run, ask) else { continue };
        let variant = match ask.by {
            By::Variant => String::new(),
            By::Commit => run.variant.name.clone(),
        };
        let key = (run.bench.instance(), run.fingerprint(), variant);
        groups.entry(key).or_default()[side].push(run);
    }
    groups
}

fn row(md: &mut String, name: &str, run: &Run, c: &Comparison) {
    let ratio = &c.ratio;
    writeln!(
        md,
        "| {name} | {} | {:?} | {} | {} | {} | {} | {:.4} | [{:.4}, {:.4}] | {} p={:.4}{} | **{:?}** |",
        environment(run),
        c.design,
        c.reference.runs.len(),
        c.candidate.runs.len(),
        number(c.reference.median),
        number(c.candidate.median),
        ratio.estimate,
        ratio.low,
        ratio.high,
        c.test.name,
        c.test.p_value,
        if c.test.exact { "" } else { " (normal)" },
        c.verdict,
    )
    .unwrap();
}

/// The comparisons and the page: a table, then what was not compared.
pub(super) fn comparisons(loaded: &Loaded, ask: &Ask) -> (Vec<Comparison>, String) {
    let mut md = format!(
        "# {} against {}\n\nB/A of run medians, its 95 % interval, the test and the verdict against \
         δ. A verdict needs two runs a side; inconclusive never means \"no difference\".\n\n\
         | bench instance | environment | design | runs A | runs B | A | B | B/A | 95 % CI | test | verdict |\n\
         |---|---|---|---:|---:|---:|---:|---:|---|---|---|\n",
        ask.candidate, ask.reference
    );
    let mut made = Vec::new();
    let mut notes = Vec::new();
    for ((instance, _, variant), [a, b]) in groups(loaded, ask) {
        let name = match variant.is_empty() {
            true => instance,
            false => format!("{instance} [{variant}]"),
        };
        let Some(first) = a.first().or(b.first()) else {
            continue;
        };
        if a.is_empty() || b.is_empty() {
            let only = if a.is_empty() {
                &ask.candidate
            } else {
                &ask.reference
            };
            notes.push(format!("{name} in {}: only {only}", environment(first)));
            continue;
        }
        let definition = loaded.bench(&first.bench.id, first.bench.version);
        let settings = Settings {
            by: match ask.by {
                By::Variant => "variant",
                By::Commit => "commit",
            }
            .to_owned(),
            threshold_pct: ask
                .threshold_pct
                .or(definition.map(|d| d.threshold_pct))
                .unwrap_or(2.0),
            better: better(loaded, first),
            seed: ask.seed,
            resamples: ask.resamples,
            level: 0.95,
        };
        match compare((&ask.reference, &a), (&ask.candidate, &b), &settings) {
            Ok(comparison) => {
                row(&mut md, &name, first, &comparison);
                made.push(comparison);
            }
            Err(error) => notes.push(format!("{name} in {}: {error}", environment(first))),
        }
    }
    if made.is_empty() && notes.is_empty() {
        notes.push("no run with status ok on either side".to_owned());
    }
    if !notes.is_empty() {
        md.push_str("\nNot compared:\n\n");
        notes
            .iter()
            .for_each(|note| writeln!(md, "- {note}").unwrap());
    }
    (made, md)
}

pub fn run(loaded: &Loaded, ask: &Ask, out: Option<&Path>) -> Result<()> {
    let (made, md) = comparisons(loaded, ask);
    print!("{md}");
    let Some(out) = out else { return Ok(()) };
    let records: Vec<Record> = made
        .into_iter()
        .map(|c| Record::Comparison(Box::new(c)))
        .collect();
    let new = append_new(out, &records)?;
    println!("\n{new} comparisons new in {}", out.display());
    Ok(())
}
