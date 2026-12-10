//! `viper-synth`'s semantics held against `larp-shader/vir`, mounted here as it is (spec,
//! table, interpreter, its SMT encodings of the console and of the host, its rules), with
//! two stand-ins: the decoder types it names come from `larp_shader`, and `harness` (the
//! test bench, which needs the translator's private modules) gives only the random step
//! `rules.rs` uses.
//!
//! - the console primitives: `eval.rs` against `vir/interp.rs` on special and random
//!   operands, and against `vir/smt_expr.rs` under the title's MODE through z3;
//! - the host primitives (`fadd`, `fsub`, `fmul`, `fmad`, `fcmp`, `fmin`, `fmax`, `fabs`):
//!   `eval.rs` against `vir/smt_fp.rs` `Host` under fixed profiles, through z3 (X0);
//! - the 22 rules of `vir/rules.rs`, adapted to this language and decided by
//!   `verify.rs`: the verdicts `preuves-smt.md` reports (10 proved, 12 refuted).

mod gfx10 {
    pub use larp_shader::gfx10::*;
}

mod ir {
    pub use larp_shader::ir::*;
}

#[rustfmt::skip]
#[path = "../../larp-shader/vir"]
#[allow(dead_code, unused_imports, clippy::all)]
mod vir {
    pub mod interp;
    pub mod rules;
    pub mod smt;
    pub mod smt_expr;
    pub mod smt_fp;
    pub mod spec;
    pub mod table;
    pub mod types;

    pub mod harness {
        /// `vir/harness.rs`'s xorshift32 step, the only item `rules.rs` takes from it.
        pub fn next(seed: &mut u32) -> u32 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 17;
            *seed ^= *seed << 5;
            *seed
        }
    }
}

use viper_synth::encode::Model;
use viper_synth::eval::{Env, eval, same};
use viper_synth::expr::{Expr, Var};
use viper_synth::inputs::{Rng, seeds};
use viper_synth::op::{FPred, IPred, Op};
use viper_synth::ty::Ty;
use viper_synth::verify::{Claim, Verdict, verify};
use vir::spec::{Bin, Cond, Expr as V, Num, Tri, Un};

/// The type each operand of a `vir` expression is used as: f32 under a float operation.
fn operand_types(e: &V, n: usize) -> Vec<Ty> {
    let mut tys = vec![Ty::I32; n];
    let mut mark = |x: &V, t: Ty| {
        if let V::Src(k) = x {
            tys[*k] = t;
        }
    };
    e.walk(&mut |node| match node {
        V::Un(Un::FAbs, a) => mark(a, Ty::F32),
        V::Bin(
            Bin::FAdd | Bin::FSub | Bin::FMul | Bin::LegacyMul | Bin::FMin | Bin::FMax,
            a,
            b,
        )
        | V::Cmp(_, Num::F32, a, b) => {
            mark(a, Ty::F32);
            mark(b, Ty::F32);
        }
        V::Tri(Tri::Fma, a, b, c) => [a, b, c].into_iter().for_each(|x| mark(x, Ty::F32)),
        _ => {}
    });
    tys
}

fn fpred(c: Cond) -> FPred {
    match c {
        Cond::Lt => FPred::Olt,
        Cond::Eq => FPred::Oeq,
        Cond::Le => FPred::Ole,
        Cond::Gt => FPred::Ogt,
        Cond::Lg => FPred::One,
        Cond::Ge => FPred::Oge,
        Cond::O => FPred::Ord,
        Cond::U => FPred::Uno,
        Cond::Nge => FPred::Ult,
        Cond::Nlg => FPred::Ueq,
        Cond::Ngt => FPred::Ule,
        Cond::Nle => FPred::Ugt,
        Cond::Neq => FPred::Une,
        Cond::Nlt => FPred::Uge,
    }
}

fn ipred(c: Cond, signed: bool) -> Option<IPred> {
    Some(match (c, signed) {
        (Cond::Lt, true) => IPred::Slt,
        (Cond::Lt, false) => IPred::Ult,
        (Cond::Le, true) => IPred::Sle,
        (Cond::Le, false) => IPred::Ule,
        (Cond::Gt, true) => IPred::Sgt,
        (Cond::Gt, false) => IPred::Ugt,
        (Cond::Ge, true) => IPred::Sge,
        (Cond::Ge, false) => IPred::Uge,
        (Cond::Eq, _) => IPred::Eq,
        (Cond::Lg, _) => IPred::Ne,
        _ => return None,
    })
}

fn app(op: Op, ret: Ty, args: Vec<Expr>) -> Expr {
    Expr::App(op, ret, args)
}

/// A `vir` expression in this language, where it has a counterpart; `want` is the type
/// its context reads it as.
fn adapt(e: &V, tys: &[Ty], want: Ty) -> Option<Expr> {
    let f = |x: &V| adapt(x, tys, Ty::F32);
    let w = |x: &V| adapt(x, tys, Ty::I32);
    Some(match e {
        V::Src(k) => Expr::Var(*k),
        V::Imm(x) => Expr::Const(want, u64::from(*x) & want.mask()),
        V::Un(Un::FAbs, a) => app(Op::FAbs, Ty::F32, vec![f(a)?]),
        V::Un(Un::Low, a) => app(Op::And, Ty::I32, vec![w(a)?, Expr::Const(Ty::I32, 0xFFFF)]),
        V::Un(..) => return None,
        V::Bin(op, a, b) if matches!(op, Bin::Or | Bin::And | Bin::Xor) && want == Ty::I1 => {
            let op = match op {
                Bin::Or => Op::Or,
                Bin::And => Op::And,
                _ => Op::Xor,
            };
            app(
                op,
                Ty::I1,
                vec![adapt(a, tys, Ty::I1)?, adapt(b, tys, Ty::I1)?],
            )
        }
        V::Bin(op, a, b) => {
            let float = |op| Some(app(op, Ty::F32, vec![f(a)?, f(b)?]));
            let int = |op| Some(app(op, Ty::I32, vec![w(a)?, w(b)?]));
            return match op {
                Bin::Add => int(Op::Add),
                Bin::Sub => int(Op::Sub),
                Bin::Mul => int(Op::Mul),
                Bin::And => int(Op::And),
                Bin::Or => int(Op::Or),
                Bin::Xor => int(Op::Xor),
                Bin::AndNot => Some(app(
                    Op::And,
                    Ty::I32,
                    vec![w(a)?, app(Op::Not, Ty::I32, vec![w(b)?])],
                )),
                Bin::Shl => int(Op::CShl),
                Bin::Shr => int(Op::CLShr),
                Bin::Sar => int(Op::CAShr),
                Bin::MinI => int(Op::SMin),
                Bin::MaxI => int(Op::SMax),
                Bin::MinU => int(Op::UMin),
                Bin::MaxU => int(Op::UMax),
                Bin::FAdd => float(Op::FAdd),
                Bin::FSub => float(Op::FSub),
                Bin::FMul => float(Op::FMul),
                Bin::LegacyMul => float(Op::LegacyMul),
                Bin::FMin => float(Op::CFMin),
                Bin::FMax => float(Op::CFMax),
                Bin::WithLow | Bin::MulHiU | Bin::MulHiI | Bin::Omod => None,
            };
        }
        V::Tri(Tri::Fma, a, b, c) => app(Op::Fma, Ty::F32, vec![f(a)?, f(b)?, f(c)?]),
        V::Tri(op, a, b, c) => app(
            if *op == Tri::BfeU {
                Op::CBfeU
            } else {
                Op::CBfeI
            },
            Ty::I32,
            vec![w(a)?, w(b)?, w(c)?],
        ),
        V::Cmp(c, Num::F32, a, b) => app(Op::FCmp(fpred(*c)), Ty::I1, vec![f(a)?, f(b)?]),
        V::Cmp(c, num, a, b) => app(
            Op::ICmp(ipred(*c, *num == Num::I32)?),
            Ty::I1,
            vec![w(a)?, w(b)?],
        ),
        V::Select(c, t, e) => {
            let c = adapt(c, tys, Ty::I1)?;
            let (t, e) = (adapt(t, tys, want)?, adapt(e, tys, want)?);
            let ty = match &t {
                Expr::Var(k) => tys[*k],
                Expr::Const(t, _) | Expr::App(_, t, _) => *t,
            };
            app(Op::Select, ty, vec![c, t, e])
        }
        _ => return None,
    })
}

fn vars(tys: &[Ty]) -> Vec<Var> {
    tys.iter()
        .enumerate()
        .map(|(k, &t)| Var::new(&format!("s{k}"), t))
        .collect()
}

fn s(k: usize) -> Box<V> {
    Box::new(V::Src(k))
}

/// Every console primitive over operands `s0`, `s1`, `s2` that has a counterpart here.
fn primitives() -> Vec<V> {
    let bins = [
        Bin::Add,
        Bin::Sub,
        Bin::Mul,
        Bin::And,
        Bin::Or,
        Bin::Xor,
        Bin::AndNot,
        Bin::Shl,
        Bin::Shr,
        Bin::Sar,
        Bin::MinI,
        Bin::MaxI,
        Bin::MinU,
        Bin::MaxU,
        Bin::FAdd,
        Bin::FSub,
        Bin::FMul,
        Bin::LegacyMul,
        Bin::FMin,
        Bin::FMax,
    ];
    let conds = [
        Cond::Lt,
        Cond::Eq,
        Cond::Le,
        Cond::Gt,
        Cond::Lg,
        Cond::Ge,
        Cond::O,
        Cond::U,
        Cond::Nge,
        Cond::Nlg,
        Cond::Ngt,
        Cond::Nle,
        Cond::Neq,
        Cond::Nlt,
    ];
    let mut out: Vec<V> = vec![V::Un(Un::FAbs, s(0)), V::Un(Un::Low, s(0))];
    out.extend(bins.map(|op| V::Bin(op, s(0), s(1))));
    out.extend([Tri::Fma, Tri::BfeU, Tri::BfeI].map(|op| V::Tri(op, s(0), s(1), s(2))));
    out.extend(conds.map(|c| V::Cmp(c, Num::F32, s(0), s(1))));
    for num in [Num::I32, Num::U32] {
        out.extend(
            [Cond::Lt, Cond::Eq, Cond::Le, Cond::Gt, Cond::Lg, Cond::Ge]
                .map(|c| V::Cmp(c, num, s(0), s(1))),
        );
    }
    out
}

fn arity(e: &V) -> usize {
    let mut n = 0;
    e.walk(&mut |x| {
        if let V::Src(k) = x {
            n = n.max(k + 1);
        }
    });
    n
}

#[test]
fn console_primitives_are_vir_interpreter_s() {
    let mut rng = Rng::new(0xC0);
    for p in primitives() {
        let n = arity(&p);
        let tys = operand_types(&p, n);
        let mine = adapt(&p, &tys, Ty::I32).unwrap_or_else(|| panic!("{p:?} has no counterpart"));
        for row in seeds(&tys, 600, &mut rng) {
            let words: Vec<u32> = row.iter().map(|&x| x as u32).collect();
            let want = u64::from(vir::interp::pure(&p, &words));
            let got = eval(&mine, &row, &Env::CONSOLE_KEPT, &tys);
            assert!(
                !got.poison && got.bits == want,
                "{} of {words:x?}: vir {want:#x}, here {:#x}",
                mine.show(&vars(&tys)),
                got.bits
            );
        }
    }
}

/// The semantics the export reads a rule's source as (`export::CONSOLE`) is the table's entry
/// of each instruction it names, operand for operand.
#[test]
fn the_instructions_of_the_export_are_vir_table_s() {
    let mut rng = Rng::new(0xE7);
    for c in viper_synth::export::CONSOLE {
        let v = viper_synth::expr::vars(c.vars);
        let spec = viper_synth::expr::parse(c.spec, &v).expect("a semantics that reads");
        let tys: Vec<Ty> = v.iter().map(|x| x.ty).collect();
        for opcode in c.opcodes {
            let entry = vir::table::entry(opcode).unwrap_or_else(|| panic!("no entry {opcode}"));
            assert_eq!(entry.roles.len(), v.len(), "{opcode}");
            let value = match &entry.writes[0].value {
                V::Masked(lanes) => lanes.as_ref(),
                other => other,
            };
            for row in seeds(&tys, 2000, &mut rng) {
                let words: Vec<u32> = row.iter().map(|&x| x as u32).collect();
                let want = u64::from(vir::interp::pure(value, &words));
                let got = eval(&spec, &row, &Env::CONSOLE_KEPT, &tys);
                assert!(!got.poison && got.bits == want, "{opcode} of {words:x?}: vir {want:#x}, the export {:#x}", got.bits);
            }
        }
    }
}

#[test]
fn console_primitives_are_vir_encoding_s_under_the_title_s_mode() {
    let Some(z3) =
        vir::smt::solver("vir::console_primitives_are_vir_encoding_s_under_the_title_s_mode")
    else {
        return;
    };
    let mut rng = Rng::new(0xC1);
    let before = vir::smt_expr::Mode {
        zero_test: vir::smt_expr::ZeroTest::BeforeFlush,
        ..vir::smt_expr::Mode::TITLE
    };
    let modes = [
        (vir::smt_expr::Mode::TITLE, Env::CONSOLE_TITLE),
        (
            before,
            Env {
                zero_test_before_flush: true,
                ..Env::CONSOLE_TITLE
            },
        ),
    ];
    for p in primitives() {
        let n = arity(&p);
        let tys = operand_types(&p, n);
        if !tys.contains(&Ty::F32) {
            continue;
        }
        let mine = adapt(&p, &tys, Ty::I32).expect("a counterpart");
        let rows = seeds(&tys, 150, &mut rng);
        let words: Vec<Vec<u32>> = rows
            .iter()
            .map(|r| r.iter().map(|&x| x as u32).collect())
            .collect();
        for (mode, env) in modes {
            let theirs =
                vir::smt_expr::evaluate(z3, "primitive", &p, mode, &words).expect("vir evaluates");
            for ((row, want), w) in rows.iter().zip(theirs).zip(&words) {
                let got = eval(&mine, row, &env, &tys);
                assert!(
                    !got.poison && got.bits == u64::from(want),
                    "{} of {w:x?} under {}: vir {want:#x}, here {:#x}",
                    mine.show(&vars(&tys)),
                    env.name(),
                    got.bits
                );
            }
        }
    }
}

/// LLVM's `fcmp` predicate as `smt_fp::Host::cmp` takes it: bit 0 equal, 1 greater,
/// 2 less, 3 unordered.
fn llvm_pred(p: FPred) -> u8 {
    let (lt, eq, gt, uno) = p.holds();
    u8::from(eq) | u8::from(gt) << 1 | u8::from(lt) << 2 | u8::from(uno) << 3
}

#[test]
fn host_primitives_are_vir_host_model_s() {
    use vir::smt_fp::{Denormals, FastMath, Fusion, Host, Profile};
    let Some(z3) = vir::smt::solver("vir::host_primitives_are_vir_host_model_s") else {
        return;
    };
    let mut rng = Rng::new(0xC2);
    let profiles = [
        (Profile::fixed(Denormals::Preserve), Env::HOST_KEPT),
        (Profile::fixed(Denormals::Flush), Env::HOST_FLUSHED),
        (
            Profile {
                denormals: Denormals::Preserve,
                fmad: Fusion::Fused,
                fast: FastMath::Plain,
                strict: false,
            },
            Env {
                fused: true,
                ..Env::HOST_KEPT
            },
        ),
        (
            Profile {
                denormals: Denormals::Flush,
                fmad: Fusion::Fused,
                fast: FastMath::Plain,
                strict: false,
            },
            Env {
                fused: true,
                ..Env::HOST_FLUSHED
            },
        ),
    ];
    let mut ops: Vec<Op> = vec![
        Op::FAdd,
        Op::FSub,
        Op::FMul,
        Op::FMad,
        Op::FMin,
        Op::FMax,
        Op::FAbs,
    ];
    ops.extend(
        [
            FPred::Oeq,
            FPred::One,
            FPred::Olt,
            FPred::Ole,
            FPred::Ogt,
            FPred::Oge,
            FPred::Ord,
            FPred::Uno,
            FPred::Ueq,
            FPred::Une,
            FPred::Ult,
            FPred::Ule,
            FPred::Ugt,
            FPred::Uge,
        ]
        .map(Op::FCmp),
    );
    let mut compared = 0;
    for op in ops {
        let n = op.arity();
        let tys = vec![Ty::F32; n];
        let ret = if matches!(op, Op::FCmp(_)) {
            Ty::I1
        } else {
            Ty::F32
        };
        let mine = app(op, ret, (0..n).map(Expr::Var).collect());
        let rows = seeds(&tys, 120, &mut rng);
        for (profile, env) in profiles {
            let mut q = vir::smt::Query::new();
            for (i, row) in rows.iter().enumerate() {
                let x: Vec<String> = row
                    .iter()
                    .map(|&v| format!("(f {})", vir::smt::hex(v as u32)))
                    .collect();
                let mut h = Host::new(&mut q, profile);
                let r = match op {
                    Op::FAdd => h.arith("fp.add", &[&x[0], &x[1]], 0),
                    Op::FSub => h.arith("fp.sub", &[&x[0], &x[1]], 0),
                    Op::FMul => h.arith("fp.mul", &[&x[0], &x[1]], 0),
                    Op::FMad => h.fmad(&x[0], &x[1], &x[2]),
                    Op::FMin | Op::FMax => h.min_max(&x[0], &x[1], op == Op::FMax),
                    Op::FAbs => h.abs(&x[0]),
                    Op::FCmp(p) => format!("(ite {} #b1 #b0)", h.cmp(llvm_pred(p), &x[0], &x[1])),
                    _ => unreachable!(),
                };
                let choices = h.choices.clone();
                for c in choices {
                    q.assert(&format!("(= {c} true)"));
                }
                let sort = if ret == Ty::I1 {
                    "(_ BitVec 1)"
                } else {
                    "Float32"
                };
                q.define(&format!("r{i}"), sort, &r);
                q.ask(&format!("r{i}"));
            }
            let vir::smt::Answer::Sat(values) = z3.check("host", &q).0 else {
                panic!("{op}: vir's host does not evaluate")
            };
            let values: Vec<u64> = values
                .iter()
                .filter(|(k, _)| k.starts_with('r'))
                .map(|(_, v)| match *v {
                    vir::smt::Value::Float(x) => u64::from(x),
                    vir::smt::Value::Bits(x, _) => x,
                    vir::smt::Value::Bool(b) => u64::from(b),
                })
                .collect();
            assert_eq!(values.len(), rows.len());
            for (row, want) in rows.iter().zip(values) {
                let got = eval(&mine, row, &env, &tys);
                let want = viper_synth::eval::Val::of(want);
                assert!(
                    same(ret, want, got),
                    "{op} of {row:x?} under {}: vir {:#x}, here {:#x}",
                    env.name(),
                    want.bits,
                    got.bits
                );
                compared += 1;
            }
        }
    }
    assert!(compared > 8_000, "{compared}");
}

/// A `rules.rs` fact over operand `s{k}` as a precondition here.
fn fact(f: &vir::rules::Fact) -> String {
    use vir::rules::Fact;
    let x = |k: &usize| format!("s{k}");
    match f {
        Fact::FiniteNonZero(k) => format!(
            "(and (fcmp.olt (fabs {0}) 0x7f800000:f32) (fcmp.one {0} 0.0:f32))",
            x(k)
        ),
        Fact::NeverTiny(k) => format!("(fcmp.uge (fabs {0}) 0x00800000:f32)", x(k)),
        Fact::Clean(k) => format!(
            "(or (fcmp.uno {0} {0}) (icmp.sge (bitcast:i32 {0}) 0:i32))",
            x(k)
        ),
        Fact::Finite(k) => format!("(fcmp.olt (fabs {0}) 0x7f800000:f32)", x(k)),
    }
}

#[test]
fn the_rules_of_vir_get_the_verdicts_vir_gives_them() {
    let Some(_) = vir::smt::solver("vir::the_rules_of_vir_get_the_verdicts_vir_gives_them") else {
        return;
    };
    let z3 = viper_synth::smt::Solver::find().expect("the same z3");
    let console = Model::exact(&Env::CONSOLE_KEPT, false);
    let (mut proved, mut refuted) = (0, 0);
    for (rule, holds) in vir::rules::rules() {
        let tys = operand_types(
            &V::Select(
                Box::new(rule.lhs.clone()),
                Box::new(rule.lhs.clone()),
                Box::new(rule.rhs.clone()),
            ),
            rule.operands,
        );
        let v = vars(&tys);
        let want = if matches!(rule.lhs, V::Cmp(..)) {
            Ty::I1
        } else {
            Ty::I32
        };
        let (lhs, rhs) = (
            adapt(&rule.lhs, &tys, want).expect("lhs"),
            adapt(&rule.rhs, &tys, want).expect("rhs"),
        );
        let facts: Vec<String> = rule.facts.iter().map(fact).collect();
        let pre = (!facts.is_empty())
            .then(|| viper_synth::expr::parse(&nest_and(&facts), &v).expect("facts"));
        let claim = Claim {
            vars: &v,
            pre: pre.as_ref(),
            spec: &lhs,
            spec_model: console,
            target: &rhs,
            target_model: console,
        };
        let (verdict, _) = verify(z3, rule.name, &claim);
        match (&verdict, holds) {
            (Verdict::Proved, true) => proved += 1,
            (Verdict::Refuted { .. }, false) => refuted += 1,
            _ => panic!(
                "{}: {verdict:?}, vir says {}",
                rule.name,
                if holds { "proved" } else { "refuted" }
            ),
        }
    }
    assert_eq!((proved, refuted), (10, 12));
}

/// `a`, `b`, `c` as `(and a (and b c))`.
fn nest_and(parts: &[String]) -> String {
    match parts {
        [one] => one.clone(),
        [first, rest @ ..] => format!("(and {first} {})", nest_and(rest)),
        [] => "1:i1".into(),
    }
}
