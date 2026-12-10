//! Static cost vectors and Pareto sets. Never a speed: the driver recompiles the DXIL, and
//! only its ISA (RGA) and the card's time (the lab) say what a form costs.
//!
//! The ISA counts are an estimate of what RDNA 2 code the driver makes of a tree, from
//! rules of thumb that are assumptions, each counted in `fused` where it removes an
//! instruction:
//!
//! - `fabs` and `fneg` under a float operation are source modifiers (free);
//! - a shift then an add or an or, an add then a shift, an and then an or, two adds, two
//!   ors, two xors, a xor then an add are one three-operand instruction (`v_lshl_add_u32`,
//!   `v_add_lshl_u32`, `v_lshl_or_b32`, `v_and_or_b32`, `v_add3_u32`, `v_or3_b32`,
//!   `v_xor3_b32`, `v_xad_u32`);
//! - `(x >> c) & mask` is `v_bfe_u32`; `b ^ ((a ^ b) & m)` is `v_bfi_b32`;
//! - a product of operands masked to 24 bits is `v_mul_u32_u24` (full rate, the masks
//!   dropped), and so is `umad` (`v_mad_u32_u24`); any other 32-bit product is
//!   `v_mul_lo_u32`, a quarter-rate instruction (`slow`);
//! - `fmad` is two instructions: the owner's driver does not fuse it (measured);
//! - lane booleans (`i1`) combine on the scalar unit (`salu`), as masks.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::expr::{Expr, Var};
use crate::op::Op;
use crate::ty::Ty;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cost {
    /// DXIL instructions: every operation, casts included.
    pub dxil: u32,
    /// Vector ALU instructions the driver is estimated to make.
    pub valu: u32,
    /// Scalar ALU instructions (lane masks).
    pub salu: u32,
    /// Quarter-rate or multi-instruction operations among them.
    pub slow: u32,
    /// The longest chain of estimated instructions.
    pub depth: u32,
    /// Registers to evaluate the tree (Sethi-Ullman): live temporaries.
    pub live: u32,
    /// `dx.op` intrinsics.
    pub special: u32,
    /// Instructions the estimate assumes the driver folds or fuses.
    pub fused: u32,
}

impl Cost {
    pub fn isa(&self) -> u32 {
        self.valu + self.salu
    }

    fn axes(&self) -> [u32; 6] {
        [
            self.valu, self.salu, self.slow, self.depth, self.live, self.dxil,
        ]
    }

    /// No worse on every axis and better on one.
    pub fn dominates(&self, other: &Cost) -> bool {
        let (a, b) = (self.axes(), other.axes());
        a.iter().zip(&b).all(|(x, y)| x <= y) && a != b
    }

    pub fn show(&self) -> String {
        format!(
            "isa {} (valu {}, salu {}, slow {}), depth {}, live {}, dxil {}, dx.op {}, fused {}",
            self.isa(),
            self.valu,
            self.salu,
            self.slow,
            self.depth,
            self.live,
            self.dxil,
            self.special,
            self.fused
        )
    }
}

/// The items no other dominates, cheapest estimated ISA first; equal vectors once.
pub fn pareto<T>(items: Vec<(Cost, T)>) -> Vec<(Cost, T)> {
    let costs: Vec<Cost> = items.iter().map(|(c, _)| *c).collect();
    let mut kept: Vec<(Cost, T)> = Vec::new();
    for (i, (c, t)) in items.into_iter().enumerate() {
        let beaten = costs.iter().any(|o| o.dominates(&c));
        let repeated = costs[..i].contains(&c);
        if !beaten && !repeated {
            kept.push((c, t));
        }
    }
    kept.sort_by_key(|(c, _)| (c.isa(), c.slow, c.dxil, c.depth, c.live));
    kept
}

/// How the parent consumes a node.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Plain,
    /// A float operation folds it as a source modifier.
    Modifier,
    /// The parent's instruction does this one's work too.
    Fused,
    /// An operand of a 24-bit product, which ignores the high byte.
    Mul24,
    /// The `(a ^ b) & m` of a bit insert.
    Bfi,
}

struct Node {
    cost: Cost,
    su: u32,
}

/// The cost vector of `e`, an equal subtree computed once (the driver shares it).
pub fn cost(e: &Expr, vars: &[Var]) -> Cost {
    let n = node(e, vars, Use::Plain);
    let mut c = Cost {
        live: n.su,
        ..n.cost
    };
    let mut counts: HashMap<&Expr, u32> = HashMap::new();
    count(e, &mut counts);
    for (sub, times) in counts {
        let once = node(sub, vars, Use::Plain).cost;
        let extra = times - 1;
        c.dxil -= extra * once.dxil;
        c.valu = c.valu.saturating_sub(extra * once.valu);
        c.salu = c.salu.saturating_sub(extra * once.salu);
        c.slow = c.slow.saturating_sub(extra * once.slow);
        c.special -= extra * once.special;
    }
    c
}

/// How often each operation subtree appears, counting only outermost repeats.
fn count<'a>(e: &'a Expr, counts: &mut HashMap<&'a Expr, u32>) {
    let Expr::App(_, _, args) = e else { return };
    let n = counts.entry(e).or_insert(0);
    *n += 1;
    if *n == 1 {
        args.iter().for_each(|a| count(a, counts));
    }
}

fn ty(e: &Expr, vars: &[Var]) -> Ty {
    e.ty(vars)
}

fn constant(e: &Expr) -> Option<u64> {
    match e {
        Expr::Const(_, x) => Some(*x),
        _ => None,
    }
}

fn is_op(e: &Expr, op: Op) -> bool {
    matches!(e, Expr::App(o, _, _) if *o == op)
}

/// The low 24 bits of a value, zero- or sign-extended: what a 24-bit product reads of its
/// operand anyway, so the driver drops it there.
fn truncation24(e: &Expr) -> bool {
    match e {
        Expr::App(Op::And, _, a) => a.iter().any(|x| constant(x) == Some(0xFF_FFFF)),
        Expr::App(Op::LShr | Op::AShr, _, a) => {
            constant(&a[1]) == Some(8)
                && matches!(&a[0], Expr::App(Op::Shl, _, s) if constant(&s[1]) == Some(8))
        }
        Expr::App(Op::Ubfe | Op::Ibfe, _, a) => {
            constant(&a[1]) == Some(0) && constant(&a[2]) == Some(24)
        }
        _ => false,
    }
}

/// A value of 24 bits at most: a 24-bit product takes it.
fn fits24(e: &Expr) -> bool {
    match e {
        Expr::Const(_, x) => *x < 1 << 24,
        Expr::App(Op::And, _, a) => a.iter().any(|x| constant(x).is_some_and(|m| m < 1 << 24)),
        Expr::App(Op::Ubfe, _, a) => constant(&a[2]).is_some_and(|w| (1..=24).contains(&(w & 31))),
        _ => truncation24(e),
    }
}

fn takes_modifiers(op: Op) -> bool {
    matches!(
        op,
        Op::FAdd | Op::FSub | Op::FMul | Op::Fma | Op::FMad | Op::FMin | Op::FMax | Op::FCmp(_)
    )
}

/// The operand of `e` its instruction absorbs, if a three-operand form or a field
/// instruction covers both.
fn absorbed(op: Op, t: Ty, args: &[Expr]) -> Option<usize> {
    if t != Ty::I32 {
        return None;
    }
    let find = |inner: &[Op]| args.iter().position(|a| inner.iter().any(|&o| is_op(a, o)));
    match op {
        Op::Add => find(&[Op::Shl, Op::Add, Op::Xor]),
        Op::Or => find(&[Op::Shl, Op::And, Op::Or]),
        Op::Xor => find(&[Op::Xor]),
        Op::Shl if constant(&args[1]).is_some() => find(&[Op::Add]).filter(|&k| k == 0),
        Op::LShr | Op::AShr if constant(&args[1]).is_some() => {
            matches!(&args[0], Expr::App(Op::Shl, _, s) if constant(&s[1]).is_some()).then_some(0)
        }
        Op::And => {
            let mask = args.iter().find_map(constant)?;
            let low = mask != 0 && (mask + 1) & mask == 0;
            args.iter().position(|a| {
                low && matches!(a, Expr::App(Op::LShr, _, s) if constant(&s[1]).is_some())
            })
        }
        _ => None,
    }
}

/// `b ^ ((a ^ b) & m)`: one `v_bfi_b32`.
fn bit_insert(op: Op, args: &[Expr]) -> bool {
    if op != Op::Xor {
        return false;
    }
    args.iter().any(
        |a| matches!(a, Expr::App(Op::And, _, inner) if inner.iter().any(|x| is_op(x, Op::Xor))),
    )
}

/// (valu, salu, slow) of one operation giving a `t`.
fn own(op: Op, t: Ty, arg0: Ty, args: &[Expr]) -> (u32, u32, u32) {
    let wide = arg0 == Ty::I64 || t == Ty::I64;
    match op {
        Op::Bitcast | Op::Trunc => (0, 0, 0),
        Op::And | Op::Or | Op::Xor | Op::Not if t == Ty::I1 => (0, 1, 0),
        Op::Select if t == Ty::I1 => (0, 1, 0),
        Op::Mul if wide => (4, 0, 1),
        Op::Mul | Op::UMad if args.iter().take(2).all(fits24) => (1, 0, 0),
        Op::Mul => (1, 0, 1),
        Op::UMad => (2, 0, 1),
        Op::FMad => (2, 0, 0),
        Op::Bfi if constant(&args[1]).is_some() && constant(&args[2]).is_some() => (1, 0, 0),
        Op::Bfi => (2, 0, 0),
        Op::UMin | Op::UMax | Op::SMin | Op::SMax if wide => (3, 0, 0),
        Op::Add
        | Op::Sub
        | Op::And
        | Op::Or
        | Op::Xor
        | Op::Not
        | Op::Select
        | Op::ZExt
        | Op::SExt
            if wide =>
        {
            (2, 0, 0)
        }
        _ => (1, 0, 0),
    }
}

fn node(e: &Expr, vars: &[Var], used: Use) -> Node {
    let Expr::App(op, t, args) = e else {
        let su = u32::from(matches!(e, Expr::Var(_)));
        return Node {
            cost: Cost::default(),
            su,
        };
    };
    let free = match used {
        Use::Fused | Use::Modifier | Use::Bfi => true,
        Use::Mul24 => truncation24(e),
        Use::Plain => false,
    };
    let fused_bfi = bit_insert(*op, args);
    let absorb = if fused_bfi {
        None
    } else {
        absorbed(*op, *t, args)
    };
    let mul24 = matches!(op, Op::Mul | Op::UMad) && args.iter().take(2).all(fits24);
    let child_use = |k: usize, a: &Expr| -> Use {
        if Some(k) == absorb {
            return Use::Fused;
        }
        if takes_modifiers(*op) && (is_op(a, Op::FAbs) || is_op(a, Op::FNeg)) {
            return Use::Modifier;
        }
        if fused_bfi && is_op(a, Op::And) {
            return Use::Bfi;
        }
        if used == Use::Bfi && is_op(a, Op::Xor) {
            return Use::Fused;
        }
        if mul24 && k < 2 {
            return Use::Mul24;
        }
        Use::Plain
    };
    let kids: Vec<Node> = args
        .iter()
        .enumerate()
        .map(|(k, a)| node(a, vars, child_use(k, a)))
        .collect();
    let (valu, salu, slow) = if free {
        (0, 0, 0)
    } else {
        own(*op, *t, ty(&args[0], vars), args)
    };
    let mut cost = Cost {
        dxil: 1,
        valu,
        salu,
        slow,
        special: u32::from(op.dx_op().is_some()),
        fused: u32::from(free),
        ..Cost::default()
    };
    let mut depth = 0;
    for k in &kids {
        cost.dxil += k.cost.dxil;
        cost.valu += k.cost.valu;
        cost.salu += k.cost.salu;
        cost.slow += k.cost.slow;
        cost.special += k.cost.special;
        cost.fused += k.cost.fused;
        depth = depth.max(k.cost.depth);
    }
    cost.depth = depth + u32::from(!free && valu + salu > 0);
    let mut sus: Vec<u32> = kids.iter().map(|k| k.su).collect();
    sus.sort_unstable_by(|a, b| b.cmp(a));
    let su = sus
        .iter()
        .enumerate()
        .map(|(i, s)| s + i as u32)
        .max()
        .unwrap_or(0)
        .max(1);
    Node { cost, su }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{parse, vars};

    fn of(text: &str, v: &str) -> Cost {
        let v = vars(v);
        cost(&parse(text, &v).unwrap(), &v)
    }

    #[test]
    fn the_legacy_guards_cost_what_the_driver_is_known_to_make() {
        let minabs = of(
            "(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))",
            "a:f32 b:f32",
        );
        assert_eq!(
            (minabs.dxil, minabs.valu, minabs.salu, minabs.fused),
            (6, 4, 0, 2)
        );
        let or = of(
            "(select (or (fcmp.oeq a 0.0:f32) (fcmp.oeq b 0.0:f32)) 0.0:f32 (fmul a b))",
            "a:f32 b:f32",
        );
        assert_eq!((or.dxil, or.valu, or.salu), (5, 4, 1));
        assert!(!minabs.dominates(&or) && !or.dominates(&minabs));
        let abs = of("(sub (xor x (ashr x 31:i32)) (ashr x 31:i32))", "x:i32");
        assert_eq!((abs.dxil, abs.valu), (3, 3));
    }

    #[test]
    fn three_operand_forms_and_24_bit_products_are_one_instruction() {
        let v = "x:i32 y:i32 z:i32";
        assert_eq!(of("(add (shl x 2:i32) y)", v).valu, 1);
        assert_eq!(of("(and (lshr x 8:i32) 255:i32)", v).valu, 1);
        let mul24 = of("(mul (and x 0x00ffffff:i32) (and y 0x00ffffff:i32))", v);
        assert_eq!((mul24.dxil, mul24.valu, mul24.slow), (3, 1, 0));
        let shifted = of(
            "(mul (lshr (shl x 8:i32) 8:i32) (lshr (shl y 8:i32) 8:i32))",
            v,
        );
        assert_eq!((shifted.dxil, shifted.valu, shifted.slow), (5, 1, 0));
        assert_eq!(of("(lshr (shl x 8:i32) 16:i32)", v).valu, 1);
        assert_eq!(of("(mul (ubfe x 8:i32 8:i32) y)", v).valu, 2);
        assert_eq!(of("(mul x y)", v).slow, 1);
        assert_eq!(of("(xor y (and (xor x y) z))", v).valu, 1);
        assert_eq!(
            of("(umad (and x 0x00ffffff:i32) (and y 0x00ffffff:i32) z)", v).valu,
            1
        );
    }

    #[test]
    fn the_pareto_set_keeps_what_no_other_beats() {
        let c = |valu, dxil| Cost {
            valu,
            dxil,
            ..Cost::default()
        };
        let front = pareto(vec![
            (c(4, 6), "minabs"),
            (c(5, 5), "or"),
            (c(5, 7), "worse"),
            (c(4, 6), "same"),
        ]);
        let names: Vec<&str> = front.iter().map(|(_, n)| *n).collect();
        assert_eq!(names, ["minabs", "or"]);
    }
}
