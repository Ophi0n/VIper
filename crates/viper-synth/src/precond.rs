//! Preconditions for a target that is wrong in general, as Hydra infers them: candidates
//! from a vocabulary of facts about the operands (never an arbitrary predicate), kept if
//! they hold on a point where the target is right and on no point where it is wrong,
//! tried weakest first (the one that accepts the most right points), proved by z3, each
//! counterexample a new wrong point; a fact with a bound is then weakened by dichotomy.
//!
//! The vocabulary is what the translator can know of a value: `proofs.rs`'s facts (bounds,
//! a NaN possible or not, finite), and of a constant anything, its exact value included.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::encode::Model;
use crate::eval::eval;
use crate::expr::{Expr, Var, parse};
use crate::smt::Solver;
use crate::synth::{Check, Problem, Stats, decide};
use crate::ty::Ty;
use crate::verify::Verdict;

/// A fact about one operand, `bound` an exponent where it has one.
#[derive(Debug, Clone, PartialEq)]
struct Fact {
    kind: Kind,
    var: usize,
    bound: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Finite,
    NonZero,
    NeverTiny,
    Clean,
    Normal,
    PowerOfTwo,
    /// |x| >= 2^bound
    AbsAtLeast,
    /// |x| < 2^bound
    AbsBelow,
    /// x < 2^bound, unsigned
    Below,
}

/// 2^k as a float's bits, k from -126 to 127.
fn pow2(k: i32) -> String {
    format!("{:#010x}:f32", ((k + 127) as u32) << 23)
}

impl Fact {
    fn text(&self, vars: &[Var]) -> String {
        let x = &vars[self.var].name;
        let finite = format!("(fcmp.olt (fabs {x}) 0x7f800000:f32)");
        let never_tiny = format!("(fcmp.uge (fabs {x}) 0x00800000:f32)");
        match self.kind {
            Kind::Finite => finite,
            Kind::NonZero if vars[self.var].ty == Ty::F32 => format!("(fcmp.une {x} 0.0:f32)"),
            Kind::NonZero => format!("(icmp.ne {x} 0:{})", vars[self.var].ty),
            Kind::NeverTiny => never_tiny,
            Kind::Clean => format!("(or (fcmp.uno {x} {x}) (icmp.sle 0:i32 (bitcast:i32 {x})))"),
            Kind::Normal => format!("(and {finite} {never_tiny})"),
            Kind::PowerOfTwo => format!(
                "(and (icmp.eq (and (bitcast:i32 {x}) 0x007fffff:i32) 0:i32) (and {finite} {never_tiny}))"
            ),
            Kind::AbsAtLeast => format!("(fcmp.oge (fabs {x}) {})", pow2(self.bound)),
            Kind::AbsBelow => format!("(fcmp.olt (fabs {x}) {})", pow2(self.bound)),
            Kind::Below => format!(
                "(icmp.ult {x} {}:{})",
                1u64 << self.bound,
                vars[self.var].ty
            ),
        }
    }

    /// The bound one step weaker, toward `to`.
    fn weaker_direction(&self) -> i32 {
        match self.kind {
            Kind::AbsAtLeast => -1,
            Kind::AbsBelow | Kind::Below => 1,
            _ => 0,
        }
    }
}

/// Unknown answers after which the inference stops: the solver cannot decide this target.
const GIVE_UP: usize = 3;

const GRID: [i32; 17] = [
    -126, -100, -64, -32, -16, -8, -2, -1, 0, 1, 2, 8, 16, 32, 64, 100, 127,
];

fn vocabulary(vars: &[Var]) -> Vec<Fact> {
    let mut out = Vec::new();
    for (var, v) in vars.iter().enumerate() {
        let fact = |kind, bound| Fact { kind, var, bound };
        match v.ty {
            Ty::F32 => {
                out.extend(
                    [
                        Kind::Finite,
                        Kind::NonZero,
                        Kind::NeverTiny,
                        Kind::Clean,
                        Kind::Normal,
                        Kind::PowerOfTwo,
                    ]
                    .map(|k| fact(k, 0)),
                );
                out.extend(GRID.iter().map(|&b| fact(Kind::AbsAtLeast, b)));
                out.extend(GRID.iter().map(|&b| fact(Kind::AbsBelow, b)));
            }
            Ty::I32 | Ty::I16 | Ty::I64 => {
                out.push(fact(Kind::NonZero, 0));
                out.extend(
                    (1..v.ty.bits() as i32)
                        .filter(|b| b % 4 == 0 || *b == 1)
                        .map(|b| fact(Kind::Below, b)),
                );
            }
            Ty::I1 => {}
        }
    }
    out
}

/// A precondition under which a target is proved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inferred {
    pub target: String,
    pub pre: String,
    pub checks: Vec<Check>,
    /// Preconditions proved or refuted on the way.
    pub tried: usize,
    /// Points of the search it accepts where the target is right.
    pub accepted: usize,
}

fn conjunction(parts: &[String]) -> String {
    match parts {
        [one] => one.clone(),
        [first, rest @ ..] => format!("(and {first} {})", conjunction(rest)),
        [] => "1:i1".into(),
    }
}

struct Ctx<'a> {
    z3: &'a Solver,
    p: &'a Problem,
    vars: Vec<Var>,
    spec: Expr,
    target: Expr,
    cache: &'a mut HashMap<String, Check>,
    stats: &'a mut Stats,
    tried: usize,
}

impl Ctx<'_> {
    fn pre_with(&self, facts: &[&Fact]) -> String {
        let mut parts: Vec<String> = self.p.pre.iter().cloned().collect();
        parts.extend(facts.iter().map(|f| f.text(&self.vars)));
        conjunction(&parts)
    }

    /// Proved under every target environment, or the first other verdict.
    fn prove(&mut self, pre: &str) -> (Verdict, Vec<Check>) {
        self.tried += 1;
        let pre = parse(pre, &self.vars).expect("a precondition of the vocabulary");
        let mut checks = Vec::new();
        for env in &self.p.target_envs {
            let (v, c) = decide(
                self.z3,
                self.p,
                &self.vars,
                &self.spec,
                Some(&pre),
                &self.target,
                Model::exact(env, true),
                self.cache,
                self.stats,
            );
            checks.push(c);
            if v != Verdict::Proved {
                return (v, checks);
            }
        }
        (Verdict::Proved, checks)
    }
}

fn holds(text: &str, vars: &[Var], row: &[u64], p: &Problem) -> bool {
    let tys: Vec<Ty> = vars.iter().map(|v| v.ty).collect();
    let e = parse(text, vars).expect("a fact");
    let v = eval(&e, row, &p.spec_env, &tys);
    !v.poison && v.bits == 1
}

/// The weakest preconditions of the vocabulary (one fact or two) under which `target` is
/// the specification, from points `inputs`: one for each set of operands they constrain,
/// three at most, the facts only of the operands `p.fact_vars` names (all without a name);
/// at most `budget` proofs tried.
#[allow(clippy::too_many_arguments)]
pub fn infer(
    z3: &Solver,
    p: &Problem,
    target: &Expr,
    inputs: &[Vec<u64>],
    budget: usize,
    cache: &mut HashMap<String, Check>,
    stats: &mut Stats,
) -> Vec<Inferred> {
    let vars = p.vars();
    let tys: Vec<Ty> = vars.iter().map(|v| v.ty).collect();
    let spec = p.spec();
    let right = |row: &[u64]| {
        crate::eval::same(
            spec.ty(&vars),
            eval(&spec, row, &p.spec_env, &tys),
            eval(target, row, &p.target_envs[0], &tys),
        )
    };
    let in_domain = |r: &&Vec<u64>| p.pre.as_ref().is_none_or(|pre| holds(pre, &vars, r, p));
    let (mut good, mut bad): (Vec<Vec<u64>>, Vec<Vec<u64>>) = inputs
        .iter()
        .filter(in_domain)
        .cloned()
        .partition(|r| right(r));
    let mut out: Vec<Inferred> = Vec::new();
    if good.is_empty() {
        return out;
    }
    let given = |f: &Fact| {
        p.pre
            .as_ref()
            .is_some_and(|pre| pre.contains(&f.text(&vars)))
    };
    let allowed =
        |f: &Fact| (p.fact_vars.is_empty() || p.fact_vars.contains(&vars[f.var].name)) && !given(f);
    let facts: Vec<Fact> = vocabulary(&vars).into_iter().filter(allowed).collect();
    let mut ctx = Ctx {
        z3,
        p,
        vars: vars.clone(),
        spec: spec.clone(),
        target: target.clone(),
        cache,
        stats,
        tried: 0,
    };
    let texts: Vec<String> = facts.iter().map(|f| f.text(&vars)).collect();
    let truth: Vec<(Vec<bool>, Vec<bool>)> = texts
        .iter()
        .map(|t| {
            (
                good.iter().map(|r| holds(t, &vars, r, p)).collect(),
                bad.iter().map(|r| holds(t, &vars, r, p)).collect(),
            )
        })
        .collect();
    let mut options: Vec<(usize, Vec<usize>)> = Vec::new();
    for i in 0..facts.len() {
        for j in i..facts.len() {
            let pick = if i == j { vec![i] } else { vec![i, j] };
            let accepts_bad = (0..bad.len()).any(|b| pick.iter().all(|&f| truth[f].1[b]));
            let accepted = (0..good.len())
                .filter(|&g| pick.iter().all(|&f| truth[f].0[g]))
                .count();
            if !accepts_bad && accepted > 0 {
                options.push((accepted, pick));
            }
        }
    }
    options.sort_by_key(|(accepted, pick)| (std::cmp::Reverse(*accepted), pick.len()));
    let mut constrained: Vec<Vec<usize>> = Vec::new();
    let mut unknown = 0;
    for (accepted, pick) in options {
        if ctx.tried >= budget || out.len() == 3 || unknown >= GIVE_UP {
            break;
        }
        let chosen: Vec<&Fact> = pick.iter().map(|&i| &facts[i]).collect();
        let mut on: Vec<usize> = chosen.iter().map(|f| f.var).collect();
        on.sort_unstable();
        on.dedup();
        let excluded = bad
            .iter()
            .any(|r| holds(&ctx.pre_with(&chosen), &vars, r, p));
        if excluded || constrained.contains(&on) {
            continue;
        }
        let (verdict, checks) = ctx.prove(&ctx.pre_with(&chosen));
        match verdict {
            Verdict::Proved => {
                let (pre, checks) = weaken(&mut ctx, &chosen, checks, budget);
                out.push(Inferred {
                    target: target.show(&vars),
                    pre,
                    checks,
                    tried: ctx.tried,
                    accepted,
                });
                constrained.push(on);
            }
            Verdict::Refuted { inputs: cex, .. } => {
                if right(&cex) {
                    good.push(cex);
                } else {
                    bad.push(cex);
                }
            }
            Verdict::Unknown(_) => unknown += 1,
        }
    }
    out
}

/// The proved `facts` with each bound moved as far toward weaker as z3 still proves.
fn weaken(
    ctx: &mut Ctx,
    facts: &[&Fact],
    mut checks: Vec<Check>,
    budget: usize,
) -> (String, Vec<Check>) {
    let mut facts: Vec<Fact> = facts.iter().map(|&f| f.clone()).collect();
    for i in 0..facts.len() {
        let step = facts[i].weaker_direction();
        if step == 0 {
            continue;
        }
        let limit = if step < 0 {
            -126
        } else if facts[i].kind == Kind::Below {
            31
        } else {
            127
        };
        let (mut proved, mut failed) = (facts[i].bound, limit + step);
        while (failed - proved).abs() > 1 && ctx.tried < budget + 16 {
            let mid = proved + (failed - proved) / 2;
            let mut trial = facts.clone();
            trial[i].bound = mid;
            let refs: Vec<&Fact> = trial.iter().collect();
            let (v, c) = ctx.prove(&ctx.pre_with(&refs));
            if v == Verdict::Proved {
                proved = mid;
                checks = c;
            } else {
                failed = mid;
            }
        }
        facts[i].bound = proved;
    }
    let refs: Vec<&Fact> = facts.iter().collect();
    (ctx.pre_with(&refs), checks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enumerate::Grammar;
    use crate::eval::Env;
    use crate::inputs::{Rng, seeds};
    use crate::smt::solver;

    #[test]
    fn a_product_plus_zero_is_the_legacy_one_by_a_factor_of_one_or_more() {
        let Some(z3) = solver("precond::a_product_plus_zero_is_the_legacy_one") else {
            return;
        };
        let p = Problem {
            id: "test".into(),
            family: "test".into(),
            title: "test".into(),
            vars: "k:f32 b:f32".into(),
            spec: "(legacy_mul k b)".into(),
            pre: Some("(fcmp.olt (fabs k) 0x7f800000:f32)".into()),
            spec_env: Env::CONSOLE_KEPT,
            target_envs: vec![Env::HOST_KEPT],
            extra: Vec::new(),
            grammar: Grammar {
                ops: Vec::new(),
                consts: Vec::new(),
                types: vec![Ty::F32],
            },
            max_size: 0,
            baselines: Vec::new(),
            assumptions: Vec::new(),
            known: None,
            hypotheses: Vec::new(),
            fact_vars: vec!["k".into()],
        };
        let target = p.parse("(fadd (fmul k b) 0.0:f32)");
        let inputs = seeds(&[Ty::F32, Ty::F32], 96, &mut Rng::new(1));
        let mut stats = Stats::default();
        let found = infer(
            z3,
            &p,
            &target,
            &inputs,
            24,
            &mut HashMap::new(),
            &mut stats,
        );
        let want = "(and (fcmp.olt (fabs k) 0x7f800000:f32) (fcmp.oge (fabs k) 0x3f800000:f32))";
        assert_eq!(
            found.first().map(|f| f.pre.as_str()),
            Some(want),
            "{found:?}"
        );
    }
}
