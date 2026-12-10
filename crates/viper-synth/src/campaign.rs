//! A campaign: problems run one after the other within a budget, each outcome journaled
//! (`journal.jsonl`) as soon as it is known, so that a second run with the same settings
//! and semantics resumes where the first stopped; the records go to `rules.jsonl`, the
//! verifications to `cache.json`, and `report.md` and `report.json` sum it all up.
//!
//! With `ablation`, the benchmarks run again with each pruning switched off, and a few
//! problems with a large size bound show how far a budget reaches. Every time is the
//! engine's own, on the machine that runs it: a measure of the search, never of a shader.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::enumerate::Knobs;
use crate::problems;
use crate::registry::{self, semantics};
use crate::smt::Solver;
use crate::synth::{Outcome, Problem, Settings, synthesize};

pub struct Campaign {
    pub out: PathBuf,
    pub set: String,
    pub only: Vec<String>,
    pub budget_s: u64,
    pub settings: Settings,
    pub ablation: bool,
}

/// One journal line: what ran, under which settings, and what it gave.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub problem: String,
    /// `search`, `ablation:<switch>` or `reach`.
    pub tag: String,
    pub key: String,
    pub date: String,
    pub outcome: Outcome,
}

/// What a journal entry was run under: the settings, the tag, the semantics, and the
/// problem as it was written (a problem changed is a problem to run again).
fn key(p: &Problem, s: &Settings, tag: &str) -> String {
    let text = format!(
        "{}|{tag}|{}|{}",
        serde_json::to_string(s).unwrap_or_default(),
        semantics(),
        serde_json::to_string(p).unwrap_or_default()
    );
    blake3::hash(text.as_bytes()).to_hex()[..16].to_string()
}

fn journal(out: &Path) -> PathBuf {
    out.join("journal.jsonl")
}

pub fn load_journal(out: &Path) -> Result<Vec<Entry>> {
    let path = journal(out);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    Ok(text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect())
}

fn write_entry(out: &Path, e: &Entry) -> Result<()> {
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(journal(out))?;
    writeln!(f, "{}", serde_json::to_string(e)?)?;
    Ok(())
}

/// What a run did.
#[derive(Debug, Default)]
pub struct Ran {
    pub run: usize,
    pub resumed: usize,
    pub left: usize,
    pub records: usize,
}

struct Runner<'a> {
    z3: &'a Solver,
    out: &'a Path,
    done: HashMap<(String, String), Outcome>,
    cache: HashMap<String, crate::synth::Check>,
    start: Instant,
    budget_s: u64,
    ran: Ran,
}

impl Runner<'_> {
    fn left_ms(&self) -> u64 {
        (self.budget_s * 1000).saturating_sub(self.start.elapsed().as_millis() as u64)
    }

    fn one(&mut self, p: &Problem, s: &Settings, tag: &str, record: bool) -> Result<()> {
        let k = key(p, s, tag);
        if let Some(outcome) = self.done.get(&(p.id.clone(), k.clone())) {
            self.ran.resumed += 1;
            if record {
                let records = registry::records(p, outcome, s, &self.z3.version);
                self.ran.records += registry::append(&self.out.join("rules.jsonl"), &records)?;
            }
            return Ok(());
        }
        if self.left_ms() == 0 {
            self.ran.left += 1;
            return Ok(());
        }
        let settings = Settings {
            budget_ms: s.budget_ms.min(self.left_ms()),
            ..*s
        };
        let outcome = synthesize(self.z3, p, &settings, &mut self.cache);
        let partial = settings.budget_ms < s.budget_ms && outcome.stats.timed_out;
        if record {
            self.ran.records += registry::append(
                &self.out.join("rules.jsonl"),
                &registry::records(p, &outcome, &settings, &self.z3.version),
            )?;
        }
        registry::save_cache(&self.out.join("cache.json"), &self.cache)?;
        if partial {
            self.ran.left += 1;
            return Ok(());
        }
        let entry = Entry {
            problem: p.id.clone(),
            tag: tag.into(),
            key: k.clone(),
            date: registry::today(),
            outcome,
        };
        write_entry(self.out, &entry)?;
        self.done.insert((p.id.clone(), k), entry.outcome);
        self.ran.run += 1;
        Ok(())
    }
}

/// The benchmarks the ablation runs: those of a known size this small.
const ABLATED: usize = 4;
/// A Brahma benchmark the ablation runs.
fn ablated(p: &Problem) -> bool {
    p.family == "hackers-delight" && p.known.is_some_and(|k| k <= ABLATED) && p.vars().len() <= 2
}

/// The budget of one ablated run, in milliseconds.
const ABLATION_MS: u64 = 20_000;

/// The problems a reach measurement runs, with a large size bound.
const REACH: [&str; 3] = ["hd-p13", "hd-p14", "legacy-mul/kept"];

pub fn run(c: &Campaign) -> Result<Ran> {
    let Some(z3) = Solver::find() else {
        bail!("no z3 found (set LARP_SMT_SOLVER)")
    };
    std::fs::create_dir_all(&c.out)?;
    let mut problems: Vec<Problem> = problems::set(&c.set);
    if !c.only.is_empty() {
        problems.retain(|p| {
            c.only
                .iter()
                .any(|o| p.id == *o || p.id.starts_with(o.as_str()))
        });
    }
    if problems.is_empty() {
        bail!("no problem named {} in set {}", c.only.join(", "), c.set);
    }
    let done = load_journal(&c.out)?
        .into_iter()
        .map(|e| ((e.problem, e.key), e.outcome))
        .collect();
    let cache = registry::load_cache(&c.out.join("cache.json"))?;
    let mut r = Runner {
        z3,
        out: &c.out,
        done,
        cache,
        start: Instant::now(),
        budget_s: c.budget_s,
        ran: Ran::default(),
    };
    for p in &problems {
        r.one(p, &c.settings, "search", true)?;
    }
    if c.ablation {
        let bench: Vec<Problem> = problems::bench().into_iter().filter(ablated).collect();
        for name in Knobs::NAMES {
            let s = Settings {
                knobs: Knobs::without(name),
                budget_ms: c.settings.budget_ms.min(ABLATION_MS),
                ..c.settings
            };
            for p in &bench {
                r.one(p, &s, &format!("ablation:{name}"), false)?;
            }
        }
        let all = problems::set("all");
        for id in REACH {
            let Some(p) = all.iter().find(|p| p.id == id) else {
                continue;
            };
            let wide = Problem {
                max_size: 8,
                ..p.clone()
            };
            r.one(
                &wide,
                &Settings {
                    slack: 8,
                    ..c.settings
                },
                "reach",
                false,
            )?;
        }
    }
    report(&c.out)?;
    Ok(r.ran)
}

fn rate(n: u64, ms: u64) -> String {
    if ms == 0 {
        return "-".into();
    }
    format!("{:.0}", n as f64 * 1000.0 / ms as f64)
}

fn search_ms(o: &Outcome) -> u64 {
    o.stats.elapsed_ms.saturating_sub(o.stats.verify_ms).max(1)
}

fn found_cell(o: &Outcome) -> String {
    match o.found.first() {
        Some(f) => format!("`{}` (size {}, {})", f.expr, f.size, f.cost.show()),
        None => "-".into(),
    }
}

fn robustness(o: &Outcome) -> String {
    let Some(f) = o.found.first() else {
        return "-".into();
    };
    let proved: Vec<&str> = f
        .checks
        .iter()
        .filter(|c| c.proved())
        .map(|c| c.model.as_str())
        .collect();
    format!("{}/{} models", proved.len(), f.checks.len())
}

/// `report.md` and `report.json` of the journal in `out`.
pub fn report(out: &Path) -> Result<()> {
    let entries = load_journal(out)?;
    let mut latest: BTreeMap<(String, String), &Entry> = BTreeMap::new();
    for e in &entries {
        latest.insert((e.tag.clone(), e.problem.clone()), e);
    }
    let all = problems::set("all");
    let by_id: HashMap<&str, &Problem> = all.iter().map(|p| (p.id.as_str(), p)).collect();
    let rules = registry::latest(&registry::load(&out.join("rules.jsonl"))?);
    let mut md = String::new();
    let _ = writeln!(md, "# VIper-Synth campaign\n");
    let _ = writeln!(
        md,
        "Engine viper-synth {}, semantics {}. Times are the engine's own on the machine that ran it (search and z3), never a shader's. Costs are static estimates, never speeds.\n",
        env!("CARGO_PKG_VERSION"),
        semantics()
    );
    let search: Vec<&Entry> = latest
        .iter()
        .filter(|((t, _), _)| t == "search")
        .map(|(_, e)| *e)
        .collect();
    let _ = writeln!(
        md,
        "## Engine\n\n| Problem | Candidates | Classes | Candidates/s | Classes/s | z3 calls | ms/call | Counterexamples | Complete size | Time (ms) |\n|---|---|---|---|---|---|---|---|---|---|"
    );
    for e in &search {
        let s = &e.outcome.stats;
        let per_call = if s.verifications == 0 {
            "-".into()
        } else {
            format!("{:.0}", s.verify_ms as f64 / s.verifications as f64)
        };
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {}{} | {} |",
            e.problem,
            s.candidates,
            s.classes,
            rate(s.candidates, search_ms(&e.outcome)),
            rate(s.classes, search_ms(&e.outcome)),
            s.verifications,
            per_call,
            s.counterexamples,
            s.complete_size,
            if s.timed_out {
                " (budget)"
            } else if s.bank_full {
                " (bank)"
            } else {
                ""
            },
            s.elapsed_ms
        );
    }
    let _ = writeln!(
        md,
        "\n## Benchmarks\n\n| Problem | Known size | Found | DAG size | Status |\n|---|---|---|---|---|"
    );
    for e in search.iter().filter(|e| {
        by_id
            .get(e.problem.as_str())
            .is_some_and(|p| p.known.is_some())
    }) {
        let p = by_id[e.problem.as_str()];
        let dag = e
            .outcome
            .found
            .iter()
            .filter_map(|f| p.parse(&f.expr).dag_size().into())
            .min();
        let status = match (dag, p.known) {
            (Some(d), Some(k)) if d <= k => "found",
            (Some(_), _) => "found, larger",
            (None, _) => "missed",
        };
        let _ = writeln!(
            md,
            "| {} {} | {} | {} | {} | {status} |",
            e.problem,
            p.title,
            p.known.unwrap_or(0),
            found_cell(&e.outcome),
            dag.map_or("-".into(), |d| d.to_string())
        );
    }
    let _ = writeln!(
        md,
        "\n## VIper problems\n\n| Problem | Baselines | Best found | Verdict | Robustness | Under a precondition |\n|---|---|---|---|---|---|"
    );
    for e in search.iter().filter(|e| {
        by_id
            .get(e.problem.as_str())
            .is_some_and(|p| p.known.is_none())
    }) {
        let o = &e.outcome;
        let baselines: Vec<String> = o
            .baselines
            .iter()
            .map(|(n, b)| {
                format!(
                    "{n}: isa {} dxil {} ({})",
                    b.cost.isa(),
                    b.cost.dxil,
                    if b.checks
                        .iter()
                        .take(by_id[e.problem.as_str()].target_envs.len())
                        .all(|c| c.proved())
                    {
                        "proved"
                    } else {
                        "not proved"
                    }
                )
            })
            .collect();
        let conditional: Vec<String> = o
            .conditional
            .iter()
            .map(|c| format!("`{}` if `{}`", c.target, c.pre))
            .collect();
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} | {} | {} |",
            e.problem,
            baselines.join("; "),
            found_cell(o),
            o.verdict,
            robustness(o),
            if conditional.is_empty() {
                "-".into()
            } else {
                conditional.join("; ")
            }
        );
        if o.precondition != "none" && o.precondition != "satisfiable" {
            let _ = writeln!(md, "| | precondition {} | | | | |", o.precondition);
        }
    }
    let ablation: Vec<&Entry> = latest
        .iter()
        .filter(|((t, _), _)| t.starts_with("ablation:"))
        .map(|(_, e)| *e)
        .collect();
    if !ablation.is_empty() {
        let _ = writeln!(
            md,
            "\n## Ablation (Brahma benchmarks of known size <= 4 over one or two operands, 20 s each at most)\n\n| Switched off | Problems | Found | Candidates | Time (ms) | Mean complete size |\n|---|---|---|---|---|---|"
        );
        let mut rows: Vec<(String, Vec<&Entry>)> = vec![(
            "nothing".into(),
            search
                .iter()
                .copied()
                .filter(|e| by_id.get(e.problem.as_str()).is_some_and(|p| ablated(p)))
                .collect(),
        )];
        for name in Knobs::NAMES {
            rows.push((
                name.into(),
                ablation
                    .iter()
                    .copied()
                    .filter(|e| e.tag == format!("ablation:{name}"))
                    .collect(),
            ));
        }
        for (name, es) in rows {
            let found = es.iter().filter(|e| !e.outcome.found.is_empty()).count();
            let cands: u64 = es.iter().map(|e| e.outcome.stats.candidates).sum();
            let ms: u64 = es.iter().map(|e| e.outcome.stats.elapsed_ms).sum();
            let mean = if es.is_empty() {
                0.0
            } else {
                es.iter()
                    .map(|e| e.outcome.stats.complete_size as f64)
                    .sum::<f64>()
                    / es.len() as f64
            };
            let _ = writeln!(
                md,
                "| {name} | {} | {found} | {cands} | {ms} | {mean:.2} |",
                es.len()
            );
        }
    }
    let reach: Vec<&Entry> = latest
        .iter()
        .filter(|((t, _), _)| t == "reach")
        .map(|(_, e)| *e)
        .collect();
    if !reach.is_empty() {
        let _ = writeln!(
            md,
            "\n## Reach (size bound 8)\n\n| Problem | Complete size | Candidates | Classes | Time (ms) | Stopped by |\n|---|---|---|---|---|---|"
        );
        for e in reach {
            let s = &e.outcome.stats;
            let why = if s.timed_out {
                "budget"
            } else if s.bank_full {
                "bank cap"
            } else {
                "bound"
            };
            let _ = writeln!(
                md,
                "| {} | {} | {} | {} | {} | {why} |",
                e.problem, s.complete_size, s.candidates, s.classes, s.elapsed_ms
            );
        }
    }
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for r in &rules {
        *counts
            .entry((r.kind.clone(), r.status.clone()))
            .or_default() += 1;
    }
    let _ = writeln!(
        md,
        "\n## Registry (`rules.jsonl`, last record of each id)\n\n| Kind | Status | Records |\n|---|---|---|"
    );
    for ((k, s), n) in &counts {
        let _ = writeln!(md, "| {k} | {s} | {n} |");
    }
    std::fs::write(out.join("report.md"), md)?;
    let json = serde_json::json!({
        "engine": format!("viper-synth {}", env!("CARGO_PKG_VERSION")),
        "semantics": semantics(),
        "entries": latest.values().collect::<Vec<_>>(),
        "registry": counts.iter().map(|((k, s), n)| serde_json::json!({"kind": k, "status": s, "records": n})).collect::<Vec<_>>(),
    });
    std::fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(&json)?,
    )?;
    Ok(())
}

/// The problems of a set, one line each.
pub fn list(set: &str) -> Vec<String> {
    problems::set(set)
        .iter()
        .map(|p| format!("{}\t{}\t{}\tsize {}", p.id, p.family, p.title, p.max_size))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_run_resumes_from_the_journal() {
        let Some(_) = crate::smt::solver("campaign::tests::a_second_run_resumes_from_the_journal")
        else {
            return;
        };
        let out = std::env::temp_dir().join(format!("viper-synth-campaign-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        let c = Campaign {
            out: out.clone(),
            set: "bench".into(),
            only: vec!["hd-p03".into(), "hd-p06".into()],
            budget_s: 120,
            settings: Settings::default(),
            ablation: false,
        };
        let first = run(&c).expect("a first run");
        assert_eq!((first.run, first.resumed), (2, 0));
        let second = run(&c).expect("a second run");
        assert_eq!((second.run, second.resumed, second.records), (0, 2, 0));
        let report = std::fs::read_to_string(out.join("report.md")).expect("a report");
        assert!(
            report.contains("| hd-p03 isolate the rightmost 1-bit | 2 |"),
            "{report}"
        );
        let rules = registry::load(&out.join("rules.jsonl")).expect("records");
        assert!(
            rules
                .iter()
                .all(|r| r.schema == registry::SCHEMA && r.status == "proved")
        );
        let _ = std::fs::remove_dir_all(&out);
    }
}
