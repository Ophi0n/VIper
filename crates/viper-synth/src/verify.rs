//! Questions to the solver: is a target the specification for every input where the
//! precondition holds ([`verify`]), can the precondition hold at all ([`witness`]), what
//! does the encoding give of given numbers ([`evaluate`], for the tests).
//!
//! A claim is `pre and spec defined => target defined and target = spec`, a float result
//! compared as a float (every NaN one value, +0 not -0). It is asked in up to three stages,
//! as `vir/smt.rs` does: with float sums and products unknown functions (a proof so holds
//! of the operations), then with the variables among special values (a cheap
//! counterexample), then whole.

use std::time::Duration;

use crate::encode::{Enc, Model};
use crate::expr::{Expr, Var};
use crate::smt::{Answer, Query, Solver, Value};
use crate::ty::Ty;

/// The values every float claim is tried on first: `vir/rules.rs`'s `VALUES`.
pub const FLOATS: [u32; 20] = [
    0,
    0x8000_0000,
    0x3F80_0000,
    0xBF80_0000,
    0x4000_0000,
    0x3F00_0000,
    1,
    0x8000_0001,
    0x007F_FFFF,
    0x0080_0000,
    0x7F7F_FFFF,
    0xFF7F_FFFF,
    0x7F80_0000,
    0xFF80_0000,
    0x7FC0_0000,
    0x7F80_0001,
    0xFFC1_2345,
    0x7FFF_FFFF,
    0xFFFF_FFFF,
    0x0000_0020,
];

/// [`FLOATS`] in the order seeds take them: zeros, ones, an infinity and a NaN first, so
/// that the smallest grid of pairs already holds a zero against a NaN.
const SEED_ORDER: [usize; 20] = [
    0, 1, 2, 3, 12, 14, 13, 6, 7, 10, 9, 5, 4, 8, 11, 15, 16, 17, 18, 19,
];

/// Edge values of a type, plainest first: for integers zero, one, the extremes, the masks
/// around 24 and 31 bits.
pub fn special(ty: Ty) -> Vec<u64> {
    match ty {
        Ty::F32 => SEED_ORDER.iter().map(|&x| u64::from(FLOATS[x])).collect(),
        Ty::I1 => vec![0, 1],
        _ => {
            let m = ty.mask();
            let top = 1u64 << (ty.bits() - 1);
            let all = [
                0,
                1,
                m,
                top,
                top - 1,
                2,
                3,
                m - 1,
                31,
                32,
                0xFF,
                0x00FF_FFFF,
                0x0100_0000,
                16,
                24,
                8,
                7,
                33,
                0xFFFF,
                0x0080_0000,
                top + 1,
                0x5555_5555_5555_5555,
                0xAAAA_AAAA_AAAA_AAAA,
            ];
            let mut v: Vec<u64> = Vec::new();
            for x in all.map(|x| x & m) {
                if !v.contains(&x) {
                    v.push(x);
                }
            }
            v
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Proved,
    /// It fails for these inputs; `shown` has the inputs, both sides' values and the
    /// choices of the model that make it fail.
    Refuted {
        inputs: Vec<u64>,
        shown: Vec<(String, u64)>,
    },
    /// The solver did not decide (a time limit, an error): never a pass.
    Unknown(String),
}

impl Verdict {
    pub fn name(&self) -> &'static str {
        match self {
            Verdict::Proved => "proved",
            Verdict::Refuted { .. } => "refuted",
            Verdict::Unknown(_) => "unknown",
        }
    }
}

/// Whether `target` (in `target_model`) is `spec` (in `spec_model`) for every input of
/// `vars` where `pre` holds.
pub struct Claim<'a> {
    pub vars: &'a [Var],
    pub pre: Option<&'a Expr>,
    pub spec: &'a Expr,
    pub spec_model: Model,
    pub target: &'a Expr,
    pub target_model: Model,
}

fn names(vars: &[Var]) -> Vec<String> {
    vars.iter().map(|v| format!("v.{}", v.name)).collect()
}

fn declared(vars: &[Var]) -> Query {
    let mut q = Query::default();
    for (v, n) in vars.iter().zip(names(vars)) {
        q.declare(&n, &v.ty.sort());
        q.ask(&n);
    }
    q
}

fn tys(vars: &[Var]) -> Vec<Ty> {
    vars.iter().map(|v| v.ty).collect()
}

/// The precondition as a boolean term, `true` without one.
fn holds(q: &mut Query, model: Model, vars: &[Var], pre: Option<&Expr>) -> String {
    let Some(pre) = pre else { return "true".into() };
    let t = Enc::new(q, model).expr(pre, &names(vars), &tys(vars));
    format!("(and {} (= {} #b1))", t.def, t.v)
}

impl Claim<'_> {
    fn query(&self) -> (Query, String) {
        let mut q = declared(self.vars);
        let (n, t) = (names(self.vars), tys(self.vars));
        let pre = holds(&mut q, self.spec_model, self.vars, self.pre);
        let spec = Enc::new(&mut q, self.spec_model).expr(self.spec, &n, &t);
        let target = Enc::new(&mut q, self.target_model).expr(self.target, &n, &t);
        for (name, term) in [("spec", &spec.v), ("target", &target.v)] {
            q.line(&format!(
                "(define-fun {name} () {} {term})",
                self.spec.ty(self.vars).sort()
            ));
            q.ask(name);
        }
        let equal = match self.spec.ty(self.vars) {
            Ty::F32 => {
                "(or (= spec target) (and (fp.isNaN (f spec)) (fp.isNaN (f target))))".to_string()
            }
            _ => "(= spec target)".to_string(),
        };
        (
            q,
            format!("(=> (and {pre} {}) (and {} {equal}))", spec.def, target.def),
        )
    }

    fn floats(&self) -> bool {
        [self.spec, self.target]
            .iter()
            .any(|e| e.ops().iter().any(|op| op.is_float_arith()))
    }
}

fn refuted(vars: &[Var], values: Vec<(String, Value)>) -> Verdict {
    let n = names(vars);
    let inputs = n
        .iter()
        .map(|name| {
            values
                .iter()
                .find(|(k, _)| k == name)
                .map_or(0, |(_, v)| v.bits())
        })
        .collect();
    let shown = values
        .into_iter()
        .map(|(k, v)| (k.trim_start_matches("v.").to_string(), v.bits()))
        .collect();
    Verdict::Refuted { inputs, shown }
}

fn ask(z3: &Solver, name: &str, vars: &[Var], mut q: Query, claim: &str) -> (Verdict, Duration) {
    q.assert(&format!("(not {claim})"));
    let (answer, took) = z3.check(name, &q);
    let verdict = match answer {
        Answer::Unsat => Verdict::Proved,
        Answer::Sat(values) => refuted(vars, values),
        Answer::Unknown(why) => Verdict::Unknown(why),
    };
    (verdict, took)
}

/// Whether `claim` holds, in up to three stages; and the solver's time over all of them.
pub fn verify(z3: &Solver, name: &str, claim: &Claim) -> (Verdict, Duration) {
    let (q, c) = claim.query();
    let mut spent = Duration::ZERO;
    if claim.floats() {
        let (v, took) = ask(
            z3,
            &format!("{name} (arithmetic unknown)"),
            claim.vars,
            q.uninterpreted(),
            &c,
        );
        spent += took;
        if v == Verdict::Proved {
            return (v, spent);
        }
    }
    let mut narrowed = q.clone();
    for (v, n) in claim.vars.iter().zip(names(claim.vars)) {
        if v.ty == Ty::I1 {
            continue;
        }
        let any: Vec<String> = special(v.ty)
            .iter()
            .map(|&x| format!("(= {n} {})", crate::encode::lit(v.ty, x)))
            .collect();
        narrowed.assert(&format!("(or {})", any.join(" ")));
    }
    let (v, took) = ask(
        z3,
        &format!("{name} (special values)"),
        claim.vars,
        narrowed,
        &c,
    );
    spent += took;
    if matches!(v, Verdict::Refuted { .. }) {
        return (v, spent);
    }
    let (v, took) = ask(z3, name, claim.vars, q, &c);
    (v, spent + took)
}

/// Inputs where `pre` holds (under `model`), none of `avoid`; `Ok(None)` where none is.
pub fn witness(
    z3: &Solver,
    vars: &[Var],
    pre: Option<&Expr>,
    model: Model,
    avoid: &[Vec<u64>],
) -> Result<Option<Vec<u64>>, String> {
    let mut q = declared(vars);
    let held = holds(&mut q, model, vars, pre);
    q.assert(&held);
    let n = names(vars);
    for inputs in avoid {
        let same: Vec<String> = vars
            .iter()
            .zip(&n)
            .zip(inputs)
            .map(|((v, n), &x)| format!("(= {n} {})", crate::encode::lit(v.ty, x)))
            .collect();
        q.assert(&format!("(not (and {}))", same.join(" ")));
    }
    match z3.check("precondition", &q).0 {
        Answer::Sat(values) => Ok(Some(
            n.iter()
                .map(|name| {
                    values
                        .iter()
                        .find(|(k, _)| k == name)
                        .map_or(0, |(_, v)| v.bits())
                })
                .collect(),
        )),
        Answer::Unsat => Ok(None),
        Answer::Unknown(why) => Err(why),
    }
}

/// What the encoding of `e` gives of each input tuple: the encoding evaluated on numbers,
/// to be held against `eval.rs`. Poison reads as `None`.
pub fn evaluate(
    z3: &Solver,
    e: &Expr,
    vars: &[Var],
    model: Model,
    inputs: &[Vec<u64>],
) -> Result<Vec<Option<u64>>, String> {
    let mut q = Query::default();
    let t = tys(vars);
    for (i, row) in inputs.iter().enumerate() {
        let leaves: Vec<String> = row
            .iter()
            .zip(&t)
            .map(|(&x, &ty)| crate::encode::lit(ty, x))
            .collect();
        let term = Enc::new(&mut q, model).expr(e, &leaves, &t);
        q.line(&format!(
            "(define-fun r{i} () {} {})",
            e.ty(vars).sort(),
            term.v
        ));
        q.line(&format!("(define-fun d{i} () Bool {})", term.def));
        q.ask(&format!("r{i}"));
        q.ask(&format!("d{i}"));
    }
    let Answer::Sat(values) = z3.check("evaluate", &q).0 else {
        return Err("the encoding is not satisfiable".into());
    };
    Ok(values
        .chunks(2)
        .map(|pair| (pair[1].1 == Value::Bool(true)).then_some(pair[0].1.bits()))
        .collect())
}
