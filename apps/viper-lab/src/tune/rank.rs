//! What the journal knows, ranked. A program's points are grouped by their output
//! (one DXIL, one candidate). L0 and L1 reject on hard criteria only (refused, failed)
//! and never rank: DXIL counts can move against the ISA's. L2 rejects too on RGA
//! without a listing, more scratch and fewer waves, then ranks by Pareto front over the
//! ISA's vector and scalar instructions, VGPRs and scratch, with a margin δ: a candidate
//! dominated by base or the front, and by more than δ in some count, is dropped; one
//! dominated by δ or less in every count goes on to the game with the front. No static
//! count is a verdict on performance.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::eval::{Fidelity, Outcome, status_name};
use super::record::Entry;
use super::space::Space;

/// What is known of the points of a space, from the journal.
#[derive(Debug, Default)]
pub struct Known {
    /// By program, by point: its translation (L1 where there is one, else L0).
    pub programs: BTreeMap<String, BTreeMap<usize, Outcome>>,
    /// By DXIL: its ISA, of the compiler most records are of.
    pub isa: HashMap<String, Outcome>,
    /// That compiler's toolchain entries.
    pub compiler: BTreeMap<String, String>,
    /// The highest fidelity of the translations.
    pub fidelity: Option<Fidelity>,
}

/// The journal's records of the points of `space` (`digests`: each point's options).
pub fn known(entries: &[Entry], digests: &[String]) -> Known {
    let point: HashMap<&str, usize> = digests
        .iter()
        .enumerate()
        .map(|(n, d)| (d.as_str(), n))
        .collect();
    let mut found = Known::default();
    let mut compilers: BTreeMap<BTreeMap<String, String>, Vec<&Entry>> = BTreeMap::new();
    for entry in entries {
        let Some(fidelity) = entry.fidelity() else {
            continue;
        };
        if fidelity == Fidelity::L2 {
            let mut tool = entry.run.toolchain.clone();
            tool.retain(|k, _| ["asic", "rga", "amdxc", "rga_args"].contains(&k.as_str()));
            compilers.entry(tool).or_default().push(entry);
            continue;
        }
        let Some(&n) = entry.keys.options.as_deref().and_then(|d| point.get(d)) else {
            continue;
        };
        let tried = found
            .programs
            .entry(entry.keys.subject.clone())
            .or_default();
        let better = tried.get(&n).is_none_or(|_| fidelity == Fidelity::L1);
        if better {
            tried.insert(n, entry.outcome());
        }
        found.fidelity = found.fidelity.max(Some(fidelity));
    }
    if let Some((tool, made)) = compilers.into_iter().max_by_key(|(_, made)| made.len()) {
        found.isa = made
            .iter()
            .map(|e| (e.keys.subject.clone(), e.outcome()))
            .collect();
        found.compiler = tool;
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Base,
    /// On the Pareto front at L2.
    Front,
    /// Within δ of the front.
    Margin,
    /// A distinct DXIL not compiled yet.
    Awaiting,
    Dominated,
    /// A hard criterion: RGA failed, more scratch, fewer waves.
    Rejected,
    SameIsa,
    SameDxil,
    Infeasible,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Base => "base",
            State::Front => "front",
            State::Margin => "within the margin",
            State::Awaiting => "awaiting L2",
            State::Dominated => "dominated",
            State::Rejected => "rejected",
            State::SameIsa => "same ISA as base",
            State::SameDxil => "same DXIL as base",
            State::Infeasible => "infeasible",
        }
    }

    /// Whether it goes on to the game.
    pub fn promoted(self) -> bool {
        matches!(self, State::Front | State::Margin)
    }
}

/// One output of a program: the points that give it, the simplest first.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub points: Vec<usize>,
    pub translation: Outcome,
    pub isa: Option<Outcome>,
    pub state: State,
    pub reasons: Vec<String>,
}

/// The ISA counts a front is drawn over, all the lower the better.
const OBJECTIVES: [&str; 4] = ["vector", "scalar", "vgprs", "scratch_bytes"];

fn objectives(isa: &Outcome) -> [f64; 4] {
    OBJECTIVES.map(|name| isa.counter(name).unwrap_or(0.0))
}

/// Whether `a` dominates `b`: no worse in any count, better in one.
fn dominates(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x <= y) && a.iter().zip(b).any(|(x, y)| x < y)
}

/// Whether `candidate`'s ISA is no worse than `base`'s in any count.
pub fn no_worse(candidate: &Outcome, base: &Outcome) -> bool {
    objectives(candidate)
        .iter()
        .zip(&objectives(base))
        .all(|(c, b)| c <= b)
}

pub fn change(name: &str, before: f64, after: f64) -> String {
    let pct = if before == 0.0 {
        0.0
    } else {
        100.0 * (after - before) / before
    };
    format!("{name} {before} → {after} ({pct:+.1} %)")
}

/// What a candidate is beside its state: its exactness, the caveats of its values,
/// whether the game can take it for one program, and its DXIL counts (no ranking).
fn notes(space: &Space, c: &Candidate, base: Option<&Outcome>) -> Vec<String> {
    let point = &space.points[c.points[0]];
    let mut notes = Vec::new();
    if !space.exact(point) {
        notes.push("inexact: a study only, never a default".to_owned());
    }
    notes.extend(space.notes(point));
    if c.points[0] != 0 && c.translation.feasible() {
        notes.push(if space.per_program(point) {
            "the game takes it for this program alone".to_owned()
        } else {
            "global in the game: every program takes it".to_owned()
        });
    }
    let dxil = |o: &Outcome| o.counter("instructions");
    if let (Some(base), Some(after)) = (base.and_then(dxil), dxil(&c.translation))
        && c.points[0] != 0
        && after != base
    {
        notes.push(format!(
            "{} (static, not a ranking)",
            change("DXIL instructions", base, after)
        ));
    }
    notes
}

/// A program's candidates, ranked: the points of `tried` grouped by output, judged
/// against `base` (point 0), with the ISAs of `isa` and the margin `margin` (a
/// fraction).
pub fn candidates(
    space: &Space,
    tried: &BTreeMap<usize, Outcome>,
    isa: &HashMap<String, Outcome>,
    margin: f64,
) -> Vec<Candidate> {
    let mut by_class: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (&n, outcome) in tried {
        by_class
            .entry(outcome.class(Fidelity::L1))
            .or_default()
            .push(n);
    }
    let base = tried.get(&0);
    let base_class = base.map(|o| o.class(Fidelity::L1));
    let base_isa = base
        .and_then(|o| isa.get(o.dxil.as_deref()?))
        .filter(|o| o.feasible());
    let mut found: Vec<Candidate> = by_class
        .into_iter()
        .map(|(class, mut points)| {
            points.sort_by_key(|&n| (space.changed(&space.points[n]).len(), n));
            let translation = tried[&points[0]].clone();
            let compiled = translation.dxil.as_ref().and_then(|d| isa.get(d)).cloned();
            let same = Some(&class) == base_class.as_ref();
            let (state, reason) = judge(
                &translation,
                compiled.as_ref(),
                base_isa,
                same,
                points[0] == 0,
            );
            Candidate {
                points,
                translation,
                isa: compiled,
                state,
                reasons: reason.into_iter().collect(),
            }
        })
        .collect();
    rank(space, &mut found, base_isa, margin);
    for c in &mut found {
        let more = notes(space, c, base);
        c.reasons.extend(more);
    }
    found.sort_by(|a, b| {
        let vector = |c: &Candidate| {
            c.isa
                .as_ref()
                .and_then(|o| o.counter("vector"))
                .unwrap_or(f64::MAX)
        };
        a.state
            .cmp(&b.state)
            .then(vector(a).total_cmp(&vector(b)))
            .then(a.points.cmp(&b.points))
    });
    found
}

/// A candidate's state before ranking, and why.
fn judge(
    translation: &Outcome,
    compiled: Option<&Outcome>,
    base_isa: Option<&Outcome>,
    same_dxil: bool,
    is_base: bool,
) -> (State, Option<String>) {
    let reason = translation.reason.clone().unwrap_or_default();
    if !translation.feasible() {
        return (
            State::Infeasible,
            Some(format!("{}: {reason}", status_name(translation.status))),
        );
    }
    if is_base {
        return (State::Base, None);
    }
    if same_dxil {
        return (
            State::SameDxil,
            Some("the same DXIL as base: inert for this program".to_owned()),
        );
    }
    let Some(compiled) = compiled else {
        return (
            State::Awaiting,
            Some("a DXIL of its own: to compile at L2".to_owned()),
        );
    };
    if !compiled.feasible() {
        return (State::Rejected, compiled.reason.clone());
    }
    let Some(base_isa) = base_isa else {
        return (State::Awaiting, Some("base has no ISA at L2".to_owned()));
    };
    if compiled.isa == base_isa.isa {
        return (
            State::SameIsa,
            Some("the same ISA as base: nothing to measure".to_owned()),
        );
    }
    let count = |o: &Outcome, name: &str| o.counter(name).unwrap_or(0.0);
    if count(compiled, "scratch_bytes") > count(base_isa, "scratch_bytes") {
        let said = change(
            "scratch bytes",
            count(base_isa, "scratch_bytes"),
            count(compiled, "scratch_bytes"),
        );
        return (State::Rejected, Some(said));
    }
    if count(compiled, "waves_per_simd") < count(base_isa, "waves_per_simd") {
        let said = change(
            "waves per SIMD",
            count(base_isa, "waves_per_simd"),
            count(compiled, "waves_per_simd"),
        );
        return (State::Rejected, Some(said));
    }
    (State::Front, None)
}

/// The front, the margin and the dominated among the candidates still `Front`.
fn rank(space: &Space, found: &mut [Candidate], base_isa: Option<&Outcome>, margin: f64) {
    let Some(base_isa) = base_isa else { return };
    let base = objectives(base_isa);
    let open: Vec<(usize, [f64; 4])> = found
        .iter()
        .enumerate()
        .filter(|(_, c)| c.state == State::Front)
        .filter_map(|(n, c)| Some((n, objectives(c.isa.as_ref()?))))
        .collect();
    let front: Vec<(usize, [f64; 4])> = open
        .iter()
        .filter(|(_, me)| !dominates(&base, me) && !open.iter().any(|(_, o)| dominates(o, me)))
        .copied()
        .collect();
    let labels: Vec<String> = found
        .iter()
        .map(|c| space.label(&space.points[c.points[0]]))
        .collect();
    for &(n, me) in &open {
        let deltas: Vec<String> = OBJECTIVES
            .iter()
            .zip(base.iter().zip(&me))
            .filter(|(_, (b, m))| b != m)
            .map(|(name, (b, m))| change(name, *b, *m))
            .collect();
        let deltas = deltas.join(", ");
        let c = &mut found[n];
        if front.iter().any(|(m, _)| *m == n) {
            c.reasons.push(format!(
                "on the front at L2: {deltas} (static, not a verdict)"
            ));
            continue;
        }
        let beyond = |f: &[f64; 4]| {
            dominates(f, &me) && f.iter().zip(&me).any(|(x, y)| *x < y * (1.0 - margin))
        };
        let by = std::iter::once((base, "base"))
            .chain(front.iter().map(|(m, f)| (*f, labels[*m].as_str())))
            .find(|(f, _)| beyond(f));
        match by {
            Some((_, who)) => {
                c.state = State::Dominated;
                c.reasons
                    .push(format!("dominated by {who} beyond the margin"));
            }
            None => {
                c.state = State::Margin;
                c.reasons.push(format!(
                    "within {:.0} % of the front: {deltas}",
                    100.0 * margin
                ));
            }
        }
    }
}

/// A point over a set of programs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tally {
    pub programs: usize,
    /// A DXIL other than base's.
    pub changed: usize,
    /// Infeasible where base is not.
    pub infeasible: usize,
    /// Programs both it and base have an ISA of.
    pub compiled: usize,
    /// The change of vector instructions, weighted by time in the game where known.
    pub vector_pct: Option<f64>,
    pub worse: usize,
    pub better: usize,
}

/// Each point over the programs `subset` keeps; `weights` their time in the game.
pub fn tally(
    known: &Known,
    point: usize,
    subset: &dyn Fn(&str) -> bool,
    weights: &BTreeMap<String, f64>,
) -> Tally {
    let mut t = Tally::default();
    let (mut weighted, mut total) = (0.0, 0.0);
    for (key, tried) in known.programs.iter().filter(|(k, _)| subset(k)) {
        let (Some(base), Some(at)) = (tried.get(&0), tried.get(&point)) else {
            continue;
        };
        t.programs += 1;
        t.infeasible += usize::from(base.feasible() && !at.feasible());
        t.changed += usize::from(at.feasible() && at.dxil != base.dxil);
        let compiled = |o: &Outcome| known.isa.get(o.dxil.as_deref()?).filter(|i| i.feasible());
        let (Some(b), Some(a)) = (compiled(base), compiled(at)) else {
            continue;
        };
        let count = |o: &Outcome, n: &str| o.counter(n).unwrap_or(0.0);
        t.compiled += 1;
        let rel = (count(a, "vector") - count(b, "vector")) / count(b, "vector").max(1.0);
        let w = weights.get(key).copied().unwrap_or(1.0);
        weighted += w * rel;
        total += w;
        let worse = rel > 0.005
            || count(a, "vgprs") > count(b, "vgprs")
            || count(a, "scratch_bytes") > count(b, "scratch_bytes");
        t.worse += usize::from(worse);
        t.better += usize::from(!worse && rel < -0.005);
    }
    t.vector_pct = (total > 0.0).then(|| 100.0 * weighted / total);
    t
}

/// The points grouped by what they give every program (points alike on these programs
/// are one row, the simplest first), base's group left out, in the order the global
/// table shows them: those with ISAs by their weighted vector change on the programs
/// `train` keeps, then the others by how many programs they change. Only the first
/// part is a ranking, and a static one.
pub fn global(
    space: &Space,
    known: &Known,
    train: &BTreeSet<String>,
    weights: &BTreeMap<String, f64>,
) -> Vec<(Vec<usize>, Tally)> {
    let signature = |p: usize| -> Vec<Option<String>> {
        known
            .programs
            .values()
            .map(|t| t.get(&p).map(|o| o.class(Fidelity::L1)))
            .collect()
    };
    let mut alike: BTreeMap<Vec<Option<String>>, Vec<usize>> = BTreeMap::new();
    for p in 0..space.points.len() {
        alike.entry(signature(p)).or_default().push(p);
    }
    let keep = |k: &str| train.contains(k);
    let mut rows: Vec<(Vec<usize>, Tally)> = alike
        .into_values()
        .filter(|points| points[0] != 0)
        .map(|mut points| {
            points.sort_by_key(|&n| (space.changed(&space.points[n]).len(), n));
            let t = tally(known, points[0], &keep, weights);
            (points, t)
        })
        .collect();
    rows.sort_by(|a, b| match (a.1.vector_pct, b.1.vector_pct) {
        (Some(x), Some(y)) => x.total_cmp(&y).then(a.1.worse.cmp(&b.1.worse)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.1.changed.cmp(&a.1.changed).then(a.0.cmp(&b.0)),
    });
    rows
}
