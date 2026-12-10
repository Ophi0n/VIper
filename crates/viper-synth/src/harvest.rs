//! Specifications harvested from straight-line programs (Souper, Bansal and Aiken): each
//! value a program computes, with the definitions of its operands inlined to a depth,
//! is a slice; slices are put in a normal form (operands renamed in order of first
//! appearance, the operands of a commutative operation in a fixed order) and counted.
//!
//! A program is text: a line `in a:f32 b:f32` declares inputs, a line `t = (fadd a b)`
//! defines a value in the language of `expr.rs` over the inputs and earlier values.
//! Only synthetic programs feed it on this branch; console programs would come through
//! `vir`'s table, once a translator-side exporter exists.

use std::collections::HashMap;

use crate::expr::{Expr, Var, parse};

pub struct Program {
    pub vars: Vec<Var>,
    pub lines: Vec<(usize, Expr)>,
}

/// Reads a program; `Err` names the first line it cannot.
pub fn program(text: &str) -> Result<Program, String> {
    let mut vars: Vec<Var> = Vec::new();
    let mut lines = Vec::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        if let Some(inputs) = line.strip_prefix("in ") {
            vars.extend(crate::expr::vars(inputs));
            continue;
        }
        let (name, body) = line
            .split_once('=')
            .ok_or_else(|| format!("{line}: neither `in` nor `name = expr`"))?;
        let e = parse(body.trim(), &vars).map_err(|why| format!("{line}: {why}"))?;
        vars.push(Var::new(name.trim(), e.ty(&vars)));
        lines.push((vars.len() - 1, e));
    }
    Ok(Program { vars, lines })
}

/// `e` with the values the program defines inlined, `depth` operations deep at most.
fn inline(e: &Expr, defs: &HashMap<usize, &Expr>, depth: usize) -> Expr {
    match e {
        Expr::Var(k) if depth > 0 => defs
            .get(k)
            .map_or_else(|| e.clone(), |d| inline(d, defs, depth - 1)),
        Expr::App(op, t, args) => Expr::App(
            *op,
            *t,
            args.iter().map(|a| inline(a, defs, depth)).collect(),
        ),
        _ => e.clone(),
    }
}

/// The shape of `e` with its leaves unnamed: what orders commutative operands, a constant
/// last.
fn shape(e: &Expr, vars: &[Var]) -> String {
    match e {
        Expr::Var(k) => format!("?{}", vars[*k].ty),
        Expr::Const(..) => format!("~{}", e.show(vars)),
        Expr::App(op, t, args) => format!(
            "({op}:{t} {})",
            args.iter()
                .map(|a| shape(a, vars))
                .collect::<Vec<_>>()
                .join(" ")
        ),
    }
}

fn ordered(e: &Expr, vars: &[Var]) -> Expr {
    let Expr::App(op, t, args) = e else {
        return e.clone();
    };
    let mut args: Vec<Expr> = args.iter().map(|a| ordered(a, vars)).collect();
    if op.commutative() || op.commutes_first_two() {
        let (a, b) = (shape(&args[0], vars), shape(&args[1], vars));
        if a > b {
            args.swap(0, 1);
        }
    }
    Expr::App(*op, *t, args)
}

/// `e` over its own leaves `v0`, `v1`... in order of first appearance: (text, vars).
fn normal(e: &Expr, vars: &[Var]) -> (String, String) {
    let e = ordered(e, vars);
    let mut seen: Vec<usize> = Vec::new();
    e.walk(&mut |x| {
        if let Expr::Var(k) = x
            && !seen.contains(k)
        {
            seen.push(*k);
        }
    });
    let renamed: Vec<Var> = vars
        .iter()
        .enumerate()
        .map(|(k, v)| {
            Var::new(
                &format!("v{}", seen.iter().position(|s| *s == k).unwrap_or(k)),
                v.ty,
            )
        })
        .collect();
    let declared: Vec<String> = seen
        .iter()
        .enumerate()
        .map(|(i, &k)| format!("v{i}:{}", vars[k].ty))
        .collect();
    (e.show(&renamed), declared.join(" "))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Slice {
    pub spec: String,
    pub vars: String,
    pub count: usize,
}

/// The slices of `programs` of every value, `depth` operations deep, most frequent first.
pub fn harvest(programs: &[Program], depth: usize) -> Vec<Slice> {
    let mut counts: HashMap<(String, String), usize> = HashMap::new();
    for p in programs {
        let defs: HashMap<usize, &Expr> = p.lines.iter().map(|(k, e)| (*k, e)).collect();
        for (_, e) in &p.lines {
            let slice = inline(e, &defs, depth.saturating_sub(1));
            *counts.entry(normal(&slice, &p.vars)).or_default() += 1;
        }
    }
    let mut out: Vec<Slice> = counts
        .into_iter()
        .map(|((spec, vars), count)| Slice { spec, vars, count })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then(a.spec.cmp(&b.spec)));
    out
}

/// How many of the most frequent slices cover `share` of all occurrences.
pub fn coverage(slices: &[Slice], share: f64) -> usize {
    let total: usize = slices.iter().map(|s| s.count).sum();
    let mut covered = 0;
    for (i, s) in slices.iter().enumerate() {
        covered += s.count;
        if covered as f64 >= share * total as f64 {
            return i + 1;
        }
    }
    slices.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_of_the_same_shape_are_one_specification() {
        let a = program("in x:f32 y:f32 z:f32\nt0 = (legacy_mul x y)\nt1 = (fadd t0 z)\nt2 = (legacy_mul z x)\nt3 = (fadd y t2)").unwrap();
        let slices = harvest(&[a], 2);
        let top = &slices[0];
        assert_eq!(
            (top.count, top.spec.as_str(), top.vars.as_str()),
            (2, "(fadd (legacy_mul v0 v1) v2)", "v0:f32 v1:f32 v2:f32")
        );
        assert!(
            slices
                .iter()
                .any(|s| s.spec == "(legacy_mul v0 v1)" && s.count == 2),
            "{slices:?}"
        );
        assert_eq!(coverage(&slices, 0.5), 1);
    }
}
