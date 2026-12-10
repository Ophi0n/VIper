//! Expressions: trees of [`Op`] over variables and constants, written as S-expressions.
//!
//! `(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))`: an
//! operation and its operands; a constant carries its type (`31:i32`, `0x00ffffff:i32`,
//! `-0.0:f32`, `0x7fc00000:f32`); a cast names the type it gives (`zext:i32`,
//! `bitcast:f32`). The text is the normal form: the same tree prints the same way, which
//! rule ids hash.

use serde::{Deserialize, Serialize};

use crate::op::Op;
use crate::ty::{ALL, Ty};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Expr {
    Var(usize),
    Const(Ty, u64),
    /// An operation, the type it gives, its operands.
    App(Op, Ty, Vec<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Var {
    pub name: String,
    pub ty: Ty,
}

impl Var {
    pub fn new(name: &str, ty: Ty) -> Var {
        Var {
            name: name.to_string(),
            ty,
        }
    }
}

/// `"a:f32 b:f32"` as variables.
pub fn vars(text: &str) -> Vec<Var> {
    text.split_whitespace()
        .map(|v| {
            let (name, ty) = v
                .split_once(':')
                .unwrap_or_else(|| panic!("{v}: not name:type"));
            Var::new(
                name,
                Ty::parse(ty).unwrap_or_else(|| panic!("{v}: no type {ty}")),
            )
        })
        .collect()
}

impl Expr {
    pub fn ty(&self, vars: &[Var]) -> Ty {
        match self {
            Expr::Var(k) => vars[*k].ty,
            Expr::Const(t, _) | Expr::App(_, t, _) => *t,
        }
    }

    /// Operations in the tree.
    pub fn size(&self) -> usize {
        match self {
            Expr::App(_, _, args) => 1 + args.iter().map(Expr::size).sum::<usize>(),
            _ => 0,
        }
    }

    /// Operations once each: the instructions of the tree with equal subtrees shared.
    pub fn dag_size(&self) -> usize {
        let mut seen = std::collections::HashSet::new();
        self.walk(&mut |e| {
            if matches!(e, Expr::App(..)) {
                seen.insert(e.clone());
            }
        });
        seen.len()
    }

    pub fn walk(&self, f: &mut dyn FnMut(&Expr)) {
        f(self);
        if let Expr::App(_, _, args) = self {
            args.iter().for_each(|a| a.walk(f));
        }
    }

    pub fn ops(&self) -> Vec<Op> {
        let mut ops = Vec::new();
        self.walk(&mut |e| {
            if let Expr::App(op, _, _) = e {
                ops.push(*op);
            }
        });
        ops
    }

    pub fn is_const(&self) -> bool {
        matches!(self, Expr::Const(..))
    }

    pub fn show(&self, vars: &[Var]) -> String {
        match self {
            Expr::Var(k) => vars[*k].name.clone(),
            Expr::Const(t, x) => constant(*t, *x),
            Expr::App(op, t, args) => {
                let head = if op.casts() {
                    format!("{op}:{t}")
                } else {
                    op.name()
                };
                let args: Vec<String> = args.iter().map(|a| a.show(vars)).collect();
                format!("({head} {})", args.join(" "))
            }
        }
    }
}

/// A constant as the text writes it.
pub fn constant(t: Ty, x: u64) -> String {
    match t {
        Ty::F32 => float(x as u32),
        _ if x < 4096 => format!("{x}:{t}"),
        _ => format!("{x:#0w$x}:{t}", w = 2 + t.bits().div_ceil(4) as usize),
    }
}

/// A float by its decimal value where that reads back to the same bits, else its bits.
fn float(bits: u32) -> String {
    let x = f32::from_bits(bits);
    let shown = format!("{x:?}");
    let back = shown.parse::<f32>().ok().map(f32::to_bits);
    if x.is_finite() && back == Some(bits) {
        format!("{shown}:f32")
    } else {
        format!("{bits:#010x}:f32")
    }
}

/// Reads `text` over `vars`, checking every operation's types.
pub fn parse(text: &str, vars: &[Var]) -> Result<Expr, String> {
    let tokens = tokens(text);
    let mut at = 0;
    let e = node(&tokens, &mut at, vars)?;
    if at != tokens.len() {
        return Err(format!("{text}: text after the expression"));
    }
    Ok(e)
}

fn tokens(text: &str) -> Vec<String> {
    text.replace('(', " ( ")
        .replace(')', " ) ")
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

fn node(tokens: &[String], at: &mut usize, vars: &[Var]) -> Result<Expr, String> {
    let t = tokens.get(*at).ok_or("an expression ends early")?.clone();
    *at += 1;
    if t != "(" {
        return leaf(&t, vars);
    }
    let head = tokens.get(*at).ok_or("an empty list")?.clone();
    *at += 1;
    let (name, cast) = match head.split_once(':') {
        Some((n, ty)) => (
            n.to_string(),
            Some(Ty::parse(ty).ok_or_else(|| format!("{head}: no type {ty}"))?),
        ),
        None => (head.clone(), None),
    };
    let op = Op::parse(&name).ok_or_else(|| format!("{name}: no such operation"))?;
    let mut args = Vec::new();
    while tokens.get(*at).is_some_and(|t| t != ")") {
        args.push(node(tokens, at, vars)?);
    }
    *at += 1;
    let tys: Vec<Ty> = args.iter().map(|a| a.ty(vars)).collect();
    let ret = match cast {
        Some(t) if op.types(&tys, t) => t,
        Some(t) => return Err(format!("{name} of {tys:?} does not give {t}")),
        None => result(op, &tys).ok_or_else(|| format!("{name} does not apply to {tys:?}"))?,
    };
    Ok(Expr::App(op, ret, args))
}

/// The type `op` gives of operands `tys`, where only one is possible.
pub fn result(op: Op, tys: &[Ty]) -> Option<Ty> {
    let fits: Vec<Ty> = op
        .instances(&ALL)
        .into_iter()
        .filter(|(a, _)| a == tys)
        .map(|(_, r)| r)
        .collect();
    (fits.len() == 1).then(|| fits[0])
}

fn leaf(t: &str, vars: &[Var]) -> Result<Expr, String> {
    if let Some(k) = vars.iter().position(|v| v.name == t) {
        return Ok(Expr::Var(k));
    }
    let (value, ty) = t
        .rsplit_once(':')
        .ok_or_else(|| format!("{t}: neither a variable nor a typed constant"))?;
    let ty = Ty::parse(ty).ok_or_else(|| format!("{t}: no type"))?;
    let bits = match ty {
        Ty::F32 => float_bits(value),
        _ => int_bits(value).map(|x| x & ty.mask()),
    };
    bits.map(|x| Expr::Const(ty, x))
        .ok_or_else(|| format!("{t}: not a constant"))
}

fn int_bits(s: &str) -> Option<u64> {
    if let Some(hex) = s.strip_prefix("0x") {
        return u64::from_str_radix(hex, 16).ok();
    }
    if let Some(neg) = s.strip_prefix('-') {
        return neg.parse::<u64>().ok().map(|x| x.wrapping_neg());
    }
    s.parse().ok()
}

fn float_bits(s: &str) -> Option<u64> {
    if let Some(hex) = s.strip_prefix("0x") {
        return u32::from_str_radix(hex, 16).ok().map(u64::from);
    }
    s.parse::<f32>().ok().map(|x| u64::from(x.to_bits()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_reads_back_to_itself() {
        let v = vars("a:f32 b:f32 x:i32 c:i1");
        for text in [
            "(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))",
            "(and x (sub x 1:i32))",
            "(select c 0xffffffff:i32 (zext:i32 c))",
            "(bitcast:f32 (and (bitcast:i32 a) 0x7fffffff:i32))",
            "(fadd a -0.0:f32)",
            "(fmul a 0x7f800000:f32)",
            "(trunc:i16 (lshr (zext:i64 x) 16:i64))",
        ] {
            let e = parse(text, &v).unwrap_or_else(|why| panic!("{text}: {why}"));
            assert_eq!(e.show(&v), text);
        }
        assert_eq!(
            parse("(add x -1:i32)", &v).map(|e| e.show(&v)),
            Ok("(add x 0xffffffff:i32)".into())
        );
    }

    #[test]
    fn ill_typed_text_is_refused() {
        let v = vars("a:f32 x:i32");
        for text in [
            "(add a x)",
            "(fadd x x)",
            "(zext:i16 x)",
            "(nope x)",
            "(add x 1)",
            "(add x 1:i32",
        ] {
            assert!(parse(text, &v).is_err(), "{text}");
        }
    }
}
