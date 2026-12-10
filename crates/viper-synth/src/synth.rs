//! CEGIS: enumerate, keep what matches the specification on every point, ask z3, turn
//! each counterexample into a point and start again; until a size bound, a time budget
//! or a bank cap. z3 is asked about final candidates only, never during the search.
//!
//! A problem is a specification (console semantics under `spec_env`) and the host
//! environments a target must match it under (`target_envs`, each a deterministic instance
//! of the host); a target is proved under each, with NaN payloads free, then decided under
//! the freer host models (`extra`: denormals one way for all, per operation, compares free,
//! `fmad` fused or not, the zero of `fmin`/`fmax`), which make its robustness.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::cost::{Cost, cost, pareto};
use crate::encode::{Choice, Denormals, Model};
use crate::enumerate::{Grammar, Knobs, Level, Points, Search, Settings as Bank};
use crate::eval::{Env, Val, eval, fold};
use crate::expr::{Expr, Var, parse, vars};
use crate::inputs::{Rng, seeds};
use crate::smt::Solver;
use crate::ty::Ty;
use crate::verify::{Claim, Verdict, verify, witness};

/// A host freedom a found form is also decided under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Freedom {
    /// Denormals read one way by every operation (two choices).
    Uniform,
    /// Each operation's own reading (DXIL's `any`).
    PerOperation,
    /// Compares, minimum and maximum free, arithmetic as the environment.
    TestsFree,
    /// `fmad` fused or not.
    Fmad,
    /// The zero `fmin`/`fmax` give of two zeros.
    Zeros,
}

impl Freedom {
    pub fn model(self, env: &Env) -> Model {
        let base = Model::exact(env, true);
        match self {
            Freedom::Uniform => base.with_denormals(Denormals::Uniform),
            Freedom::PerOperation => base.with_denormals(Denormals::Any),
            Freedom::TestsFree => base.with_denormals(Denormals::TestsFree { arith: env.flush }),
            Freedom::Fmad => base.with_fusion(Choice::Free),
            Freedom::Zeros => Model {
                zero_first: Choice::Free,
                ..base
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Baseline {
    pub name: String,
    pub expr: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Problem {
    pub id: String,
    pub family: String,
    pub title: String,
    pub vars: String,
    pub spec: String,
    #[serde(default)]
    pub pre: Option<String>,
    pub spec_env: Env,
    pub target_envs: Vec<Env>,
    #[serde(default)]
    pub extra: Vec<Freedom>,
    pub grammar: Grammar,
    pub max_size: usize,
    #[serde(default)]
    pub baselines: Vec<Baseline>,
    #[serde(default)]
    pub assumptions: Vec<String>,
    /// The size of the best known solution, for the benchmarks.
    #[serde(default)]
    pub known: Option<usize>,
    /// Targets to try beyond the search, unconditionally then under an inferred
    /// precondition.
    #[serde(default)]
    pub hypotheses: Vec<String>,
    /// The operands a precondition may speak of (every one if empty): a constant's, when
    /// the translator knows only that one.
    #[serde(default)]
    pub fact_vars: Vec<String>,
}

impl Problem {
    pub fn vars(&self) -> Vec<Var> {
        vars(&self.vars)
    }

    pub fn parse(&self, text: &str) -> Expr {
        parse(text, &self.vars()).unwrap_or_else(|why| panic!("{}: {text}: {why}", self.id))
    }

    pub fn spec(&self) -> Expr {
        self.parse(&self.spec)
    }

    pub fn pre(&self) -> Option<Expr> {
        self.pre.as_deref().map(|p| self.parse(p))
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Settings {
    pub knobs: Knobs,
    pub budget_ms: u64,
    pub smt_ms: u64,
    pub inputs: usize,
    pub seed: u64,
    pub cap: usize,
    pub alternatives: usize,
    pub divide: bool,
    /// Sizes searched past the first one with a proved solution.
    pub slack: usize,
    pub max_restarts: usize,
    /// Candidates verified per size at most.
    pub max_verify: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            knobs: Knobs::ALL,
            budget_ms: 60_000,
            smt_ms: 10_000,
            inputs: 96,
            seed: 0x5EED,
            cap: 2_000_000,
            alternatives: 4,
            divide: true,
            slack: 0,
            max_restarts: 64,
            max_verify: 32,
        }
    }
}

/// One verification: under which model, what it gave, how long the solver took.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub model: String,
    pub verdict: String,
    pub ms: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub counterexample: Vec<(String, u64)>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

impl Check {
    fn of(model: &Model, v: &Verdict, took: Duration) -> Check {
        let (counterexample, reason) = match v {
            Verdict::Refuted { shown, .. } => (shown.clone(), String::new()),
            Verdict::Unknown(why) => (Vec::new(), why.clone()),
            Verdict::Proved => (Vec::new(), String::new()),
        };
        Check {
            model: model.name(),
            verdict: v.name().to_string(),
            ms: took.as_millis() as u64,
            counterexample,
            reason,
        }
    }

    pub fn proved(&self) -> bool {
        self.verdict == "proved"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Found {
    pub expr: String,
    pub size: usize,
    pub cost: Cost,
    pub checks: Vec<Check>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stats {
    pub candidates: u64,
    pub classes: u64,
    pub alternatives: u64,
    pub roots: u64,
    pub unverified_dominated: u64,
    pub verifications: u64,
    pub verify_ms: u64,
    pub counterexamples: u64,
    pub restarts: u64,
    pub inputs: usize,
    /// The largest size searched to the end.
    pub complete_size: usize,
    pub timed_out: bool,
    pub bank_full: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub problem: String,
    /// `none`, `satisfiable`, `vacuous` or `unknown: <why>`.
    pub precondition: String,
    pub found: Vec<Found>,
    pub baselines: Vec<(String, Found)>,
    pub unknown: Vec<(String, String)>,
    pub refuted: Vec<(String, Vec<(String, u64)>)>,
    pub levels: Vec<Level>,
    /// Targets right only under a precondition, with the weakest one found.
    pub conditional: Vec<crate::precond::Inferred>,
    /// Hypotheses and near misses no precondition of the vocabulary saves.
    pub unsaved: Vec<String>,
    pub stats: Stats,
    /// Against the best proved baseline: `cheaper`, `equal`, `none`; `found` or `none`
    /// without a baseline. A static estimate, never a speed.
    pub verdict: String,
}

/// Whether `target` is the specification under `model`, through the cache.
#[allow(clippy::too_many_arguments)]
pub(crate) fn decide(
    z3: &Solver,
    p: &Problem,
    v: &[Var],
    spec: &Expr,
    pre: Option<&Expr>,
    target: &Expr,
    model: Model,
    cache: &mut HashMap<String, Check>,
    stats: &mut Stats,
) -> (Verdict, Check) {
    let spec_model = Model::exact(&p.spec_env, false);
    let key = format!(
        "{}|console {}|host {}|{}",
        crate::registry::rule_id(
            &p.vars,
            &spec.show(v),
            &target.show(v),
            pre.map(|e| e.show(v)).as_deref()
        ),
        spec_model.name(),
        model.name(),
        crate::registry::semantics()
    );
    if let Some(c) = cache.get(&key) {
        let verdict = match c.verdict.as_str() {
            "proved" => Verdict::Proved,
            "refuted" => Verdict::Refuted {
                inputs: v
                    .iter()
                    .map(|x| {
                        c.counterexample
                            .iter()
                            .find(|(n, _)| *n == x.name)
                            .map_or(0, |(_, b)| *b)
                    })
                    .collect(),
                shown: c.counterexample.clone(),
            },
            _ => Verdict::Unknown(c.reason.clone()),
        };
        return (verdict, c.clone());
    }
    let claim = Claim {
        vars: v,
        pre,
        spec,
        spec_model,
        target,
        target_model: model,
    };
    let (verdict, took) = verify(z3, &p.id, &claim);
    stats.verifications += 1;
    stats.verify_ms += took.as_millis() as u64;
    let check = Check::of(&model, &verdict, took);
    cache.insert(key, check.clone());
    (verdict, check)
}

fn holds(pre: Option<&Expr>, row: &[u64], env: &Env, tys: &[Ty]) -> bool {
    pre.is_none_or(|p| {
        let v = eval(p, row, env, tys);
        !v.poison && v.bits == 1
    })
}

/// Inputs where the precondition holds: the seeds that meet it, witnesses from z3, then
/// random tuples that do. `Err` with the precondition's status where there is none.
fn starting_inputs(
    z3: &Solver,
    p: &Problem,
    s: &Settings,
    v: &[Var],
    pre: Option<&Expr>,
    rng: &mut Rng,
) -> Result<Vec<Vec<u64>>, String> {
    let tys: Vec<Ty> = v.iter().map(|x| x.ty).collect();
    let mut inputs = seeds(&tys, s.inputs, rng);
    let Some(pre) = pre else { return Ok(inputs) };
    let model = Model::exact(&p.spec_env, false);
    inputs.retain(|r| holds(Some(pre), r, &p.spec_env, &tys));
    for _ in 0..8 {
        match witness(z3, v, Some(pre), model, &inputs) {
            Ok(Some(w)) => inputs.push(w),
            Ok(None) if inputs.is_empty() => return Err("vacuous".into()),
            Ok(None) => break,
            Err(why) if inputs.is_empty() => return Err(format!("unknown: {why}")),
            Err(_) => break,
        }
    }
    for _ in 0..50_000 {
        if inputs.len() >= s.inputs {
            break;
        }
        let row: Vec<u64> = tys.iter().map(|&t| rng.value(t)).collect();
        if holds(Some(pre), &row, &p.spec_env, &tys) && !inputs.contains(&row) {
            inputs.push(row);
        }
    }
    Ok(inputs)
}

/// The forms of `prods` to verify at one size: realised, new, the Pareto set first.
fn to_verify(
    search: &Search,
    prods: &[crate::enumerate::Prod],
    seen: &HashSet<String>,
    v: &[Var],
    limit: usize,
    stats: &mut Stats,
) -> Vec<(Expr, Cost)> {
    let mut forms: Vec<(Cost, Expr)> = Vec::new();
    let mut texts: HashSet<String> = HashSet::new();
    for prod in prods {
        for (e, c) in search.realise(prod) {
            let t = e.show(v);
            if !seen.contains(&t) && texts.insert(t) {
                forms.push((c, e));
            }
        }
    }
    let all = forms.len();
    let front = pareto(forms);
    stats.unverified_dominated += (all - front.len()) as u64;
    front.into_iter().take(limit).map(|(c, e)| (e, c)).collect()
}

/// Proved under every target environment; else the first other verdict.
#[allow(clippy::too_many_arguments)]
fn under_targets(
    z3: &Solver,
    p: &Problem,
    v: &[Var],
    spec: &Expr,
    pre: Option<&Expr>,
    e: &Expr,
    cache: &mut HashMap<String, Check>,
    stats: &mut Stats,
) -> (Verdict, Vec<Check>) {
    let mut checks = Vec::new();
    for env in &p.target_envs {
        let (verdict, check) = decide(
            z3,
            p,
            v,
            spec,
            pre,
            e,
            Model::exact(env, true),
            cache,
            stats,
        );
        checks.push(check);
        if verdict != Verdict::Proved {
            return (verdict, checks);
        }
    }
    (Verdict::Proved, checks)
}

pub fn synthesize(
    z3: &Solver,
    p: &Problem,
    s: &Settings,
    cache: &mut HashMap<String, Check>,
) -> Outcome {
    let start = Instant::now();
    let deadline = start + Duration::from_millis(s.budget_ms);
    let z3 = &z3.limited(Duration::from_millis(s.smt_ms));
    let v = p.vars();
    let tys: Vec<Ty> = v.iter().map(|x| x.ty).collect();
    let (spec, pre) = (p.spec(), p.pre());
    let mut stats = Stats::default();
    let mut rng = Rng::new(s.seed);
    let mut outcome = Outcome {
        problem: p.id.clone(),
        precondition: if pre.is_some() {
            "satisfiable".into()
        } else {
            "none".into()
        },
        found: Vec::new(),
        baselines: Vec::new(),
        unknown: Vec::new(),
        refuted: Vec::new(),
        levels: Vec::new(),
        conditional: Vec::new(),
        unsaved: Vec::new(),
        stats: Stats::default(),
        verdict: "none".into(),
    };
    let mut inputs = match starting_inputs(z3, p, s, &v, pre.as_ref(), &mut rng) {
        Ok(inputs) => inputs,
        Err(status) => {
            outcome.precondition = status;
            outcome.stats.elapsed_ms = start.elapsed().as_millis() as u64;
            return outcome;
        }
    };
    let mut seen: HashSet<String> = HashSet::new();
    let mut found: Vec<(Cost, Found)> = Vec::new();
    let mut first_found: Option<usize> = None;
    let near: Vec<Expr>;
    'restart: loop {
        stats.inputs = inputs.len();
        let points = Points {
            inputs: inputs.clone(),
            envs: p.target_envs.clone(),
        };
        let spec_vals: Vec<Val> = (0..points.len())
            .map(|i| {
                eval(
                    &spec,
                    &points.inputs[i % points.inputs.len()],
                    &p.spec_env,
                    &tys,
                )
            })
            .collect();
        let bank = Bank {
            knobs: s.knobs,
            max_size: p.max_size,
            cap: s.cap,
            alternatives: s.alternatives,
        };
        let mut search = Search::new(&v, &points, spec_vals, spec.ty(&v), &p.grammar, &bank);
        outcome.levels.clear();
        for size in 0..=p.max_size {
            let (level, mut roots) = if size == 0 {
                (
                    Level {
                        size: 0,
                        complete: true,
                        ..Level::default()
                    },
                    search.leaves(),
                )
            } else {
                search.level(size, deadline)
            };
            stats.candidates += level.candidates;
            stats.alternatives += level.alternatives;
            stats.roots += level.roots;
            let complete = level.complete;
            outcome.levels.push(level);
            if s.divide && found.is_empty() {
                roots.extend(search.divide(64));
            }
            for (e, c) in to_verify(&search, &roots, &seen, &v, s.max_verify, &mut stats) {
                let text = e.show(&v);
                seen.insert(text.clone());
                let (verdict, checks) =
                    under_targets(z3, p, &v, &spec, pre.as_ref(), &e, cache, &mut stats);
                match verdict {
                    Verdict::Proved => {
                        first_found = Some(first_found.map_or(e.size(), |f| f.min(e.size())));
                        found.push((
                            c,
                            Found {
                                expr: text,
                                size: e.size(),
                                cost: c,
                                checks,
                            },
                        ));
                    }
                    Verdict::Unknown(why) => outcome.unknown.push((text, why)),
                    Verdict::Refuted { inputs: cex, shown } => {
                        outcome.refuted.push((text, shown));
                        let fresh =
                            !inputs.contains(&cex) && holds(pre.as_ref(), &cex, &p.spec_env, &tys);
                        if fresh && stats.restarts < s.max_restarts as u64 {
                            inputs.push(cex);
                            stats.counterexamples += 1;
                            stats.restarts += 1;
                            continue 'restart;
                        }
                    }
                }
            }
            stats.classes = search.classes() as u64;
            if !complete {
                stats.timed_out = Instant::now() > deadline;
                stats.bank_full = !stats.timed_out;
                break;
            }
            stats.complete_size = size;
            if first_found.is_some_and(|f| size >= f + s.slack) {
                break;
            }
        }
        near = search
            .near_misses(3)
            .iter()
            .filter_map(|prod| search.realise(prod).into_iter().next())
            .map(|(e, _)| e)
            .collect();
        break;
    }
    outcome.found = pareto(found).into_iter().map(|(_, f)| f).collect();
    let extra_models: Vec<Model> = p
        .extra
        .iter()
        .flat_map(|f| p.target_envs.iter().map(move |env| f.model(env)))
        .collect();
    for b in &p.baselines {
        let e = fold(&p.parse(&b.expr), &p.target_envs[0]);
        let (_, mut checks) = under_targets(z3, p, &v, &spec, pre.as_ref(), &e, cache, &mut stats);
        for m in &extra_models {
            checks.push(decide(z3, p, &v, &spec, pre.as_ref(), &e, *m, cache, &mut stats).1);
        }
        outcome.baselines.push((
            b.name.clone(),
            Found {
                expr: e.show(&v),
                size: e.size(),
                cost: cost(&e, &v),
                checks,
            },
        ));
    }
    if Instant::now() < deadline {
        conditional(z3, p, s, &mut outcome, &near, &inputs, cache, &mut stats);
    }
    for f in &mut outcome.found {
        let e = parse(&f.expr, &v).expect("a form the search wrote");
        for m in &extra_models {
            f.checks
                .push(decide(z3, p, &v, &spec, pre.as_ref(), &e, *m, cache, &mut stats).1);
        }
    }
    outcome.verdict = compare(&outcome, p.target_envs.len());
    stats.elapsed_ms = start.elapsed().as_millis() as u64;
    outcome.stats = stats;
    outcome
}

/// The limit of one question while inferring a precondition: most proofs take well under a
/// second; a question that needs bit-blasted products is given up as unknown.
const INFER_MS: u64 = 3_000;

/// The hypotheses, and the near misses cheaper than every form proved, under the weakest
/// precondition of the vocabulary that makes them right.
#[allow(clippy::too_many_arguments)]
fn conditional(
    z3: &Solver,
    p: &Problem,
    s: &Settings,
    o: &mut Outcome,
    near: &[Expr],
    inputs: &[Vec<u64>],
    cache: &mut HashMap<String, Check>,
    stats: &mut Stats,
) {
    let v = p.vars();
    let spec = p.spec();
    let pre = p.pre();
    let best = o
        .found
        .iter()
        .map(|f| f.cost.isa())
        .chain(o.baselines.iter().map(|(_, b)| b.cost.isa()))
        .min()
        .unwrap_or(u32::MAX);
    let mut targets: Vec<Expr> = p.hypotheses.iter().map(|h| p.parse(h)).collect();
    targets.extend(near.iter().filter(|e| cost(e, &v).isa() < best).cloned());
    for t in targets {
        let text = t.show(&v);
        if o.found.iter().any(|f| f.expr == text) {
            continue;
        }
        let (verdict, checks) = under_targets(z3, p, &v, &spec, pre.as_ref(), &t, cache, stats);
        if verdict == Verdict::Proved {
            o.found.push(Found {
                expr: text,
                size: t.size(),
                cost: cost(&t, &v),
                checks,
            });
            continue;
        }
        let quick = z3.limited(Duration::from_millis(s.smt_ms.min(INFER_MS)));
        let inferred = crate::precond::infer(&quick, p, &t, inputs, s.max_verify, cache, stats);
        if inferred.is_empty() {
            o.unsaved.push(text);
        }
        o.conditional.extend(inferred);
    }
}

/// The best found form against the best baseline proved under the target environments.
fn compare(o: &Outcome, n: usize) -> String {
    let proved: Vec<&Found> = o
        .baselines
        .iter()
        .map(|(_, b)| b)
        .filter(|b| b.checks.iter().take(n).all(Check::proved))
        .collect();
    let best = proved.iter().min_by_key(|b| (b.cost.isa(), b.cost.dxil));
    match (best, o.found.is_empty()) {
        (_, true) => "none".into(),
        (None, false) => "found".into(),
        (Some(b), false) => {
            let cheaper = o.found.iter().any(|f| {
                f.cost.isa() < b.cost.isa()
                    || (f.cost.isa() == b.cost.isa() && f.cost.dominates(&b.cost))
            });
            let equal = o.found.iter().any(|f| f.cost.isa() == b.cost.isa());
            if cheaper {
                "cheaper"
            } else if equal {
                "equal"
            } else {
                "none"
            }
            .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::smt::solver;

    /// The default settings with a budget no load on the machine reaches: the tests check
    /// what is found, not how fast.
    fn patient() -> Settings {
        Settings {
            budget_ms: 3_600_000,
            ..Settings::default()
        }
    }

    fn bits() -> Grammar {
        Grammar {
            ops: [
                "add", "sub", "and", "or", "xor", "not", "shl", "lshr", "ashr", "icmp.ult",
                "select",
            ]
            .map(String::from)
            .to_vec(),
            consts: ["0:i32", "1:i32", "-1:i32", "31:i32"]
                .map(String::from)
                .to_vec(),
            types: vec![Ty::I32, Ty::I1],
        }
    }

    fn problem(spec: &str, pre: Option<&str>, max_size: usize) -> Problem {
        Problem {
            id: "test".into(),
            family: "test".into(),
            title: "test".into(),
            vars: "x:i32".into(),
            spec: spec.into(),
            pre: pre.map(String::from),
            spec_env: Env::HOST_KEPT,
            target_envs: vec![Env::HOST_KEPT],
            extra: Vec::new(),
            grammar: bits(),
            max_size,
            baselines: Vec::new(),
            assumptions: Vec::new(),
            known: None,
            hypotheses: Vec::new(),
            fact_vars: Vec::new(),
        }
    }

    #[test]
    fn the_absolute_value_is_found_and_proved() {
        let Some(z3) = solver("synth::tests::the_absolute_value_is_found_and_proved") else {
            return;
        };
        let p = problem("(select (icmp.slt x 0:i32) (mul x -1:i32) x)", None, 4);
        let o = synthesize(z3, &p, &patient(), &mut HashMap::new());
        assert!(
            o.found
                .iter()
                .any(|f| f.expr == "(sub (xor x (ashr x 31:i32)) (ashr x 31:i32))"),
            "{:?}",
            o.found
        );
        assert!(
            o.found.iter().all(|f| f.checks.iter().all(Check::proved)),
            "{:?}",
            o.found
        );
        assert!(!o.found.is_empty(), "{o:?}");
        assert_eq!(o.stats.complete_size, 4);
    }

    #[test]
    fn a_verdict_is_not_reused_under_another_console_mode() {
        let Some(z3) = solver("synth::tests::a_verdict_is_not_reused_under_another_console_mode")
        else {
            return;
        };
        let or = "(select (or (fcmp.oeq a 0.0:f32) (fcmp.oeq b 0.0:f32)) 0.0:f32 (fmul a b))";
        let mut cache = HashMap::new();
        let mut verdicts = Vec::new();
        for before in [false, true] {
            let p = Problem {
                vars: "a:f32 b:f32".into(),
                spec: "(legacy_mul a b)".into(),
                spec_env: Env {
                    zero_test_before_flush: before,
                    ..Env::CONSOLE_TITLE
                },
                target_envs: vec![Env::HOST_FLUSHED],
                ..problem("x", None, 0)
            };
            let (v, e) = (p.vars(), p.parse(or));
            let model = Model::exact(&Env::HOST_FLUSHED, true);
            let mut stats = Stats::default();
            let (verdict, _) = decide(
                z3,
                &p,
                &v,
                &p.spec(),
                None,
                &e,
                model,
                &mut cache,
                &mut stats,
            );
            verdicts.push(verdict.name());
        }
        assert_eq!(verdicts, ["proved", "refuted"]);
    }

    #[test]
    fn a_precondition_that_never_holds_is_refused() {
        let Some(z3) = solver("synth::tests::a_precondition_that_never_holds_is_refused") else {
            return;
        };
        let p = problem("x", Some("(and (icmp.ult x 3:i32) (icmp.ult 5:i32 x))"), 2);
        let o = synthesize(z3, &p, &patient(), &mut HashMap::new());
        assert_eq!(o.precondition, "vacuous");
        assert!(o.found.is_empty());
    }

    #[test]
    fn a_precondition_admits_a_cheaper_form() {
        let Some(z3) = solver("synth::tests::a_precondition_admits_a_cheaper_form") else {
            return;
        };
        let p = problem(
            "(select (icmp.ult x 0x80000000:i32) x (sub 0:i32 x))",
            Some("(icmp.ult x 0x80000000:i32)"),
            2,
        );
        let o = synthesize(z3, &p, &patient(), &mut HashMap::new());
        assert_eq!(o.found.first().map(|f| f.expr.as_str()), Some("x"), "{o:?}");
    }
}
