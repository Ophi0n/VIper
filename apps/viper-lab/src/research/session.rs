//! A session: digest the inputs, rebuild the catalogue if they changed, read what the lab
//! knows, find the items, keep the journal's outcomes that still stand, run the rest within
//! the budget, hand Codex its plan, and write the report.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::codex;
use super::engine::{Caps, Engine, Runner};
use super::execute::{self, Ctx, Ran};
use super::facts::{self, Facts};
use super::find::{self, EXPLORE_SEEDS, SPEC_DONE, SPEC_FIRST};
use super::inputs::{self, Inputs};
use super::item::{Action, Item, Kind, Runner as Who};
use super::journal::{self, Budget, Event, Journal, Outcome, Status, now};
use super::report::{self, RanRow, Report};
use super::schedule::{self, Learned};

/// Rounds of finding and running in a session: what the outcomes of a round open (pairs of
/// accepted gates, new seeds, forms left to a person) is found again while the budget lasts.
const ROUNDS: usize = 8;

pub struct Settings {
    pub root: PathBuf,
    pub state: PathBuf,
    pub work: PathBuf,
    pub minutes: f64,
    pub solver_calls: u64,
    pub z3: usize,
    pub jobs: usize,
    pub install: bool,
    pub usage: Option<PathBuf>,
    pub cost: Option<PathBuf>,
    pub autolab: Option<PathBuf>,
    pub hardware: String,
    pub dry_run: bool,
}

/// Everything the finder reads, from the repository at `root` and the catalogue just built.
pub fn facts_of(ctx: &Ctx, autolab: Option<&Path>) -> Result<Facts> {
    let root = &ctx.root;
    let text = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_default();
    let (measured, winners) = autolab
        .map(facts::measured)
        .transpose()?
        .unwrap_or_default();
    Ok(Facts {
        forms: facts::catalogue(&ctx.catalogue()).unwrap_or_default(),
        verdicts: facts::verdicts(&ctx.verdicts())?,
        rules: facts::registry(&ctx.registry())?,
        problems: facts::problems(),
        exported: facts::exported(),
        register: facts::register(&root.join("docs/viper/nuit/desaccords"))?,
        areas: facts::areas(&text("crates/larp-shader/difftest/fuzz.rs")),
        properties: facts::properties(&text("crates/larp-shader/difftest/properties.rs")),
        levers: facts::levers(),
        measured,
        winners,
    })
}

/// The first seed of the spec generator past those the loop has fuzzed.
pub fn next_seed(journal: &Journal) -> u64 {
    journal
        .outcomes()
        .filter(|o| o.kind == Kind::FuzzExplore && o.status.settled())
        .filter_map(|o| u64::from_str_radix(o.subject.trim_start_matches("0x"), 16).ok())
        .map(|start| start + EXPLORE_SEEDS)
        .max()
        .unwrap_or(SPEC_FIRST + SPEC_DONE)
}

fn settled_paid(journal: &Journal, item: &Item) -> bool {
    journal
        .settled(&item.key)
        .is_some_and(|o| o.paid && o.status == Status::Done)
}

/// Every item under the current inputs: pairs of gates where both were accepted alone, and
/// a form the sweep left without a verdict turned over to a person.
pub fn items_of(facts: &Facts, journal: &Journal, digests: &BTreeMap<String, String>) -> Vec<Item> {
    let mut items: Vec<Item> = find::find(facts, next_seed(journal))
        .into_iter()
        .map(|i| i.keyed(digests))
        .collect();
    let accepted: Vec<String> = items
        .iter()
        .filter(|i| i.kind == Kind::FuzzGate && !i.subject.contains(','))
        .filter(|i| settled_paid(journal, i))
        .map(|i| i.subject.clone())
        .collect();
    items.extend(
        find::pairs(facts, &accepted)
            .into_iter()
            .map(|i| i.keyed(digests)),
    );
    let items = items.into_iter().map(|i| {
        let unswept = i.kind == Kind::TvExtend
            && journal.settled(&i.key).is_some_and(|o| !o.paid);
        if !unswept {
            return i;
        }
        Item::new(Kind::NeedsSmtForm, &i.family, &i.subject, i.weight, Action::Human)
            .because("the sweep ran under these inputs and gave it no verdict: vir/smt_forms.rs has no form of it")
            .keyed(digests)
    });
    super::item::dedup(items.collect())
}

/// The default changes three kinds of evidence would support: the rule proved on the DXIL,
/// its gate accepted, a winner measured by Autolab; what is missing otherwise.
fn proposals(facts: &Facts, journal: &Journal, items: &[Item]) -> Vec<String> {
    let proved = items
        .iter()
        .any(|i| i.kind == Kind::RulesRecheck && settled_paid(journal, i));
    let mut families: Vec<&str> = facts.exported.iter().map(|e| e.family.as_str()).collect();
    families.dedup();
    families
        .into_iter()
        .map(|f| {
            let setting = format!("LARP_SYNTH_RULES={f}");
            let gated = items.iter().any(|i| {
                i.kind == Kind::FuzzGate && i.subject == setting && settled_paid(journal, i)
            });
            let won = facts.winners.contains(&setting);
            let missing: Vec<&str> = [
                (!proved, "la preuve sur le DXIL sous ces entrées"),
                (!gated, "la porte du fuzzer sous ces entrées"),
                (!won, "un gagnant mesuré par l'autolab"),
            ]
            .into_iter()
            .filter_map(|(m, what)| m.then_some(what))
            .collect();
            if missing.is_empty() {
                format!(
                    "`{setting}` : preuve, porte et gain mesuré réunis ; à décider par une personne"
                )
            } else {
                format!(
                    "`{setting}` : pas de proposition, il manque {}",
                    missing.join(", ")
                )
            }
        })
        .collect()
}

fn ran_row(d: &super::engine::Done) -> RanRow {
    let name = serde_json::to_value(&d.group.action)
        .ok()
        .and_then(|v| v["action"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let ran: &Ran = &d.ran;
    RanRow {
        action: name,
        items: d.group.items.iter().map(|i| i.id.clone()).collect(),
        status: serde_json::to_value(ran.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default(),
        seconds: ran.seconds,
        solver_calls: ran.calls,
        paid: d
            .group
            .items
            .iter()
            .filter(|i| execute::paid(i, ran))
            .count(),
        found: ran.found.clone(),
        artefacts: ran.artefacts.clone(),
        note: ran.note.clone(),
    }
}

fn commit(root: &Path) -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(root)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

fn previous_items(state: &Path, previous: &str) -> BTreeSet<String> {
    let path = state.join(previous).join("report.json");
    let doc: serde_json::Value = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    doc["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// Codex's items into the journal once per key, as planned.
fn hand_over(journal: &mut Journal, session: &str, items: &[&Item]) -> Result<()> {
    let fresh: Vec<&&Item> = items
        .iter()
        .filter(|i| journal.settled(&i.key).is_none())
        .collect();
    for item in fresh {
        journal.append(Event::Outcome(Outcome {
            session: session.to_owned(),
            item: item.id.clone(),
            key: item.key.clone(),
            kind: item.kind,
            family: item.family.clone(),
            subject: item.subject.clone(),
            inputs: item.inputs.clone(),
            status: Status::Planned,
            paid: false,
            seconds: 0.0,
            units: 1.0,
            solver_calls: 0,
            found: Vec::new(),
            artefacts: Vec::new(),
            note: "in the plan for Codex".to_owned(),
            at: now(),
        }))?;
    }
    Ok(())
}

pub struct Written {
    pub report: Report,
    pub dir: PathBuf,
}

/// Runs a session with `runner` executing the actions; writes the report in the state
/// folder and returns it.
pub fn run(s: &Settings, inputs: &Inputs, ctx: &Ctx, runner: Runner) -> Result<Written> {
    let started = Instant::now();
    let deadline = started + Duration::from_secs_f64(s.minutes * 60.0);
    let session = ctx.session.clone();
    let mut journal = Journal::open(&s.state)?;
    let interrupted: Vec<String> = journal.interrupted().into_iter().collect();
    let before = Learned::from(journal.outcomes());
    let previous = journal.previous_session(&session);
    let budget = Budget {
        seconds: s.minutes * 60.0,
        solver_calls: s.solver_calls,
    };
    if !s.dry_run {
        journal.append(Event::Session {
            session: session.clone(),
            at: now(),
            commit: commit(&s.root),
            inputs: inputs.digests.clone(),
            versions: inputs.versions.clone(),
            budget: budget.clone(),
        })?;
    }
    let mut engine = Engine {
        runner,
        journal: &mut journal,
        learned: before.clone(),
        session: session.clone(),
        deadline,
        calls: s.solver_calls as f64,
        caps: Caps {
            z3: s.z3,
            heavy: 1,
            jobs: s.jobs.max(1),
        },
        built: None,
        build: Some(
            Item::new(
                Kind::Build,
                "build",
                "larp-shader-tests",
                0.0,
                Action::Build,
            )
            .keyed(&inputs.digests),
        ),
        done: Vec::new(),
    };
    let catalogue = Item::new(Kind::Catalogue, "lab", "catalogue", 0.0, Action::Catalogue)
        .keyed(&inputs.digests);
    let fresh = engine.journal.settled(&catalogue.key).is_some() && ctx.catalogue().exists();
    if !fresh && !s.dry_run {
        engine.run_now(catalogue)?;
    }
    let facts = facts_of(ctx, s.autolab.as_deref())?;
    let first = items_of(&facts, engine.journal, &inputs.digests);
    let invalidated = journal::invalidated(engine.journal, &first);
    let mut reused: BTreeMap<String, usize> = BTreeMap::new();
    for item in first.iter().filter(|i| i.kind.info().runner == Who::Loop) {
        if engine.journal.settled(&item.key).is_some() {
            *reused.entry(item.kind.name()).or_default() += 1;
        }
    }
    let mut items = first;
    let mut left = Vec::new();
    for _ in 0..ROUNDS {
        let pending: Vec<Item> = items
            .iter()
            .filter(|i| engine.journal.settled(&i.key).is_none())
            .cloned()
            .collect();
        let groups = schedule::groups(&pending, &interrupted);
        if s.dry_run || groups.is_empty() {
            left = groups;
            break;
        }
        let ran = engine.done.len();
        left = engine.run(groups)?;
        if engine.done.len() == ran {
            break;
        }
        items = items_of(&facts, engine.journal, &inputs.digests);
    }
    let pending: Vec<Item> = items
        .iter()
        .filter(|i| i.kind.info().runner != Who::Loop || engine.journal.settled(&i.key).is_none())
        .cloned()
        .collect();
    let after = engine.learned.clone();
    let done = std::mem::take(&mut engine.done);
    let calls_left = engine.calls;
    drop(engine);
    let away = |who: Who| -> Vec<&Item> {
        pending
            .iter()
            .filter(|i| i.kind.info().runner == who)
            .collect()
    };
    let dir = match s.dry_run {
        true => s.work.join("sessions").join(&session),
        false => s.state.join(&session),
    };
    std::fs::create_dir_all(&dir)?;
    let codex_items = away(Who::Codex);
    let plans = codex::write(&dir.join("codex"), &session, &codex_items)?;
    if !s.dry_run {
        hand_over(&mut journal, &session, &codex_items)?;
    }
    let mut human: BTreeMap<String, Vec<report::Row>> = BTreeMap::new();
    let mut human_counts: BTreeMap<String, usize> = BTreeMap::new();
    for kind in Kind::ALL.iter().filter(|k| k.info().runner == Who::Human) {
        let of: Vec<&Item> = away(Who::Human)
            .into_iter()
            .filter(|i| i.kind == *kind)
            .collect();
        if of.is_empty() {
            continue;
        }
        human_counts.insert(kind.name(), of.len());
        human.insert(kind.name(), report::ranked(&after, &of));
    }
    let ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
    let (previous_id, changed, new_items) = match &previous {
        Some((id, was)) => {
            let known = previous_items(&s.state, id);
            let new: Vec<String> = ids
                .iter()
                .filter(|i| !known.contains(*i))
                .cloned()
                .collect();
            (Some(id.clone()), inputs::changed(was, &inputs.digests), new)
        }
        None => (None, Vec::new(), Vec::new()),
    };
    let spent_seconds = started.elapsed().as_secs_f64();
    let spent_calls = (s.solver_calls as f64 - calls_left).max(0.0) as u64;
    let report = Report {
        schema: journal::SCHEMA.to_owned(),
        session: session.clone(),
        commit: commit(&s.root),
        previous: previous_id,
        budget: Some(budget),
        spent_seconds,
        spent_solver_calls: spent_calls,
        inputs: inputs.digests.clone(),
        versions: inputs.versions.clone(),
        changed_since_previous: changed,
        interrupted,
        ran: done.iter().map(ran_row).collect(),
        reused,
        invalidated,
        learned: report::learned(&before, &after),
        next: report::next(&after, &left),
        codex: report::ranked(&after, &codex_items),
        plans: plans
            .iter()
            .map(|p| {
                Path::new(p)
                    .strip_prefix(&dir)
                    .map_or(p.clone(), |r| r.display().to_string())
            })
            .collect(),
        human,
        human_counts,
        proposals: proposals(&facts, &journal, &items),
        items: ids,
        new_items,
    };
    std::fs::write(
        dir.join("report.json"),
        serde_json::to_string_pretty(&report)? + "\n",
    )?;
    std::fs::write(dir.join("report.md"), report::markdown(&report))?;
    if !s.dry_run {
        journal.append(Event::End {
            session,
            at: now(),
            seconds: spent_seconds,
            solver_calls: spent_calls,
        })?;
    }
    Ok(Written { report, dir })
}

/// A session with the laboratory's own tools.
pub fn session(s: &Settings) -> Result<Written> {
    let usage = s.usage.clone().or_else(|| {
        let committed = s
            .root
            .join("docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json");
        committed.exists().then_some(committed)
    });
    let inputs = inputs::gather(&s.root, usage.as_deref(), &s.hardware);
    let ctx = Ctx {
        root: s.root.clone(),
        work: s.work.clone(),
        session: now().replace(':', "-"),
        exe: std::env::current_exe().context("this program's path")?,
        z3_cap: s.z3,
        install: s.install,
        usage,
        cost: s.cost.clone(),
    };
    let runner = |a: &Action, t: Duration, c: u64| execute::execute(&ctx, a, t, c);
    run(s, &inputs, &ctx, &runner)
}
