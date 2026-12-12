//! Bottom-up enumeration with observational equivalence (Transit, esolver, Probe).
//!
//! A term is an operation applied to classes of smaller terms; its values on every point
//! (an input under one host environment) are computed from its operands' stored values,
//! never by walking a tree. Two terms with the same values on every point are one class:
//! the first (the smallest) builds bigger terms, up to `k` others are kept beside it when
//! a rough cost does not rank them below the ones there, so that a cheaper form for the
//! driver is not lost to a smaller one (a Pareto set per class). A float class compares its
//! values as floats: every NaN is one value, since a host NaN's payload is free.
//!
//! Pruning, each a switch for the ablation ([`Knobs`]): equivalence classes; operands of a
//! commutative operation in one order; no operation of constants alone (the pool has the
//! constants); comparisons by one predicate of each pair a swap of operands relates; and
//! type direction (no term of a type that cannot reach the goal's type in the operations
//! left).
//!
//! Divide and conquer (EUSolver): where no term is right on every point, terms right on
//! some and predicates that tell those apart make `select(p, t, e)`.

use std::collections::HashMap;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::cost::{Cost, cost, pareto};
use crate::eval::{Env, Val, apply, is_nan, same};
use crate::expr::{Expr, Var};
use crate::op::{FPred, IPred, Op};
use crate::ty::Ty;

/// What the search may build: operations, constants, the types of its terms.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Grammar {
    pub ops: Vec<String>,
    pub consts: Vec<String>,
    pub types: Vec<Ty>,
}

impl Grammar {
    pub fn ops(&self) -> Vec<Op> {
        self.ops
            .iter()
            .map(|o| Op::parse(o).unwrap_or_else(|| panic!("no operation {o}")))
            .collect()
    }

    /// The constants as expressions.
    pub fn consts(&self) -> Vec<Expr> {
        self.consts
            .iter()
            .map(|c| crate::expr::parse(c, &[]).unwrap_or_else(|why| panic!("{c}: {why}")))
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Knobs {
    pub equivalence: bool,
    pub commutative: bool,
    pub constant_ops: bool,
    pub canonical_preds: bool,
    pub type_direction: bool,
}

impl Knobs {
    pub const ALL: Knobs = Knobs {
        equivalence: true,
        commutative: true,
        constant_ops: true,
        canonical_preds: true,
        type_direction: true,
    };

    /// Every switch on but `name`.
    pub fn without(name: &str) -> Knobs {
        let mut k = Knobs::ALL;
        match name {
            "equivalence" => k.equivalence = false,
            "commutative" => k.commutative = false,
            "constant_ops" => k.constant_ops = false,
            "canonical_preds" => k.canonical_preds = false,
            "type_direction" => k.type_direction = false,
            _ => panic!("no pruning named {name}"),
        }
        k
    }

    pub const NAMES: [&'static str; 5] = [
        "equivalence",
        "commutative",
        "constant_ops",
        "canonical_preds",
        "type_direction",
    ];
}

/// The inputs and the environments each is run under.
#[derive(Debug, Clone)]
pub struct Points {
    pub inputs: Vec<Vec<u64>>,
    pub envs: Vec<Env>,
}

impl Points {
    pub fn len(&self) -> usize {
        self.inputs.len() * self.envs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn at(&self, p: usize) -> (&Env, &[u64]) {
        (
            &self.envs[p / self.inputs.len()],
            &self.inputs[p % self.inputs.len()],
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Prod {
    Leaf(Expr),
    App(Op, Ty, Vec<u32>),
    /// `select(p, t, select(q, u, e))` of classes `[p, t, q, u, e]`: a case split two deep.
    Nested([u32; 5]),
}

struct Class {
    ty: Ty,
    size: u8,
    /// Built of constants alone.
    constant: bool,
    /// The first production, then alternatives, each with a rough (isa, dxil).
    prods: Vec<(Prod, Rough)>,
}

/// Counts of one size.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Level {
    pub size: usize,
    pub candidates: u64,
    pub kept: u64,
    pub alternatives: u64,
    pub roots: u64,
    pub ms: u64,
    pub complete: bool,
}

pub struct Search<'a> {
    pub vars: &'a [Var],
    pub points: &'a Points,
    goal: Ty,
    spec: Vec<Val>,
    knobs: Knobs,
    max_size: usize,
    cap: usize,
    k: usize,
    insts: Vec<(Op, Vec<Ty>, Ty)>,
    dist: HashMap<Ty, usize>,
    classes: Vec<Class>,
    vals: Vec<u64>,
    pois: Vec<u64>,
    words: usize,
    index: HashMap<u64, Vec<u32>>,
    by: HashMap<(usize, Ty), Vec<u32>>,
}

fn swapped(op: Op) -> Op {
    match op {
        Op::ICmp(IPred::Ugt) => Op::ICmp(IPred::Ult),
        Op::ICmp(IPred::Uge) => Op::ICmp(IPred::Ule),
        Op::ICmp(IPred::Sgt) => Op::ICmp(IPred::Slt),
        Op::ICmp(IPred::Sge) => Op::ICmp(IPred::Sle),
        Op::FCmp(FPred::Ogt) => Op::FCmp(FPred::Olt),
        Op::FCmp(FPred::Oge) => Op::FCmp(FPred::Ole),
        Op::FCmp(FPred::Ugt) => Op::FCmp(FPred::Ult),
        Op::FCmp(FPred::Uge) => Op::FCmp(FPred::Ule),
        other => other,
    }
}

fn mix(h: u64, x: u64) -> u64 {
    (h.rotate_left(5) ^ x).wrapping_mul(0x517C_C1B7_2722_0A95)
}

/// A value as a class compares it: a float NaN as the one NaN.
fn key(ty: Ty, x: u64) -> u64 {
    if ty == Ty::F32 && is_nan(x as u32) {
        0x7FC0_0000
    } else {
        x
    }
}

/// Every way of writing `total` as `parts` sizes.
fn compositions(total: usize, parts: usize) -> Vec<Vec<usize>> {
    if parts == 1 {
        return vec![vec![total]];
    }
    (0..=total)
        .flat_map(|first| {
            compositions(total - first, parts - 1)
                .into_iter()
                .map(move |rest| [vec![first], rest].concat())
        })
        .collect()
}

/// A rough (vector, scalar, DXIL) count of a form: what decides whether a class keeps it
/// beside the forms it has.
type Rough = (u32, u32, u32);

/// The rough count of an operation giving a `ret`, on top of its operands'.
fn rough(op: Op, ret: Ty) -> Rough {
    match op {
        Op::FAbs | Op::FNeg | Op::Bitcast | Op::Trunc => (0, 0, 1),
        Op::FMad => (2, 0, 1),
        Op::And | Op::Or | Op::Xor | Op::Not | Op::Select if ret == Ty::I1 => (0, 1, 1),
        _ => (1, 0, 1),
    }
}

pub struct Settings {
    pub knobs: Knobs,
    pub max_size: usize,
    pub cap: usize,
    pub alternatives: usize,
}

impl<'a> Search<'a> {
    pub fn new(
        vars: &'a [Var],
        points: &'a Points,
        spec: Vec<Val>,
        goal: Ty,
        grammar: &Grammar,
        s: &Settings,
    ) -> Search<'a> {
        let mut insts: Vec<(Op, Vec<Ty>, Ty)> = Vec::new();
        for op in grammar.ops() {
            let op = if s.knobs.canonical_preds {
                swapped(op)
            } else {
                op
            };
            for (args, ret) in op.instances(&grammar.types) {
                if !insts.contains(&(op, args.clone(), ret)) {
                    insts.push((op, args, ret));
                }
            }
        }
        let dist = distances(&insts, goal, &grammar.types);
        let words = points.len().div_ceil(64);
        let mut search = Search {
            vars,
            points,
            goal,
            spec,
            knobs: s.knobs,
            max_size: s.max_size,
            cap: s.cap,
            k: s.alternatives.max(1),
            insts,
            dist,
            classes: Vec::new(),
            vals: Vec::new(),
            pois: Vec::new(),
            words,
            index: HashMap::new(),
            by: HashMap::new(),
        };
        let leaves = (0..vars.len()).map(Expr::Var).chain(grammar.consts());
        let mut out = vec![0; points.len()];
        let pois = vec![0; words];
        for leaf in leaves {
            let ty = leaf.ty(vars);
            if !grammar.types.contains(&ty) {
                continue;
            }
            for (p, v) in out.iter_mut().enumerate() {
                let (_, input) = points.at(p);
                *v = match &leaf {
                    Expr::Var(k) => input[*k],
                    Expr::Const(_, x) => *x,
                    Expr::App(..) => unreachable!("a leaf"),
                };
            }
            search.insert(
                || Prod::Leaf(leaf.clone()),
                ty,
                0,
                leaf.is_const(),
                &out,
                &pois,
                (0, 0, 0),
                true,
            );
        }
        search
    }

    /// The variables and constants that match the specification.
    pub fn leaves(&self) -> Vec<Prod> {
        let n = self.classes.iter().take_while(|c| c.size == 0).count();
        (0..n as u32)
            .filter(|&c| {
                self.classes[c as usize].ty == self.goal
                    && self.matches(self.values(c), self.poison(c))
            })
            .map(|c| self.classes[c as usize].prods[0].0.clone())
            .collect()
    }

    pub fn classes(&self) -> usize {
        self.classes.len()
    }

    fn values(&self, c: u32) -> &[u64] {
        let n = self.points.len();
        &self.vals[c as usize * n..(c as usize + 1) * n]
    }

    fn poison(&self, c: u32) -> &[u64] {
        &self.pois[c as usize * self.words..(c as usize + 1) * self.words]
    }

    fn hash(&self, ty: Ty, out: &[u64], pois: &[u64]) -> u64 {
        let h = out
            .iter()
            .fold(mix(0, ty as u64), |h, &x| mix(h, key(ty, x)));
        pois.iter().fold(h, |h, &x| mix(h, x))
    }

    fn equal(&self, c: u32, ty: Ty, out: &[u64], pois: &[u64]) -> bool {
        self.classes[c as usize].ty == ty
            && self.poison(c) == pois
            && self
                .values(c)
                .iter()
                .zip(out)
                .all(|(&a, &b)| key(ty, a) == key(ty, b))
    }

    /// Adds a term with values `out`; whether it made a new class.
    #[allow(clippy::too_many_arguments)]
    fn insert(
        &mut self,
        prod: impl FnOnce() -> Prod,
        ty: Ty,
        size: usize,
        constant: bool,
        out: &[u64],
        pois: &[u64],
        rough: Rough,
        store: bool,
    ) -> Insert {
        let h = self.hash(ty, out, pois);
        if self.knobs.equivalence {
            let same = self
                .index
                .get(&h)
                .and_then(|ids| ids.iter().copied().find(|&c| self.equal(c, ty, out, pois)));
            if let Some(c) = same {
                return self.alternative(c, prod, rough);
            }
        }
        if !store {
            return Insert::Dropped;
        }
        let id = self.classes.len() as u32;
        self.classes.push(Class {
            ty,
            size: size as u8,
            constant,
            prods: vec![(prod(), rough)],
        });
        self.vals.extend_from_slice(out);
        self.pois.extend_from_slice(pois);
        self.index.entry(h).or_default().push(id);
        self.by.entry((size, ty)).or_default().push(id);
        Insert::New
    }

    fn alternative(&mut self, c: u32, prod: impl FnOnce() -> Prod, r: Rough) -> Insert {
        let k = self.k;
        let class = &self.classes[c as usize];
        let beaten = class
            .prods
            .iter()
            .any(|(_, (v, s, d))| *v <= r.0 && *s <= r.1 && *d <= r.2);
        if beaten || class.prods.len() >= k {
            return Insert::Duplicate;
        }
        let prod = prod();
        let Prod::App(_, _, args) = &prod else {
            return Insert::Duplicate;
        };
        if !args.iter().all(|&a| a < c) {
            return Insert::Duplicate;
        }
        self.classes[c as usize].prods.push((prod, r));
        Insert::Alternative
    }

    /// Whether values `out` are the specification's on every point it is defined.
    fn matches(&self, out: &[u64], pois: &[u64]) -> bool {
        self.spec.iter().enumerate().all(|(p, want)| {
            want.poison
                || (pois[p / 64] >> (p % 64) & 1 == 0 && same(self.goal, *want, Val::of(out[p])))
        })
    }

    fn rough_of(&self, op: Op, ret: Ty, args: &[u32]) -> Rough {
        args.iter().fold(rough(op, ret), |(v, s, d), &a| {
            let (av, as_, ad) = self.classes[a as usize].prods[0].1;
            (v + av, s + as_, d + ad)
        })
    }

    /// Builds every term of `size`; the productions that match the specification.
    pub fn level(&mut self, size: usize, deadline: Instant) -> (Level, Vec<Prod>) {
        let start = Instant::now();
        let mut level = Level {
            size,
            complete: true,
            ..Level::default()
        };
        let mut roots = Vec::new();
        let n = self.points.len();
        let mut out = vec![0u64; n];
        let mut pois = vec![0u64; self.words];
        let store = size < self.max_size;
        let insts = self.insts.clone();
        'all: for (op, args, ret) in &insts {
            if self.knobs.type_direction
                && self.dist.get(ret).is_none_or(|d| size + d > self.max_size)
            {
                continue;
            }
            for sizes in compositions(size - 1, args.len()) {
                let lists: Vec<Vec<u32>> = sizes
                    .iter()
                    .zip(args)
                    .map(|(&s, &t)| self.by.get(&(s, t)).cloned().unwrap_or_default())
                    .collect();
                if lists.iter().any(Vec::is_empty) {
                    continue;
                }
                let pair = self.knobs.commutative
                    && (op.commutative() || op.commutes_first_two())
                    && args[0] == args[1];
                if pair && sizes[0] > sizes[1] {
                    continue;
                }
                let mut pick = vec![0usize; args.len()];
                loop {
                    let mut held = [0u32; 4];
                    for (slot, (&i, l)) in held.iter_mut().zip(pick.iter().zip(&lists)) {
                        *slot = l[i];
                    }
                    let chosen = &held[..args.len()];
                    let skip = (pair && chosen[0] > chosen[1])
                        || (self.knobs.constant_ops
                            && chosen.iter().all(|&c| self.classes[c as usize].constant));
                    if !skip {
                        level.candidates += 1;
                        if level.candidates.is_multiple_of(4096)
                            && (Instant::now() > deadline || self.classes.len() >= self.cap)
                        {
                            level.complete = false;
                            break 'all;
                        }
                        self.evaluate(*op, *ret, chosen, &mut out, &mut pois);
                        let prod = || Prod::App(*op, *ret, chosen.to_vec());
                        if *ret == self.goal && self.matches(&out, &pois) {
                            level.roots += 1;
                            roots.push(prod());
                        }
                        let all_poison = pois.iter().enumerate().all(|(w, &x)| {
                            x == if (w + 1) * 64 <= n {
                                u64::MAX
                            } else {
                                (1u64 << (n % 64)) - 1
                            }
                        });
                        if !all_poison {
                            let r = self.rough_of(*op, *ret, chosen);
                            match self.insert(prod, *ret, size, false, &out, &pois, r, store) {
                                Insert::New => level.kept += 1,
                                Insert::Alternative => level.alternatives += 1,
                                Insert::Duplicate | Insert::Dropped => {}
                            }
                        }
                    }
                    if !advance(&mut pick, &lists) {
                        break;
                    }
                }
            }
        }
        level.ms = start.elapsed().as_millis() as u64;
        (level, roots)
    }

    fn evaluate(&self, op: Op, ret: Ty, args: &[u32], out: &mut [u64], pois: &mut [u64]) {
        let arg0 = self.classes[args[0] as usize].ty;
        let mut slices: [&[u64]; 4] = [&[]; 4];
        let mut poisons: [&[u64]; 4] = [&[]; 4];
        for (k, &a) in args.iter().enumerate() {
            slices[k] = self.values(a);
            poisons[k] = self.poison(a);
        }
        pois.fill(0);
        let mut vals = [Val::of(0); 4];
        for (p, slot) in out.iter_mut().enumerate() {
            for (k, v) in vals.iter_mut().take(args.len()).enumerate() {
                *v = Val {
                    bits: slices[k][p],
                    poison: poisons[k][p / 64] >> (p % 64) & 1 != 0,
                };
            }
            let (env, _) = self.points.at(p);
            let r = apply(op, ret, arg0, &vals[..args.len()], env);
            *slot = r.bits;
            if r.poison {
                pois[p / 64] |= 1 << (p % 64);
            }
        }
    }

    /// Where the values of class `c` are the specification's, as bits.
    fn cover(&self, c: u32) -> Vec<u64> {
        let mut bits = vec![0u64; self.words];
        let (vals, pois) = (self.values(c), self.poison(c));
        for (p, want) in self.spec.iter().enumerate() {
            let defined = pois[p / 64] >> (p % 64) & 1 == 0;
            if want.poison || (defined && same(self.goal, *want, Val::of(vals[p]))) {
                bits[p / 64] |= 1 << (p % 64);
            }
        }
        bits
    }

    fn truth(&self, c: u32) -> Option<Vec<u64>> {
        if self.poison(c).iter().any(|&w| w != 0) {
            return None;
        }
        let mut bits = vec![0u64; self.words];
        for (p, &v) in self.values(c).iter().enumerate() {
            bits[p / 64] |= (v & 1) << (p % 64);
        }
        Some(bits)
    }

    /// `select(p, t, e)` of stored classes where `t` is right wherever `p` holds and `e`
    /// wherever it does not: at most `limit`, smallest first.
    pub fn divide(&self, limit: usize) -> Vec<Prod> {
        let n = self.points.len();
        let full: Vec<u64> = (0..self.words)
            .map(|w| {
                if (w + 1) * 64 <= n {
                    u64::MAX
                } else {
                    (1u64 << (n % 64)) - 1
                }
            })
            .collect();
        let mut terms: Vec<(u32, Vec<u64>)> = Vec::new();
        for (id, c) in self.classes.iter().enumerate() {
            if c.ty != self.goal {
                continue;
            }
            let cover = self.cover(id as u32);
            if cover.iter().any(|&w| w != 0) && !terms.iter().any(|(_, seen)| *seen == cover) {
                terms.push((id as u32, cover));
            }
        }
        terms.sort_by_key(|(id, cover)| {
            (
                self.classes[*id as usize].size,
                std::cmp::Reverse(cover.iter().map(|w| w.count_ones()).sum::<u32>()),
            )
        });
        terms.truncate(64);
        let preds: Vec<(u32, Vec<u64>)> = (0..self.classes.len() as u32)
            .filter(|&c| {
                self.classes[c as usize].ty == Ty::I1 && !self.classes[c as usize].constant
            })
            .filter_map(|c| self.truth(c).map(|t| (c, t)))
            .collect();
        let size = |ids: &[u32]| {
            ids.iter()
                .map(|&c| self.classes[c as usize].size as usize)
                .sum::<usize>()
        };
        let within =
            |region: &[u64], cover: &[u64]| region.iter().zip(cover).all(|(r, c)| r & !c == 0);
        let mut found: Vec<(usize, Prod)> = Vec::new();
        let mut halves: Vec<(usize, u32, u32, Vec<u64>)> = Vec::new();
        for (p, t) in &preds {
            let rest: Vec<u64> = t.iter().zip(&full).map(|(x, f)| !x & f).collect();
            for (a, _) in terms.iter().filter(|(_, ca)| within(t, ca)) {
                halves.push((size(&[*p, *a]), *p, *a, rest.clone()));
                for (b, _) in terms.iter().filter(|(b, cb)| b != a && within(&rest, cb)) {
                    found.push((
                        size(&[*p, *a, *b]) + 1,
                        Prod::App(Op::Select, self.goal, vec![*p, *a, *b]),
                    ));
                }
            }
        }
        if found.len() < limit {
            halves.sort_by_key(|h| h.0);
            for (_, p1, t1, rest) in halves.iter().take(32) {
                for (p2, t) in &preds {
                    let yes: Vec<u64> = rest.iter().zip(t).map(|(r, x)| r & x).collect();
                    let no: Vec<u64> = rest.iter().zip(t).map(|(r, x)| r & !x).collect();
                    if yes.iter().all(|&w| w == 0) || no.iter().all(|&w| w == 0) {
                        continue;
                    }
                    let a = terms.iter().find(|(_, c)| within(&yes, c));
                    let b = terms
                        .iter()
                        .find(|(b, c)| Some(*b) != a.map(|x| x.0) && within(&no, c));
                    if let (Some((a, _)), Some((b, _))) = (a, b) {
                        found.push((
                            size(&[*p1, *t1, *p2, *a, *b]) + 2,
                            Prod::Nested([*p1, *t1, *p2, *a, *b]),
                        ));
                    }
                }
            }
        }
        found.sort_by_key(|(s, _)| *s);
        found.into_iter().take(limit).map(|(_, p)| p).collect()
    }

    /// Terms of the goal's type right on most points but not all, the most right first.
    pub fn near_misses(&self, n: usize) -> Vec<Prod> {
        let all = self.points.len() as u32;
        let mut scored: Vec<(u32, u8, u32)> = Vec::new();
        for (id, c) in self.classes.iter().enumerate() {
            if c.ty != self.goal || c.constant {
                continue;
            }
            let right: u32 = self.cover(id as u32).iter().map(|w| w.count_ones()).sum();
            if right < all && right * 4 >= all * 3 {
                scored.push((right, c.size, id as u32));
            }
        }
        scored.sort_by_key(|&(right, size, _)| (std::cmp::Reverse(right), size));
        scored
            .into_iter()
            .take(n)
            .map(|(_, _, id)| self.classes[id as usize].prods[0].0.clone())
            .collect()
    }

    /// Up to `k` forms of `prod` the class alternatives give, each with its cost, the
    /// Pareto set first.
    pub fn realise(&self, prod: &Prod) -> Vec<(Expr, Cost)> {
        let mut memo: HashMap<u32, Vec<Expr>> = HashMap::new();
        let forms = self.forms(prod, &mut memo);
        let costed: Vec<(Cost, Expr)> = forms
            .into_iter()
            .map(|e| (cost(&e, self.vars), e))
            .collect();
        pareto(costed)
            .into_iter()
            .take(self.k)
            .map(|(c, e)| (e, c))
            .collect()
    }

    fn forms(&self, prod: &Prod, memo: &mut HashMap<u32, Vec<Expr>>) -> Vec<Expr> {
        let (op, ret, args) = match prod {
            Prod::Leaf(e) => return vec![e.clone()],
            Prod::App(op, ret, args) => (op, ret, args),
            Prod::Nested([p, t, q, u, e]) => {
                let inner = self.forms(&Prod::App(Op::Select, self.goal, vec![*q, *u, *e]), memo);
                let (ps, ts) = (self.class_forms(*p, memo), self.class_forms(*t, memo));
                let pick = |v: &[Expr]| v.first().cloned().expect("a class has a form");
                return inner
                    .into_iter()
                    .map(|i| Expr::App(Op::Select, self.goal, vec![pick(&ps), pick(&ts), i]))
                    .collect();
            }
        };
        let mut combos: Vec<Vec<Expr>> = vec![Vec::new()];
        for &a in args {
            let options = self.class_forms(a, memo);
            combos = combos
                .iter()
                .flat_map(|c| {
                    options
                        .iter()
                        .map(move |o| [c.as_slice(), std::slice::from_ref(o)].concat())
                })
                .take(64)
                .collect();
        }
        combos
            .into_iter()
            .map(|args| ordered(*op, *ret, args))
            .collect()
    }

    fn class_forms(&self, c: u32, memo: &mut HashMap<u32, Vec<Expr>>) -> Vec<Expr> {
        if let Some(f) = memo.get(&c) {
            return f.clone();
        }
        let prods: Vec<Prod> = self.classes[c as usize]
            .prods
            .iter()
            .map(|(p, _)| p.clone())
            .collect();
        let all: Vec<Expr> = prods.iter().flat_map(|p| self.forms(p, memo)).collect();
        let costed: Vec<(Cost, Expr)> = all.into_iter().map(|e| (cost(&e, self.vars), e)).collect();
        let kept: Vec<Expr> = pareto(costed)
            .into_iter()
            .take(self.k)
            .map(|(_, e)| e)
            .collect();
        memo.insert(c, kept.clone());
        kept
    }
}

/// A comparison's negation, for the predicates written as the negation of another.
fn positive(op: Op) -> Option<Op> {
    Some(match op {
        Op::FCmp(FPred::Une) => Op::FCmp(FPred::Oeq),
        Op::FCmp(FPred::Ueq) => Op::FCmp(FPred::One),
        Op::FCmp(FPred::Uge) => Op::FCmp(FPred::Olt),
        Op::FCmp(FPred::Ugt) => Op::FCmp(FPred::Ole),
        Op::FCmp(FPred::Ule) => Op::FCmp(FPred::Ogt),
        Op::FCmp(FPred::Ult) => Op::FCmp(FPred::Oge),
        Op::FCmp(FPred::Uno) => Op::FCmp(FPred::Ord),
        Op::ICmp(IPred::Ne) => Op::ICmp(IPred::Eq),
        Op::ICmp(IPred::Uge) => Op::ICmp(IPred::Ult),
        Op::ICmp(IPred::Ugt) => Op::ICmp(IPred::Ule),
        Op::ICmp(IPred::Sge) => Op::ICmp(IPred::Slt),
        Op::ICmp(IPred::Sgt) => Op::ICmp(IPred::Sle),
        _ => return None,
    })
}

/// `op` of `args` in a normal form of equal meaning: a constant after the other operand
/// where the two may swap, `-0.0` compared as `0.0` (every comparison takes them equal), and
/// a select on a negated comparison as the select of the comparison, arms swapped.
fn ordered(op: Op, ret: Ty, mut args: Vec<Expr>) -> Expr {
    if (op.commutative() || op.commutes_first_two()) && args[0].is_const() && !args[1].is_const() {
        args.swap(0, 1);
    }
    if matches!(op, Op::FCmp(_)) {
        for a in &mut args {
            if *a == Expr::Const(Ty::F32, 0x8000_0000) {
                *a = Expr::Const(Ty::F32, 0);
            }
        }
    }
    if op == Op::Select
        && let Expr::App(test, t, operands) = &args[0]
        && let Some(p) = positive(*test)
    {
        let condition = ordered(p, *t, operands.clone());
        return Expr::App(op, ret, vec![condition, args[2].clone(), args[1].clone()]);
    }
    Expr::App(op, ret, args)
}

enum Insert {
    New,
    Alternative,
    Duplicate,
    Dropped,
}

fn advance(pick: &mut [usize], lists: &[Vec<u32>]) -> bool {
    for i in (0..pick.len()).rev() {
        pick[i] += 1;
        if pick[i] < lists[i].len() {
            return true;
        }
        pick[i] = 0;
    }
    false
}

/// For each type, the fewest operations from a term of it to one of `goal`.
fn distances(insts: &[(Op, Vec<Ty>, Ty)], goal: Ty, types: &[Ty]) -> HashMap<Ty, usize> {
    let mut dist: HashMap<Ty, usize> = HashMap::from([(goal, 0)]);
    for _ in 0..types.len() {
        for (_, args, ret) in insts {
            let Some(&d) = dist.get(ret) else { continue };
            for a in args {
                let e = dist.entry(*a).or_insert(usize::MAX);
                *e = (*e).min(d + 1);
            }
        }
    }
    dist
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::eval;
    use crate::expr::{parse, vars};
    use crate::inputs::{Rng, seeds};

    fn search_for<'a>(
        spec: &str,
        v: &'a [Var],
        points: &'a Points,
        grammar: &Grammar,
        knobs: Knobs,
        max: usize,
    ) -> (Search<'a>, Expr) {
        let e = parse(spec, v).unwrap();
        let tys: Vec<Ty> = v.iter().map(|v| v.ty).collect();
        let spec_vals: Vec<Val> = (0..points.len())
            .map(|p| eval(&e, points.at(p).1, &Env::HOST_KEPT, &tys))
            .collect();
        let s = Settings {
            knobs,
            max_size: max,
            cap: 1 << 20,
            alternatives: 4,
        };
        (Search::new(v, points, spec_vals, e.ty(v), grammar, &s), e)
    }

    fn bits() -> Grammar {
        Grammar {
            ops: [
                "add", "sub", "and", "or", "xor", "not", "shl", "lshr", "ashr",
            ]
            .map(String::from)
            .to_vec(),
            consts: ["0:i32", "1:i32", "-1:i32", "31:i32"]
                .map(String::from)
                .to_vec(),
            types: vec![Ty::I32],
        }
    }

    #[test]
    fn turning_off_the_rightmost_one_takes_two_operations() {
        let v = vars("x:i32");
        let points = Points {
            inputs: seeds(&[Ty::I32], 64, &mut Rng::new(3)),
            envs: vec![Env::HOST_KEPT],
        };
        let spec = "(select (icmp.eq x 0:i32) 0:i32 (xor x (shl 1:i32 (firstbitlo x))))";
        let (mut s, _) = search_for(spec, &v, &points, &bits(), Knobs::ALL, 3);
        let far = Instant::now() + std::time::Duration::from_secs(3600);
        assert!(s.level(1, far).1.is_empty());
        let (_, roots) = s.level(2, far);
        let found: Vec<String> = roots
            .iter()
            .flat_map(|r| s.realise(r))
            .map(|(e, _)| e.show(&v))
            .collect();
        assert!(
            found
                .iter()
                .any(|f| f == "(and x (add x 0xffffffff:i32))" || f == "(and x (sub x 1:i32))"),
            "{found:?}"
        );
    }

    #[test]
    fn every_pruning_keeps_the_answer() {
        let v = vars("x:i32");
        let points = Points {
            inputs: seeds(&[Ty::I32], 64, &mut Rng::new(4)),
            envs: vec![Env::HOST_KEPT],
        };
        let spec = "(select (icmp.eq x 0:i32) 0:i32 (shl 1:i32 (firstbitlo x)))";
        let far = Instant::now() + std::time::Duration::from_secs(3600);
        let mut counts = Vec::new();
        for name in Knobs::NAMES {
            let (mut s, _) = search_for(spec, &v, &points, &bits(), Knobs::without(name), 3);
            let mut roots = Vec::new();
            let mut candidates = 0;
            for size in 1..=2 {
                let (level, r) = s.level(size, far);
                candidates += level.candidates;
                roots.extend(r);
            }
            assert!(!roots.is_empty(), "without {name}");
            counts.push((name, candidates));
        }
        let (mut s, _) = search_for(spec, &v, &points, &bits(), Knobs::ALL, 3);
        let all: u64 = (1..=2).map(|size| s.level(size, far).0.candidates).sum();
        assert!(
            counts.iter().all(|&(_, c)| c >= all),
            "{counts:?} against {all}"
        );
    }

    #[test]
    fn a_class_keeps_a_form_the_driver_may_prefer() {
        let v = vars("a:f32 b:f32");
        let points = Points {
            inputs: seeds(&[Ty::F32, Ty::F32], 120, &mut Rng::new(5)),
            envs: vec![Env::HOST_KEPT],
        };
        let grammar = Grammar {
            ops: ["fmul", "fabs", "fmin", "fcmp.oeq", "or", "select"]
                .map(String::from)
                .to_vec(),
            consts: vec!["0.0:f32".into()],
            types: vec![Ty::F32, Ty::I1],
        };
        let spec = "(select (or (fcmp.oeq a 0.0:f32) (fcmp.oeq b 0.0:f32)) 0.0:f32 (fmul a b))";
        let (mut s, _) = search_for(spec, &v, &points, &grammar, Knobs::ALL, 6);
        let far = Instant::now() + std::time::Duration::from_secs(3600);
        let mut found = Vec::new();
        for size in 1..=5 {
            let (_, roots) = s.level(size, far);
            found.extend(
                roots
                    .iter()
                    .flat_map(|r| s.realise(r))
                    .map(|(e, _)| e.show(&v)),
            );
        }
        let minabs = "(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))";
        assert!(found.iter().any(|f| f == minabs), "{found:?}");
        let divided: Vec<String> = s
            .divide(16)
            .iter()
            .flat_map(|r| s.realise(r))
            .map(|(e, _)| e.show(&v))
            .collect();
        assert!(divided.iter().any(|f| f == minabs), "{divided:?}");
    }
}
