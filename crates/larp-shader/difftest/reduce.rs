//! The least of a program that fails ([`reduce`]): delta debugging over the
//! tree of `gen.rs`, by a caller's test of what "fails" means.
//!
//! Rounds of four steps, until one round changes nothing or the tests
//! allowed are spent:
//!
//! - the dispatch (where the case gives its one input): one thread with
//!   each thread's dwords in turn, else the first threads only, then
//!   without each thread in turn; waves of 32; then each constant and each
//!   dword of each thread to 0;
//! - statements out of each list: half of it, a quarter, down to one;
//! - a region by its lists one after the other or by one of them, an `if`
//!   without its `else` or in a plainer shape, a loop of fewer rounds;
//! - a source by 0, else by 1.
//!
//! Each step takes a change only where the test still fails, in a fixed
//! order: the same case and test give the same result, and the result
//! fails. It is a local least, not the least: no single step of these
//! makes it smaller.

use super::r#gen::{Case, FEATURES, Features, Input, Inst, Shape, Src, Stmt, features, generate_with, valid};

struct Reducer<'a> {
    best: Case,
    left: usize,
    fails: &'a mut dyn FnMut(&Case) -> bool,
}

/// The lists of statements directly inside `s`.
fn inner(s: &mut Stmt) -> Vec<&mut Vec<Stmt>> {
    match s {
        Stmt::If { then, els, .. } => std::iter::once(then).chain(els).collect(),
        Stmt::Branch { then, els, .. } => vec![then, els],
        Stmt::Repeat { body, .. } | Stmt::While { body, .. } => vec![body],
        _ => Vec::new(),
    }
}

/// List `n` of the tree, parents before their children.
fn list<'a>(body: &'a mut Vec<Stmt>, n: &mut usize) -> Option<&'a mut Vec<Stmt>> {
    if *n == 0 {
        return Some(body);
    }
    *n -= 1;
    body.iter_mut().flat_map(inner).find_map(|l| list(l, n))
}

/// `i` with source `k` replaced.
fn with(i: &Inst, k: usize, s: Src) -> Inst {
    let mut i = i.clone();
    i.src[k] = s;
    i
}

/// An instruction's simpler forms: each source by 0, else by 1.
fn plainer(i: &Inst) -> Vec<Inst> {
    let simpler = |s: Src| match s {
        Src::Imm(0) => vec![],
        Src::Imm(1) => vec![0],
        _ => vec![0, 1],
    };
    (0..i.src.len()).flat_map(|k| simpler(i.src[k]).into_iter().map(move |x| with(i, k, Src::Imm(x)))).collect()
}

/// What may stand for `s`: lists of statements, each simpler than it.
fn simpler(s: &Stmt) -> Vec<Vec<Stmt>> {
    let one = |s: Stmt| vec![s];
    match s {
        Stmt::Op(i) => plainer(i).into_iter().map(|i| one(Stmt::Op(i))).collect(),
        Stmt::Break(cmp) => plainer(cmp).into_iter().map(|i| one(Stmt::Break(i))).collect(),
        Stmt::If { cmp, shape, then, els } => {
            let same = |cmp: &Inst, shape: Shape, els: &Option<Vec<Stmt>>| one(Stmt::If { cmp: cmp.clone(), shape, then: then.clone(), els: els.clone() });
            let plainer_shape = match shape {
                Shape::Flip => Some(Shape::If),
                Shape::If => Some(Shape::Mask),
                Shape::Mask | Shape::Cmpx => None,
            };
            let mut out = vec![[&then[..], els.as_deref().unwrap_or(&[])].concat(), then.clone()];
            out.extend(els.clone());
            out.extend(els.is_some().then(|| same(cmp, *shape, &None)));
            out.extend(plainer_shape.map(|shape| same(cmp, shape, els)));
            out.extend(plainer(cmp).iter().map(|cmp| same(cmp, *shape, els)));
            out
        }
        Stmt::Branch { cmp, then, els } => {
            let same = |cmp: Inst| one(Stmt::Branch { cmp, then: then.clone(), els: els.clone() });
            [[&then[..], els].concat(), then.clone(), els.clone()].into_iter().chain(plainer(cmp).into_iter().map(same)).collect()
        }
        Stmt::Repeat { trips, body } => {
            let fewer = [1, trips / 2, trips.saturating_sub(1)].into_iter().filter(|t| (1..*trips).contains(t));
            std::iter::once(body.clone()).chain(fewer.map(|trips| one(Stmt::Repeat { trips, body: body.clone() }))).collect()
        }
        Stmt::While { count, mask, last, body } => {
            let once: Vec<Stmt> = body.iter().filter(|s| !matches!(s, Stmt::Break(_))).cloned().collect();
            let same = |mask: u32, last: bool| one(Stmt::While { count: *count, mask, last, body: body.clone() });
            let fewer = (*mask > 0).then(|| same(mask >> 1, *last));
            // (a loop that tests last has no break to keep)
            let first = last.then(|| same(*mask, false));
            std::iter::once(once).chain(fewer).chain(first).collect()
        }
        Stmt::Load { .. } | Stmt::Reload { .. } | Stmt::Store { .. } | Stmt::Uniform { .. } => Vec::new(),
    }
}

impl Reducer<'_> {
    /// Takes `candidate` where it is a program that still fails.
    fn take(&mut self, candidate: Case) -> bool {
        if self.left == 0 || candidate == self.best || !valid(&candidate.body) {
            return false;
        }
        self.left -= 1;
        if !(self.fails)(&candidate) {
            return false;
        }
        self.best = candidate;
        true
    }

    /// Takes the case with list `n` changed by `edit`.
    fn edit(&mut self, n: usize, edit: impl FnOnce(&mut Vec<Stmt>)) -> bool {
        let mut candidate = self.best.clone();
        edit(list(&mut candidate.body, &mut { n }).expect("a list of the tree"));
        self.take(candidate)
    }

    fn len(&mut self, n: usize) -> Option<usize> {
        list(&mut self.best.body, &mut { n }).map(|l| l.len())
    }

    fn dispatch(&mut self) {
        let Some(input) = self.best.input.clone() else { return };
        let of = |best: &Case, wave64: bool, lanes: &[[u32; 3]], constants: [u32; 4]| Case {
            wave64,
            threads: lanes.len() as u32,
            input: Some(Input { constants, lanes: lanes.to_vec() }),
            ..best.clone()
        };
        let wave64 = self.best.wave64;
        if input.lanes.len() > 1 && !input.lanes.iter().any(|lane| self.take(of(&self.best, wave64, &[*lane], input.constants))) {
            let mut threads = 1;
            while threads < input.lanes.len() && !self.take(of(&self.best, wave64, &input.lanes[..threads], input.constants)) {
                threads *= 2;
            }
            let mut at = 0;
            while let Some(Input { mut lanes, .. }) = self.best.input.clone()
                && at < lanes.len()
                && lanes.len() > 1
            {
                lanes.remove(at);
                if !self.take(of(&self.best, wave64, &lanes, input.constants)) {
                    at += 1;
                }
            }
        }
        let Some(Input { mut constants, mut lanes }) = self.best.input.clone() else { return };
        self.take(of(&self.best, false, &lanes, constants));
        let wave64 = self.best.wave64;
        for k in 0..4 {
            let old = std::mem::take(&mut constants[k]);
            if !self.take(of(&self.best, wave64, &lanes, constants)) {
                constants[k] = old;
            }
        }
        for (lane, k) in (0..lanes.len()).flat_map(|l| (0..3).map(move |k| (l, k))) {
            let old = std::mem::take(&mut lanes[lane][k]);
            if !self.take(of(&self.best, wave64, &lanes, constants)) {
                lanes[lane][k] = old;
            }
        }
    }

    fn statements(&mut self) {
        let mut n = 0;
        while let Some(len) = self.len(n) {
            let mut size = len;
            while size > 0 {
                let mut start = 0;
                while let Some(len) = self.len(n).filter(|len| start < *len) {
                    if !self.edit(n, |l| drop(l.drain(start..len.min(start + size)))) {
                        start += size;
                    }
                }
                size /= 2;
            }
            n += 1;
        }
    }

    fn simpler(&mut self) {
        let mut n = 0;
        while self.len(n).is_some() {
            let mut at = 0;
            while let Some(s) = list(&mut self.best.body, &mut { n }).and_then(|l| l.get(at).cloned()) {
                if !simpler(&s).into_iter().any(|with| self.edit(n, |l| drop(l.splice(at..at + 1, with)))) {
                    at += 1;
                }
            }
            n += 1;
        }
    }
}

/// The features of `seed`'s program a failure needs: each feature on, in
/// turn, off where the program the seed then makes still fails, by at most
/// `tests` calls of `fails`; the features left and their program. The
/// generator's coarsest choices reduced, as Hypothesis reduces the choices
/// a test made: every program on the way is one the generator makes.
pub(super) fn fewer_features(seed: u64, tests: usize, fails: &mut dyn FnMut(&Case) -> bool) -> (Features, Case) {
    let mut kept = features(seed);
    let mut best = generate_with(seed, kept);
    let on: Vec<u64> = FEATURES.iter().map(|(_, f)| *f).filter(|f| kept.on(*f)).take(tests).collect();
    for feature in on {
        let fewer = Features(kept.0 & !feature);
        if !fewer.makes_instructions() {
            continue;
        }
        let candidate = generate_with(seed, fewer);
        if valid(&candidate.body) && fails(&candidate) {
            (kept, best) = (fewer, candidate);
        }
    }
    (kept, best)
}

/// The least of `case` that `fails` still holds of, by at most `tests`
/// calls of it; none where it does not hold of `case` itself.
pub(super) fn reduce(case: &Case, tests: usize, fails: &mut dyn FnMut(&Case) -> bool) -> Option<Case> {
    if !fails(case) {
        return None;
    }
    let mut r = Reducer { best: case.clone(), left: tests, fails };
    loop {
        let before = r.best.clone();
        r.dispatch();
        r.statements();
        r.simpler();
        if r.best == before || r.left == 0 {
            return Some(r.best);
        }
    }
}

mod tests {
    use super::*;
    use crate::emit::difftest::r#gen::{Rng, generate};

    /// Every statement of the tree, parents first.
    fn walk<'a>(body: &'a [Stmt], out: &mut Vec<&'a Stmt>) {
        for s in body {
            out.push(s);
            match s {
                Stmt::If { then, els, .. } => {
                    walk(then, out);
                    walk(els.as_deref().unwrap_or(&[]), out);
                }
                Stmt::Branch { then, els, .. } => {
                    walk(then, out);
                    walk(els, out);
                }
                Stmt::Repeat { body, .. } | Stmt::While { body, .. } => walk(body, out),
                _ => {}
            }
        }
    }

    fn ops(case: &Case) -> Vec<&'static str> {
        let mut all = Vec::new();
        walk(&case.body, &mut all);
        all.iter().filter_map(|s| if let Stmt::Op(i) = s { Some(i.op) } else { None }).collect()
    }

    /// Fails where a legacy product comes after a scalar sum.
    fn product_after_sum(case: &Case) -> bool {
        let ops = ops(case);
        ops.iter().position(|o| *o == "s_add_u32").is_some_and(|at| ops[at..].contains(&"v_mul_legacy_f32"))
    }

    /// The program of `seed` with the two instructions put in at places
    /// the seed picks, any depth.
    fn planted(seed: u64) -> Case {
        let mut case = generate(seed);
        let mut rng = Rng::new(seed);
        let v = |n| Src::V(n);
        for (op, dst, src) in [("s_add_u32", 17, vec![Src::S(1), Src::S(18)]), ("v_mul_legacy_f32", 3, vec![v(1), v(2)])] {
            let mut lists = 0;
            while list(&mut case.body, &mut { lists }).is_some() {
                lists += 1;
            }
            // (the sum in the first half of the lists, the product in a list behind it or its own)
            let n = if op == "s_add_u32" { rng.below(lists as u32 / 2 + 1) } else { lists as u32 / 2 + rng.below(lists as u32 - lists as u32 / 2) };
            let l = list(&mut case.body, &mut { n as usize }).expect("counted");
            let at = if op == "s_add_u32" { 0 } else { l.len() };
            l.insert(at, Stmt::Op(Inst { op, dst, src }));
        }
        case
    }

    #[test]
    fn two_instructions_are_left_of_a_program_that_fails_by_two() {
        let (mut reduced, mut sizes) = (0, (0, 0));
        for seed in 0..60 {
            let case = planted(seed);
            if !product_after_sum(&case) {
                continue;
            }
            let mut tests = 0;
            let least = reduce(&case, 4000, &mut |c| {
                tests += 1;
                product_after_sum(c)
            });
            let least = least.expect("it fails");
            // (the two planted, or others of their names the program had)
            let left: Vec<(&str, &[Src])> = least.body.iter().filter_map(|s| if let Stmt::Op(i) = s { Some((i.op, &i.src[..])) } else { None }).collect();
            let zero = [Src::Imm(0); 2];
            assert_eq!(left, [("s_add_u32", &zero[..]), ("v_mul_legacy_f32", &zero[..])], "seed {seed}");
            assert_eq!(least.body.len(), 2, "seed {seed}");
            assert!(tests <= 4001, "seed {seed}: {tests} tests");
            // The same again: the same.
            assert_eq!(reduce(&case, 4000, &mut product_after_sum), Some(least), "seed {seed}");
            let mut all = Vec::new();
            walk(&case.body, &mut all);
            sizes = (sizes.0 + all.len(), sizes.1 + 2);
            reduced += 1;
        }
        assert!(reduced > 30 && sizes.0 > 10 * sizes.1, "{reduced} programs, {sizes:?} statements");
    }

    #[test]
    fn the_result_fails_whatever_the_tests_allowed() {
        let case = planted(3);
        assert!(product_after_sum(&case));
        for allowed in [0, 1, 2, 5, 17, 60] {
            let mut tests = 0;
            let least = reduce(&case, allowed, &mut |c| {
                tests += 1;
                product_after_sum(c)
            });
            assert!(product_after_sum(&least.expect("it fails")));
            assert!(tests <= allowed + 1);
        }
        assert_eq!(reduce(&case, 100, &mut |_| false), None);
    }

    /// A test that holds of an arbitrary set of programs: whatever comes
    /// back is of the set.
    #[test]
    fn the_result_fails_by_a_test_without_a_shape() {
        for seed in 0..40 {
            let case = generate(seed);
            let digest = |c: &Case| format!("{c:?}").bytes().fold(seed, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01B3));
            let start = digest(&case);
            let mut fails = |c: &Case| *c == case || digest(c) % 3 == start % 3;
            let least = reduce(&case, 300, &mut fails).expect("it fails");
            assert!(fails(&least), "seed {seed}");
        }
    }

    /// The features left are those the failure needs, and their program fails.
    #[test]
    fn a_failure_keeps_the_features_it_needs() {
        use crate::emit::difftest::r#gen::{FUSED, SWARM, has};
        let fused = |c: &Case| has(&c.body, |o| o.class() == FUSED);
        let mut fewer = 0;
        for seed in (SWARM..SWARM + 200).filter(|&s| fused(&generate(s))).take(20) {
            let mut tests = 0;
            let (kept, made) = fewer_features(seed, FEATURES.len(), &mut |c| {
                tests += 1;
                fused(c)
            });
            assert!(fused(&made) && kept.on(FUSED) && made == generate_with(seed, kept), "seed {seed:#x}");
            assert!(tests <= FEATURES.len(), "seed {seed:#x}: {tests} tests");
            fewer += usize::from(kept != features(seed));
        }
        assert!(fewer >= 15, "{fewer} of 20 lost a feature");
    }

    #[test]
    fn regions_are_left_where_the_failure_needs_them() {
        // Fails where a loop lanes leave holds a branch over a mask.
        let nested = |c: &Case| {
            let mut all = Vec::new();
            walk(&c.body, &mut all);
            all.iter().any(|s| matches!(s, Stmt::While { body, .. } if body.iter().any(|s| matches!(s, Stmt::If { shape: Shape::If, .. }))))
        };
        let text = "repeat 3 {\n  while v4 & 7 {\n    v_add_f32 v1, v2, v3\n    break v_cmp_lt_u32 v1, v2\n    if v_cmp_gt_f32 v1, 0x3f800000 {\n      reload v2\n    } else {\n      reload v5\n    }\n    branch s_cmp_eq_u32 s0, s1 {\n      reload v3\n    }\n  }\n}\nstore v1, 0\n";
        let case = crate::emit::difftest::text::File::parse(text).expect("a program").case;
        let least = reduce(&case, 1000, &mut |c| nested(c)).expect("it fails");
        assert_eq!(crate::emit::difftest::text::program(&least), "wave 32\nthreads 64\nwhile v4 & 0 {\n  if v_cmp_gt_f32 0, 0 {\n  }\n}\n");
    }

    #[test]
    fn the_dispatch_is_left_as_the_failure_needs_it() {
        let lanes: Vec<[u32; 3]> = (0..64).map(|l| [l, if l == 37 { 0x7FC0_0000 } else { l * 3 }, 9]).collect();
        let case = Case { input: Some(Input { constants: [4, 5, 6, 7], lanes }), wave64: true, ..generate(1) };
        // One lane's value and one constant.
        let one = |c: &Case| c.input.as_ref().is_some_and(|i| i.constants[1] != 0 && i.lanes.iter().any(|l| l[1] == 0x7FC0_0000));
        let least = reduce(&case, 2000, &mut |c| one(c)).expect("it fails");
        assert_eq!((least.threads, least.wave64, least.input), (1, false, Some(Input { constants: [0, 5, 0, 0], lanes: vec![[0, 0x7FC0_0000, 0]] })));
        // Two lanes, in their order, in a wave of 64.
        let two = |c: &Case| c.wave64 && c.input.as_ref().is_some_and(|i| i.lanes.iter().position(|l| l[0] == 5).is_some_and(|at| i.lanes[at..].iter().any(|l| l[0] == 7)));
        let least = reduce(&case, 2000, &mut |c| two(c)).expect("it fails");
        let lanes = vec![[5, 0, 0], [7, 0, 0]];
        assert_eq!((least.threads, least.wave64, least.input), (2, true, Some(Input { constants: [0; 4], lanes })));
    }
}
