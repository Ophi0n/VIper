//! The two statements of the semantics held against each other: every primitive, on every
//! instance of its types, evaluated by `eval.rs` and by z3 over `encode.rs`, on special and
//! random operands, under the environments that change floats.

use crate::encode::Model;
use crate::eval::{Env, Val, eval};
use crate::expr::{Expr, Var};
use crate::inputs::{Rng, seeds};
use crate::op::{self, Op};
use crate::smt::solver;
use crate::ty::{ALL, Ty};
use crate::verify::evaluate;

const ENVS: [Env; 5] = [
    Env::CONSOLE_KEPT,
    Env::CONSOLE_TITLE,
    Env {
        fused: true,
        zero_first: false,
        ..Env::CONSOLE_KEPT
    },
    Env {
        test_flush: true,
        zero_test_before_flush: true,
        ..Env::CONSOLE_KEPT
    },
    Env {
        flush: true,
        fused: true,
        ..Env::CONSOLE_KEPT
    },
];

fn operation(op: Op, args: &[Ty], ret: Ty) -> (Expr, Vec<Var>) {
    let vars: Vec<Var> = args
        .iter()
        .enumerate()
        .map(|(k, &t)| Var::new(&format!("x{k}"), t))
        .collect();
    (
        Expr::App(op, ret, (0..args.len()).map(Expr::Var).collect()),
        vars,
    )
}

#[test]
fn the_evaluator_and_the_encoding_agree_on_every_primitive() {
    let Some(z3) = solver("tests::the_evaluator_and_the_encoding_agree_on_every_primitive") else {
        return;
    };
    let mut rng = Rng::new(0x5EED);
    let mut checked = 0;
    for op in op::all() {
        for (args, ret) in op.instances(&ALL) {
            let (e, vars) = operation(op, &args, ret);
            let floats = args.contains(&Ty::F32) || ret == Ty::F32;
            let envs: &[Env] = if floats { &ENVS } else { &ENVS[..1] };
            let rows = seeds(&args, if floats { 120 } else { 60 }, &mut rng);
            for env in envs {
                let model = Model::exact(env, false);
                let by_z3 = evaluate(z3, &e, &vars, model, &rows)
                    .unwrap_or_else(|why| panic!("{op} {args:?}: {why}"));
                for (row, got) in rows.iter().zip(by_z3) {
                    let want = eval(&e, row, env, &args);
                    let want = (!want.poison).then_some(want.bits);
                    assert_eq!(
                        got,
                        want,
                        "{} of {row:x?} under {}",
                        e.show(&vars),
                        env.name()
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 20_000, "{checked}");
}

#[test]
fn a_poison_operand_spares_only_the_select_arm_not_taken() {
    let Some(z3) = solver("tests::a_poison_operand_spares_only_the_select_arm_not_taken") else {
        return;
    };
    let vars = crate::expr::vars("c:i1 x:i32");
    let e = crate::expr::parse("(select c x (shl x 40:i32))", &vars).unwrap();
    let rows = vec![vec![1, 5], vec![0, 5]];
    let got = evaluate(z3, &e, &vars, Model::exact(&Env::HOST_KEPT, false), &rows).unwrap();
    assert_eq!(got, vec![Some(5), None]);
    assert_eq!(
        eval(&e, &rows[1], &Env::HOST_KEPT, &[Ty::I1, Ty::I32]),
        Val::POISON
    );
}
