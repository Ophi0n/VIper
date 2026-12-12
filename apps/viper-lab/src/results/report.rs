//! `results report`: for each environment and variant, the components (the
//! card's time a frame by program and by work) ranked by their measured
//! cost, the median over runs of each run's median; and, given a
//! `report.json` of `viper-lab report`, the saving each program would bring
//! if its time followed its instructions down to the console's count. That
//! saving is an estimate and is labelled so everywhere.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use anyhow::{Context as _, Result};
use serde::Serialize;
use serde_json::Value;
use viper_record::stats::median;
use viper_record::store::Loaded;
use viper_record::{Run, Status};

use super::{environment, number};

const FRAME: &str = "game.frame_ms";
const ASSUMPTION: &str = "estimate: the measured cost times (1 - 1/factor), as if the program's time \
                          followed its host instructions down to the console's count; basis dxil \
                          counts DXIL instructions, a stand-in for machine code";

#[derive(Debug, Serialize)]
pub struct Estimate {
    pub saving_ms: f64,
    pub factor: f64,
    pub basis: String,
}

#[derive(Debug, Serialize)]
pub struct Component {
    pub rank: usize,
    pub instance: String,
    pub name: String,
    pub runs: usize,
    /// Measured: the median of the runs' medians.
    pub cost: f64,
    pub unit: String,
    /// The least and the most of the runs' medians.
    pub low: f64,
    pub high: f64,
    /// Of the median frame time, where the runs have one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Estimate>,
}

#[derive(Debug, Serialize)]
pub struct Group {
    pub environment: String,
    pub fingerprint: String,
    pub variant: String,
    pub runs: usize,
    /// Runs that are not ok, by reason: they are shown, not hidden.
    pub not_ok: BTreeMap<String, usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_ms: Option<f64>,
    pub components: Vec<Component>,
}

/// `programs.<key>.potential` of a `report.json`: factor and basis.
fn factors(path: &Path) -> Result<BTreeMap<String, (f64, String)>> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let doc: Value =
        serde_json::from_str(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    let programs = doc["programs"]
        .as_object()
        .context("no programs in the report")?;
    Ok(programs
        .iter()
        .filter_map(|(key, program)| {
            let potential = &program["potential"];
            let factor = potential["factor"].as_f64()?;
            let basis = potential["basis"].as_str()?.to_owned();
            Some((key.clone(), (factor, basis)))
        })
        .collect())
}

/// The name a component goes by: its program or work.
fn name(run: &Run) -> String {
    let params = &run.bench.params;
    let param = params
        .get("program")
        .or(params.get("zone"))
        .and_then(Value::as_str);
    param.map_or_else(|| run.bench.instance(), str::to_owned)
}

fn group(
    runs: &[&Run],
    benches: &[String],
    known: &BTreeMap<String, (f64, String)>,
    top: usize,
) -> Group {
    let first = runs[0];
    let medians =
        |runs: &[&Run]| -> Vec<f64> { runs.iter().filter_map(|r| r.location()).collect() };
    let frames: Vec<&Run> = runs
        .iter()
        .copied()
        .filter(|r| r.bench.id == FRAME)
        .collect();
    let frame_ms = Some(median(&medians(&frames))).filter(|ms| ms.is_finite());
    let mut by_instance: BTreeMap<String, Vec<&Run>> = BTreeMap::new();
    for run in runs.iter().filter(|r| benches.contains(&r.bench.id)) {
        by_instance
            .entry(run.bench.instance())
            .or_default()
            .push(run);
    }
    let mut components: Vec<Component> = by_instance
        .into_iter()
        .filter_map(|(instance, runs)| {
            let values = medians(&runs);
            let cost = median(&values);
            cost.is_finite().then(|| {
                let name = name(runs[0]);
                let estimate = known.get(&name).map(|(factor, basis)| Estimate {
                    saving_ms: cost * (1.0 - 1.0 / factor).max(0.0),
                    factor: *factor,
                    basis: basis.clone(),
                });
                Component {
                    rank: 0,
                    instance,
                    name,
                    runs: values.len(),
                    cost,
                    unit: runs[0].unit.clone(),
                    low: values.iter().copied().fold(f64::INFINITY, f64::min),
                    high: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
                    share_pct: frame_ms.map(|frame| 100.0 * cost / frame),
                    estimate,
                }
            })
        })
        .collect();
    components.sort_by(|a, b| b.cost.total_cmp(&a.cost).then(a.instance.cmp(&b.instance)));
    components.truncate(top);
    components
        .iter_mut()
        .enumerate()
        .for_each(|(n, c)| c.rank = n + 1);
    let mut not_ok = BTreeMap::new();
    for run in runs.iter().filter(|r| r.status != Status::Ok) {
        let reason = run
            .reason
            .clone()
            .unwrap_or_else(|| format!("{:?}", run.status));
        *not_ok.entry(reason).or_default() += 1;
    }
    Group {
        environment: environment(first),
        fingerprint: first.fingerprint(),
        variant: first.variant.name.clone(),
        runs: runs.len(),
        not_ok,
        frame_ms,
        components,
    }
}

/// The groups of `loaded` by environment and variant: every run but the
/// failed ones, the refused ones said in the group.
pub(super) fn groups(
    loaded: &Loaded,
    benches: &[String],
    known: &BTreeMap<String, (f64, String)>,
    top: usize,
) -> Vec<Group> {
    let mut by: BTreeMap<(String, String), Vec<&Run>> = BTreeMap::new();
    for run in loaded.runs.iter().filter(|r| r.status != Status::Failed) {
        by.entry((run.fingerprint(), run.variant.name.clone()))
            .or_default()
            .push(run);
    }
    by.into_values()
        .map(|runs| group(&runs, benches, known, top))
        .filter(|g| !g.components.is_empty())
        .collect()
}

fn page(groups: &[Group]) -> String {
    let mut md = String::from(
        "# The most expensive components\n\nMeasured: the cost is the median over runs of each run's median, \
         low and high the least and the most of those medians. The share of the frame divides the card's \
         time by the frame time: both measured, the ratio approximate (the card works on several frames \
         at once). The saving is an estimate, never a measurement.\n",
    );
    for g in groups {
        writeln!(
            md,
            "\n## {} — variant {}\n\n{} runs; frame time {}.",
            g.environment,
            g.variant,
            g.runs,
            g.frame_ms.map_or("not measured".to_owned(), |ms| format!(
                "{} ms (median)",
                number(ms)
            ))
        )
        .unwrap();
        for (reason, n) in &g.not_ok {
            writeln!(
                md,
                "**{n} runs not ok: {reason}.** Their numbers are shown, not to be compared."
            )
            .unwrap();
        }
        md.push_str(
            "\n| # | component | runs | cost | low | high | share of frame | saving (estimate) | factor | basis |\n\
             |---:|---|---:|---:|---:|---:|---:|---:|---:|---|\n",
        );
        for c in &g.components {
            let share = c.share_pct.map_or("-".to_owned(), |p| format!("{p:.1} %"));
            let (saving, factor, basis) =
                c.estimate
                    .as_ref()
                    .map_or(("-".to_owned(), "-".to_owned(), "-".to_owned()), |e| {
                        (
                            format!("~{} {}", number(e.saving_ms), c.unit),
                            format!("{:.2}", e.factor),
                            e.basis.clone(),
                        )
                    });
            writeln!(
                md,
                "| {} | {} | {} | {} {} | {} | {} | {share} | {saving} | {factor} | {basis} |",
                c.rank,
                c.name,
                c.runs,
                number(c.cost),
                c.unit,
                number(c.low),
                number(c.high)
            )
            .unwrap();
        }
        let mut chances: Vec<&Component> = g
            .components
            .iter()
            .filter(|c| c.estimate.is_some())
            .collect();
        if chances.is_empty() {
            continue;
        }
        chances.sort_by(|a, b| {
            let saving = |c: &Component| c.estimate.as_ref().map_or(0.0, |e| e.saving_ms);
            saving(b).total_cmp(&saving(a))
        });
        writeln!(md, "\nOpportunities, by estimated saving ({ASSUMPTION}):\n").unwrap();
        for c in chances.iter().take(10) {
            let e = c.estimate.as_ref().unwrap();
            writeln!(
                md,
                "- {}: ~{} {} of {} {} measured (factor {:.2}, basis {})",
                c.name,
                number(e.saving_ms),
                c.unit,
                number(c.cost),
                c.unit,
                e.factor,
                e.basis
            )
            .unwrap();
        }
    }
    md
}

fn cell(text: &str) -> String {
    if text.contains([',', '"', '\n']) {
        return format!("\"{}\"", text.replace('"', "\"\""));
    }
    text.to_owned()
}

fn csv(groups: &[Group]) -> String {
    let mut out = String::from(
        "environment,fingerprint,variant,rank,component,runs,cost,unit,low,high,share_pct,saving_estimate,factor,basis,not_ok\n",
    );
    for g in groups {
        let not_ok: usize = g.not_ok.values().sum();
        for c in &g.components {
            let optional = |v: Option<f64>| v.map_or(String::new(), |v| v.to_string());
            let e = c.estimate.as_ref();
            let fields = [
                cell(&g.environment),
                g.fingerprint.clone(),
                cell(&g.variant),
                c.rank.to_string(),
                cell(&c.name),
                c.runs.to_string(),
                c.cost.to_string(),
                c.unit.clone(),
                c.low.to_string(),
                c.high.to_string(),
                optional(c.share_pct),
                optional(e.map(|e| e.saving_ms)),
                optional(e.map(|e| e.factor)),
                e.map_or(String::new(), |e| e.basis.clone()),
                not_ok.to_string(),
            ];
            writeln!(out, "{}", fields.join(",")).unwrap();
        }
    }
    out
}

pub fn run(
    loaded: &Loaded,
    benches: &[String],
    factors_from: Option<&Path>,
    top: usize,
    out: Option<&Path>,
) -> Result<()> {
    let known = factors_from.map(factors).transpose()?.unwrap_or_default();
    let all = groups(loaded, benches, &known, top);
    let md = page(&all);
    print!("{md}");
    let Some(out) = out else { return Ok(()) };
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("report.md"), &md)?;
    std::fs::write(out.join("report.csv"), csv(&all))?;
    let json = serde_json::json!({ "estimates": ASSUMPTION, "groups": all });
    std::fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(&json)? + "\n",
    )?;
    println!(
        "wrote report.md, report.json and report.csv in {}",
        out.display()
    );
    Ok(())
}
