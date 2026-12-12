//! `results dashboard`: the histories as one HTML file that needs nothing
//! else: inline CSS and SVG, no script, nothing fetched. A section for each
//! environment, a chart for each series: its points, the median of each
//! segment between change points, the change points marked. A point's
//! value shows on hover (the SVG title) and in the table under the chart.
//! The same stores give the same bytes.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;

use anyhow::Result;
use viper_record::changepoint::EDivisive;
use viper_record::stats::median;
use viper_record::store::Loaded;

use super::history::{Series, series};
use super::number;

const WIDTH: f64 = 640.0;
const HEIGHT: f64 = 200.0;
const LEFT: f64 = 64.0;
const RIGHT: f64 = 16.0;
const TOP: f64 = 24.0;
const BOTTOM: f64 = 28.0;

const STYLE: &str = "
:root {
  color-scheme: light;
  --page: #f9f9f9; --surface: #ffffff; --ink: #191919; --ink-2: #666666;
  --grid: #e7e7e7; --axis: #c2c2c2; --series: #257de0; --border: rgba(11,11,11,0.10);
}
@media (prefers-color-scheme: dark) {
  :root {
    color-scheme: dark;
    --page: #0b0b0b; --surface: #191919; --ink: #efefef; --ink-2: #9c9c9c;
    --grid: #303030; --axis: #474747; --series: #338ced; --border: rgba(255,255,255,0.10);
  }
}
* { box-sizing: border-box; }
body { margin: 0; background: var(--page); color: var(--ink);
  font: 16px/1.5 system-ui, -apple-system, \"Segoe UI\", sans-serif; }
main { max-width: 1400px; margin: 0 auto; padding: 32px 24px 64px; }
h1 { font-size: 28px; margin: 0 0 8px; }
h2 { font-size: 20px; margin: 40px 0 16px; }
h3 { font-size: 16px; margin: 0; overflow-wrap: anywhere; }
p { margin: 0 0 8px; max-width: 75ch; }
.muted { color: var(--ink-2); }
.grid { display: grid; gap: 16px; grid-template-columns: repeat(auto-fill, minmax(min(100%, 560px), 1fr));
  align-items: start; }
.card { background: var(--surface); border: 1px solid var(--border); border-radius: 12px; padding: 16px; }
.card p { font-size: 14px; }
svg { display: block; width: 100%; height: auto; margin: 8px 0; }
svg text { fill: var(--ink-2); font-size: 12px; font-variant-numeric: tabular-nums; }
.gridline { stroke: var(--grid); stroke-width: 1; }
.change { stroke: var(--axis); stroke-width: 1; }
.level { stroke: var(--ink-2); stroke-width: 1; fill: none; opacity: 0.7; }
.line { stroke: var(--series); stroke-width: 2; fill: none; stroke-linejoin: round; stroke-linecap: round; }
.dot { fill: var(--series); stroke: var(--surface); stroke-width: 2; }
.hit { fill: transparent; }
details { font-size: 14px; }
summary { cursor: pointer; color: var(--ink-2); min-height: 44px; display: flex; align-items: center; }
summary:focus-visible { outline: 2px solid var(--series); outline-offset: 2px; }
table { border-collapse: collapse; width: 100%; font-variant-numeric: tabular-nums; }
th, td { text-align: left; padding: 4px 8px 4px 0; border-bottom: 1px solid var(--grid); }
td.num, th.num { text-align: right; }
";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Round steps for an axis from `low` to `high`: 1, 2, 2.5 or 5 times a
/// power of ten, about four of them, and the decimals they need.
fn ticks(low: f64, high: f64) -> (Vec<f64>, usize) {
    let span = (high - low).max(high.abs() * 1e-6).max(1e-12);
    let rough = span / 4.0;
    let exponent = rough.log10().floor();
    let multiple = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .find(|m| m * 10f64.powf(exponent) >= rough)
        .unwrap_or(10.0);
    let step = multiple * 10f64.powf(exponent);
    let decimals = (-exponent).max(0.0) as usize + usize::from(multiple == 2.5);
    let first = (low / step).floor() as i64;
    let last = (high / step).ceil() as i64;
    ((first..=last).map(|n| n as f64 * step).collect(), decimals)
}

fn chart(s: &Series) -> String {
    let values: Vec<f64> = s.points.iter().map(|p| p.value).collect();
    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
    let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (marks, decimals) = ticks(low, high);
    let (bottom, top) = (marks[0], marks[marks.len() - 1]);
    let plot = (WIDTH - LEFT - RIGHT, HEIGHT - TOP - BOTTOM);
    let x = |i: f64| {
        let steps = (values.len().max(2) - 1) as f64;
        LEFT + plot.0 * if values.len() == 1 { 0.5 } else { i / steps }
    };
    let y = |v: f64| TOP + plot.1 * (1.0 - (v - bottom) / (top - bottom).max(f64::MIN_POSITIVE));
    let label = format!(
        "{} points of {}, from {} to {} {}",
        values.len(),
        escape(&s.instance),
        number(low),
        number(high),
        escape(&s.unit)
    );
    let mut svg =
        format!("<svg viewBox=\"0 0 {WIDTH} {HEIGHT}\" role=\"img\" aria-label=\"{label}\">");
    for mark in &marks {
        let at = y(*mark);
        write!(
            svg,
            "<line class=\"gridline\" x1=\"{LEFT}\" x2=\"{}\" y1=\"{at:.1}\" y2=\"{at:.1}\"/>\
             <text x=\"{}\" y=\"{:.1}\" text-anchor=\"end\">{mark:.decimals$}</text>",
            WIDTH - RIGHT,
            LEFT - 8.0,
            at + 4.0,
        )
        .unwrap();
    }
    let mut cuts = vec![0];
    cuts.extend(s.changes.iter().map(|c| c.index));
    cuts.push(values.len());
    for change in &s.changes {
        let at = (x(change.index as f64 - 1.0) + x(change.index as f64)) / 2.0;
        write!(
            svg,
            "<line class=\"change\" x1=\"{at:.1}\" x2=\"{at:.1}\" y1=\"{TOP}\" y2=\"{}\"/>\
             <text x=\"{at:.1}\" y=\"{}\" text-anchor=\"middle\">{:+.1} %</text>",
            HEIGHT - BOTTOM,
            TOP - 8.0,
            change.change_pct
        )
        .unwrap();
    }
    for w in cuts.windows(2) {
        let (start, end, level) = (w[0], w[1], median(&values[w[0]..w[1]]));
        write!(
            svg,
            "<line class=\"level\" x1=\"{:.1}\" x2=\"{:.1}\" y1=\"{:.1}\" y2=\"{:.1}\"/>",
            x(start as f64),
            x((end - 1) as f64),
            y(level),
            y(level)
        )
        .unwrap();
    }
    let line: Vec<String> = values
        .iter()
        .enumerate()
        .map(|(i, v)| format!("{:.1},{:.1}", x(i as f64), y(*v)))
        .collect();
    write!(
        svg,
        "<polyline class=\"line\" points=\"{}\"/>",
        line.join(" ")
    )
    .unwrap();
    for (i, point) in s.points.iter().enumerate() {
        let (cx, cy) = (x(i as f64), y(point.value));
        write!(
            svg,
            "<g><title>{}: {} {}</title><circle class=\"hit\" cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"12\"/>\
             <circle class=\"dot\" cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"4\"/></g>",
            escape(&point.label),
            number(point.value),
            escape(&s.unit)
        )
        .unwrap();
    }
    if let (Some(first), Some(last)) = (s.points.first(), s.points.last()) {
        let base = HEIGHT - 8.0;
        write!(
            svg,
            "<text x=\"{LEFT}\" y=\"{base}\">{}</text>",
            escape(&first.label)
        )
        .unwrap();
        if s.points.len() > 1 {
            write!(
                svg,
                "<text x=\"{}\" y=\"{base}\" text-anchor=\"end\">{}</text>",
                WIDTH - RIGHT,
                escape(&last.label)
            )
            .unwrap();
        }
    }
    svg.push_str("</svg>");
    svg
}

fn card(s: &Series) -> String {
    let changes = match (&s.note, s.changes.is_empty()) {
        (Some(note), _) => escape(note),
        (None, true) => "No change point.".to_owned(),
        (None, false) => s
            .changes
            .iter()
            .map(|c| {
                format!(
                    "Change at {} ({}): {} → {} {} ({:+.1} %, p = {:.3}).",
                    c.index,
                    escape(&c.at),
                    number(c.before),
                    number(c.after),
                    escape(&s.unit),
                    c.change_pct,
                    c.p_value
                )
            })
            .collect::<Vec<_>>()
            .join(" "),
    };
    let mut rows = String::new();
    for (i, point) in s.points.iter().enumerate() {
        write!(
            rows,
            "<tr><td class=\"num\">{i}</td><td>{}</td><td class=\"num\">{}</td><td>{}</td></tr>",
            escape(&point.label),
            number(point.value),
            point.run_id
        )
        .unwrap();
    }
    format!(
        "<article class=\"card\"><h3>{}</h3><p class=\"muted\">variant {} · {}, {} is better · {} runs</p>{}\
         <p>{changes}</p><details><summary>Points</summary><table><thead><tr><th class=\"num\">#</th>\
         <th>run</th><th class=\"num\">{}</th><th>run_id</th></tr></thead><tbody>{rows}</tbody></table>\
         </details></article>",
        escape(&s.instance),
        escape(&s.variant),
        escape(&s.unit),
        format!("{:?}", s.better).to_lowercase(),
        s.points.len(),
        chart(s),
        escape(&s.unit)
    )
}

pub(super) fn page(all: &[Series], config: &EDivisive) -> String {
    let mut by_environment: BTreeMap<&str, Vec<&Series>> = BTreeMap::new();
    for s in all.iter().filter(|s| !s.points.is_empty()) {
        by_environment.entry(&s.environment).or_default().push(s);
    }
    let mut html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>VIper lab history</title><style>{STYLE}</style></head><body><main>\
         <h1>VIper lab history</h1>\
         <p class=\"muted\">Series: {}. Environments: {}. A point is a run's median; a series never mixes \
         environments, variants or bench versions. Grey steps are the medians between change points \
         (E-Divisive means, permutation p ≤ {}, {} permutations, seed {}). A change point is a \
         hypothesis to confirm by an A/B; timings from a Mac or a shared runner decide nothing.</p>",
        by_environment.values().map(Vec::len).sum::<usize>(),
        by_environment.len(),
        config.significance,
        config.permutations,
        config.seed
    );
    for (environment, series) in by_environment {
        write!(
            html,
            "<section><h2>{}</h2><div class=\"grid\">",
            escape(environment)
        )
        .unwrap();
        series.iter().for_each(|s| html.push_str(&card(s)));
        html.push_str("</div></section>");
    }
    html.push_str("</main></body></html>\n");
    html
}

pub fn run(loaded: &Loaded, config: &EDivisive, out: &Path) -> Result<()> {
    let all = series(loaded, config);
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(out, page(&all, config))?;
    println!("wrote {} ({} series)", out.display(), all.len());
    Ok(())
}
