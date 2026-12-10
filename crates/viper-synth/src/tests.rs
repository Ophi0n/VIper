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

/// D3D11's `ubfe`/`ibfe` as their reference pages write them (DXIL.rst copies the text):
/// `shl`, `ushr` and `ishr` read the low five bits of their shift.
fn bfe_text(src0: u32, src1: u32, src2: u32, signed: bool) -> u32 {
    let shl = |x: u32, s: u32| x << (s & 31);
    let shr = |x: u32, s: u32| {
        if signed {
            ((x as i32) >> (s & 31)) as u32
        } else {
            x >> (s & 31)
        }
    };
    let (width, offset) = (src0 & 31, src1 & 31);
    if width == 0 {
        return 0;
    }
    if width + offset < 32 {
        return shr(shl(src2, 32 - (width + offset)), 32 - width);
    }
    shr(src2, offset)
}

/// D3D11's `bfi`: `bitmask = (((1 << width)-1) << offset) & 0xffffffff`,
/// `dest = ((src2 << offset) & bitmask) | (src3 & ~bitmask)`.
fn bfi_text(src0: u32, src1: u32, src2: u32, src3: u32) -> u32 {
    let (width, offset) = (u64::from(src0 & 31), u64::from(src1 & 31));
    let bitmask = (((1u64 << width) - 1) << offset) & 0xFFFF_FFFF;
    (((u64::from(src2) << offset) & bitmask) | (u64::from(src3) & !bitmask)) as u32
}

/// H1 in the engine: `ubfe`, `ibfe` and `bfi` evaluate as D3D11's text, operands in the
/// engine's order (value, offset, width[, base]).
#[test]
fn the_bit_field_operations_are_d3d11_s() {
    let vars = crate::expr::vars("x:i32 o:i32 w:i32 b:i32");
    let tys = [Ty::I32; 4];
    let ubfe = crate::expr::parse("(ubfe x o w)", &vars).unwrap();
    let ibfe = crate::expr::parse("(ibfe x o w)", &vars).unwrap();
    let bfi = crate::expr::parse("(bfi x o w b)", &vars).unwrap();
    let fields: Vec<u32> = (0..=40).chain([63, 64, 0x7FFF_FFFF, u32::MAX]).collect();
    let words = [0, 1, 0x8000_0000, u32::MAX, 0x1234_5678, 0x8765_4321];
    let at = |e: &Expr, row: [u32; 4]| eval(e, &row.map(u64::from), &Env::HOST_KEPT, &tys).bits as u32;
    for &w in &fields {
        for &o in &fields {
            for x in words {
                for b in [0, u32::MAX] {
                    let row = [x, o, w, b];
                    assert_eq!(at(&ubfe, row), bfe_text(w, o, x, false), "ubfe {row:x?}");
                    assert_eq!(at(&ibfe, row), bfe_text(w, o, x, true), "ibfe {row:x?}");
                    assert_eq!(at(&bfi, row), bfi_text(w, o, x, b), "bfi {row:x?}");
                }
            }
        }
    }
}
