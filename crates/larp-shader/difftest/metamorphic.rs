//! Metamorphic tests of the translator: of a program P, a program T(P)
//! that stores the same, bit for bit, in every thread on every dispatch
//! ([`variant`]), made by transformations of the tree of `gen.rs`, each
//! only where its precondition holds:
//!
//! - `rename`: `v1` and `v4`, `v2` and `v5`, `v3` and `v6` swapped
//!   everywhere, the stores' sources included: the start gives each pair
//!   the same dwords.
//! - `reorder`: statements one after the other that touch nothing in
//!   common (a register, VCC, SCC, a column of the output) in another order.
//! - `dead`: statements of P under a uniform branch whose compare never
//!   holds, of a root constant the translator cannot know (`s_bitcmp1_b32
//!   0, s1`: a bit of 0).
//! - `dead-loop`: statements of P in a loop lanes leave that runs no round
//!   (`v1 & 0` rounds).
//! - `split`: a vector instruction that reads no flag and no other lane, on
//!   both sides of a masked region: each lane runs it once.
//! - `wrap`: statements under a uniform branch whose compare always holds
//!   (`s_bitcmp0_b32 0, s1`), in a uniform loop of one round, or in a masked
//!   region of every lane without branches (with branches, a wave with no
//!   lane would skip its scalar instructions).
//!
//! A transformation that writes VCC or SCC is made only where P writes the
//! flag again before reading it ([`dead`]); none may make a scalar the
//! wave's alone (`gen.rs` `alike`), and the tree must be one `gen.rs` takes.
//!
//! Not used, for they are not exact: `x + 0` (-0 + +0 is +0), a float
//! operation's operands in the other order (which NaN comes out; and
//! `v_min_f32`/`v_max_f32` of two NaNs, finding N2), `x * 1` (a signalling
//! NaN comes out quiet).

use super::super::r#gen::{Case, Form, Inst, OPS, Rng, SCRATCH, Shape, Src, Stmt, alike, base, entry, hollow, valid};

pub(super) const KINDS: [&str; 6] = ["rename", "reorder", "dead", "dead-loop", "split", "wrap"];

/// Variant `n` of `case`: one to three transformations, each of a kind and
/// at a place drawn from the seed and `n`; none where no precondition held.
pub(super) fn variant(case: &Case, n: u64) -> Option<(Case, Vec<&'static str>)> {
    let mut rng = Rng::new(case.seed ^ 0x4D45_5441_4D4F_5250 ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let mut t = case.clone();
    let mut done = Vec::new();
    for _ in 0..1 + rng.below(3) {
        let kind = rng.pick(&KINDS);
        if let Some(next) = (0..8).find_map(|_| transform(&t, kind, &mut rng).filter(|next| keeps(&t, next))) {
            t = next;
            done.push(kind);
        }
    }
    (!done.is_empty()).then_some((t, done))
}

/// What the judge holds the same of P and T(P): a tree `gen.rs` takes,
/// which reads a scalar of the wave and branches over nothing where P does.
fn keeps(before: &Case, after: &Case) -> bool {
    after != before && valid(&after.body) && alike(&after.body) == alike(&before.body) && hollow(&after.body) == hollow(&before.body)
}

fn transform(case: &Case, kind: &str, rng: &mut Rng) -> Option<Case> {
    let mut t = case.clone();
    if kind == "rename" {
        rename(&mut t.body, rng);
        return Some(t);
    }
    let donors = donors(&case.body);
    let n = rng.below(count(&t.body) as u32) as usize;
    let top = n == 0;
    let list = nth(&mut t.body, &mut { n })?;
    match kind {
        "reorder" => reorder(list, rng)?,
        "dead" => dead_branch(list, top, &donors, rng)?,
        "dead-loop" => dead_loop(list, top, &donors, rng)?,
        "split" => split(list, top, rng)?,
        _ => wrap(list, top, rng)?,
    }
    Some(t)
}

fn inner(s: &mut Stmt) -> Vec<&mut Vec<Stmt>> {
    match s {
        Stmt::If { then, els, .. } => std::iter::once(then).chain(els).collect(),
        Stmt::Branch { then, els, .. } => vec![then, els],
        Stmt::Repeat { body, .. } | Stmt::While { body, .. } => vec![body],
        _ => Vec::new(),
    }
}

fn lists(s: &Stmt) -> Vec<&[Stmt]> {
    match s {
        Stmt::If { then, els, .. } => std::iter::once(&then[..]).chain(els.as_deref()).collect(),
        Stmt::Branch { then, els, .. } => vec![then, els],
        Stmt::Repeat { body, .. } | Stmt::While { body, .. } => vec![body],
        _ => Vec::new(),
    }
}

/// The lists of the tree.
fn count(body: &[Stmt]) -> usize {
    1 + body.iter().flat_map(lists).map(count).sum::<usize>()
}

/// List `n` of the tree, parents before their children.
fn nth<'a>(body: &'a mut Vec<Stmt>, n: &mut usize) -> Option<&'a mut Vec<Stmt>> {
    if *n == 0 {
        return Some(body);
    }
    *n -= 1;
    body.iter_mut().flat_map(inner).find_map(|l| nth(l, n))
}

/// The statements of the tree but breaks, which only a loop's own list may hold.
fn donors(body: &[Stmt]) -> Vec<Stmt> {
    body.iter().filter(|s| !matches!(s, Stmt::Break(_))).flat_map(|s| std::iter::once(s.clone()).chain(lists(s).into_iter().flat_map(donors))).collect()
}

fn some(donors: &[Stmt], rng: &mut Rng) -> Vec<Stmt> {
    (0..1 + rng.below(3)).map(|_| donors[rng.below(donors.len() as u32) as usize].clone()).collect()
}

fn swap(pairs: u32, n: u8) -> u8 {
    match n {
        1..=3 if pairs >> (n - 1) & 1 != 0 => n + 3,
        4..=6 if pairs >> (n - 4) & 1 != 0 => n - 3,
        n => n,
    }
}

fn rename(body: &mut [Stmt], rng: &mut Rng) {
    let pairs = 1 + rng.below(7);
    rename_list(body, pairs);
}

fn rename_list(body: &mut [Stmt], pairs: u32) {
    let v = |n: &mut u8| *n = swap(pairs, *n);
    let inst = |i: &mut Inst| {
        if entry(i.op).and_then(|o| o.dst()) == Some('v') {
            v(&mut i.dst);
        }
        i.src.iter_mut().for_each(|s| src(s, pairs));
    };
    for s in body {
        match s {
            Stmt::Op(i) | Stmt::Break(i) => inst(i),
            Stmt::Load { dst, index, .. } => {
                v(dst);
                v(index);
            }
            Stmt::Reload { dst } => v(dst),
            Stmt::Uniform { .. } => {}
            Stmt::Store { src: s, .. } => src(s, pairs),
            Stmt::If { cmp, then, els, .. } => {
                inst(cmp);
                rename_list(then, pairs);
                rename_list(els.as_deref_mut().unwrap_or(&mut []), pairs);
            }
            Stmt::Branch { cmp, then, els } => {
                inst(cmp);
                rename_list(then, pairs);
                rename_list(els, pairs);
            }
            Stmt::Repeat { body, .. } => rename_list(body, pairs),
            Stmt::While { count, body, .. } => {
                v(count);
                rename_list(body, pairs);
            }
        }
    }
}

fn src(s: &mut Src, pairs: u32) {
    if let Src::V(n) = s {
        *n = swap(pairs, *n);
    }
}

/// What a statement reads or writes, of what another may.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Res {
    V(u8),
    S(u8),
    Vcc,
    Scc,
    Column(u8),
}

struct Effects {
    reads: Vec<Res>,
    writes: Vec<Res>,
}

impl Effects {
    fn conflicts(&self, later: &Effects) -> bool {
        let meets = |a: &[Res], b: &[Res]| a.iter().any(|r| b.contains(r));
        meets(&self.writes, &later.reads) || meets(&self.writes, &later.writes) || meets(&self.reads, &later.writes)
    }
}

fn read(s: Src) -> Option<Res> {
    match s {
        Src::V(n) => Some(Res::V(n)),
        Src::S(n) => Some(Res::S(n)),
        Src::Imm(_) => None,
    }
}

/// A statement without a region and what it touches; none for a region.
fn effects(s: &Stmt) -> Option<Effects> {
    let (reads, writes) = match s {
        Stmt::Op(i) => {
            let o = entry(i.op).expect("an instruction of OPS");
            let mut reads: Vec<Res> = i.src.iter().filter_map(|&s| read(s)).collect();
            let mut writes = Vec::new();
            let name = base(i.op);
            // (a partial write keeps the rest of the register: `v_cvt_f16_f32` its high half)
            if o.reads_dst() {
                reads.push(Res::S(i.dst));
            }
            if matches!(name, "v_mac_f32" | "v_fmac_f32" | "v_cvt_f16_f32") {
                reads.push(Res::V(i.dst));
            }
            if o.reads_scc() {
                reads.push(Res::Scc);
            }
            if name == "v_cndmask_b32" {
                reads.push(Res::Vcc);
            }
            match o.dst() {
                Some('v') => writes.push(Res::V(i.dst)),
                Some(_) => writes.push(Res::S(i.dst)),
                None => {}
            }
            if o.form == Form::Vopc {
                writes.push(Res::Vcc);
            }
            if o.writes_scc() {
                writes.push(Res::Scc);
            }
            (reads, writes)
        }
        Stmt::Load { dst, index, .. } => (vec![Res::V(*index)], vec![Res::V(*dst)]),
        Stmt::Reload { dst } => (vec![Res::Column(SCRATCH)], vec![Res::V(*dst)]),
        Stmt::Store { src, column } => (read(*src).into_iter().collect(), vec![Res::Column(*column)]),
        _ => return None,
    };
    Some(Effects { reads, writes })
}

/// The runs of two statements at least without a region.
fn runs(list: &[Stmt]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    for at in 0..=list.len() {
        if at == list.len() || effects(&list[at]).is_none() {
            if at - start >= 2 {
                out.push((start, at));
            }
            start = at + 1;
        }
    }
    out
}

fn reorder(list: &mut Vec<Stmt>, rng: &mut Rng) -> Option<()> {
    let runs = runs(list);
    if runs.is_empty() {
        return None;
    }
    let (a, b) = rng.pick(&runs);
    let run = list[a..b].to_vec();
    let fx: Vec<Effects> = run.iter().map(|s| effects(s).expect("no region")).collect();
    let mut placed = vec![false; run.len()];
    let mut order = Vec::new();
    while order.len() < run.len() {
        let ready: Vec<usize> = (0..run.len()).filter(|&j| !placed[j] && (0..j).all(|i| placed[i] || !fx[i].conflicts(&fx[j]))).collect();
        let j = rng.pick(&ready);
        placed[j] = true;
        order.push(j);
    }
    list.splice(a..b, order.into_iter().map(|j| run[j].clone()));
    Some(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Flag {
    Vcc,
    Scc,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
}

/// The first access a statement makes to `flag` on its way in: a region
/// that may skip its lists and touches the flag in them is taken to read it.
fn first(s: &Stmt, flag: Flag) -> Option<Access> {
    let touches = |l: &[Stmt]| l.iter().any(|s| first(s, flag).is_some());
    let any = |ls: Vec<&[Stmt]>| ls.into_iter().any(touches).then_some(Access::Read);
    let list = |l: &[Stmt]| l.iter().find_map(|s| first(s, flag));
    match (s, flag) {
        (Stmt::Op(i), _) => {
            let o = entry(i.op).expect("an instruction of OPS");
            let (reads, writes) = match flag {
                Flag::Scc => (o.reads_scc(), o.writes_scc()),
                Flag::Vcc => (base(i.op) == "v_cndmask_b32", o.form == Form::Vopc),
            };
            if reads {
                Some(Access::Read)
            } else {
                writes.then_some(Access::Write)
            }
        }
        (Stmt::Load { .. } | Stmt::Reload { .. } | Stmt::Store { .. } | Stmt::Uniform { .. }, _) => None,
        // (a vector compare, then the mask operations)
        (Stmt::If { .. } | Stmt::Break(_) | Stmt::While { last: false, .. }, _) => Some(Access::Write),
        (Stmt::Branch { .. }, Flag::Scc) => Some(Access::Write),
        (Stmt::Branch { then, els, .. }, Flag::Vcc) => any(vec![then, els]),
        (Stmt::Repeat { body, .. }, Flag::Scc) | (Stmt::While { last: true, body, .. }, _) => list(body).or(Some(Access::Write)),
        (Stmt::Repeat { body, .. }, Flag::Vcc) => any(vec![body]),
    }
}

/// Whether `flag` is written again before it is read from place `at` of the
/// list on; at the end of a list but the program's, it is taken to be read.
fn dead(list: &[Stmt], at: usize, flag: Flag, top: bool) -> bool {
    match list[at..].iter().find_map(|s| first(s, flag)) {
        Some(access) => access == Access::Write,
        None => top,
    }
}

fn places(list: &[Stmt], top: bool, flags: &[Flag]) -> Vec<usize> {
    (0..=list.len()).filter(|&at| flags.iter().all(|&f| dead(list, at, f, top))).collect()
}

fn root(rng: &mut Rng) -> Src {
    Src::S(rng.below(4) as u8)
}

/// A scalar compare of a root constant that never holds.
fn never(rng: &mut Rng) -> Inst {
    let s = root(rng);
    let (op, src) = rng.pick(&[("s_bitcmp1_b32", [Src::Imm(0), s]), ("s_cmp_lt_u32", [s, Src::Imm(0)]), ("s_cmp_gt_u32", [s, Src::Imm(0xFFFF_FFFF)])]);
    Inst { op, dst: 0, src: src.to_vec() }
}

/// A scalar compare of a root constant that always holds.
fn always(rng: &mut Rng) -> Inst {
    let s = root(rng);
    let (op, src) = rng.pick(&[("s_bitcmp0_b32", [Src::Imm(0), s]), ("s_cmp_ge_u32", [s, Src::Imm(0)]), ("s_cmp_le_u32", [s, Src::Imm(0xFFFF_FFFF)])]);
    Inst { op, dst: 0, src: src.to_vec() }
}

fn vgpr(rng: &mut Rng) -> u8 {
    1 + rng.below(8) as u8
}

fn dead_branch(list: &mut Vec<Stmt>, top: bool, donors: &[Stmt], rng: &mut Rng) -> Option<()> {
    let at = *pick(&places(list, top, &[Flag::Scc]), rng)?;
    list.insert(at, Stmt::Branch { cmp: never(rng), then: some(donors, rng), els: Vec::new() });
    Some(())
}

fn dead_loop(list: &mut Vec<Stmt>, top: bool, donors: &[Stmt], rng: &mut Rng) -> Option<()> {
    let at = *pick(&places(list, top, &[Flag::Scc, Flag::Vcc]), rng)?;
    list.insert(at, Stmt::While { count: vgpr(rng), mask: 0, last: false, body: some(donors, rng) });
    Some(())
}

/// A vector instruction each lane may run apart from the others: it reads
/// no flag and no other lane.
fn per_lane(s: &Stmt) -> bool {
    let Stmt::Op(i) = s else { return false };
    let o = entry(i.op).expect("an instruction of OPS");
    matches!(o.form, Form::Vop1 | Form::Vop2 | Form::Vop3) && o.dst() == Some('v') && !matches!(base(i.op), "v_cndmask_b32" | "v_readfirstlane_b32")
}

fn split(list: &mut [Stmt], top: bool, rng: &mut Rng) -> Option<()> {
    let at: Vec<usize> = (0..list.len()).filter(|&k| per_lane(&list[k]) && dead(list, k, Flag::Scc, top) && dead(list, k, Flag::Vcc, top)).collect();
    let at = *pick(&at, rng)?;
    let compares: Vec<&str> = OPS.iter().filter(|o| o.form == Form::Vopc).map(|o| o.name).collect();
    let cmp = Inst { op: rng.pick(&compares), dst: 0, src: vec![Src::V(vgpr(rng)), Src::V(vgpr(rng))] };
    let shape = rng.pick(&[Shape::Mask, Shape::If, Shape::Flip]);
    let x = list[at].clone();
    list[at] = Stmt::If { cmp, shape, then: vec![x.clone()], els: Some(vec![x]) };
    Some(())
}

fn wrap(list: &mut Vec<Stmt>, top: bool, rng: &mut Rng) -> Option<()> {
    if list.is_empty() {
        return None;
    }
    let a = rng.below(list.len() as u32) as usize;
    let b = a + 1 + rng.below((list.len() - a).min(4) as u32) as usize;
    let run: Vec<Stmt> = list[a..b].to_vec();
    let s = match rng.below(3) {
        0 if dead(list, a, Flag::Scc, top) => Stmt::Branch { cmp: always(rng), then: run, els: Vec::new() },
        1 if dead(list, b, Flag::Scc, top) => Stmt::Repeat { trips: 1, body: run },
        2 if dead(list, a, Flag::Scc, top) && dead(list, a, Flag::Vcc, top) => {
            let cmp = Inst { op: "v_cmp_le_u32", dst: 0, src: vec![Src::Imm(0), Src::V(vgpr(rng))] };
            Stmt::If { cmp, shape: Shape::Mask, then: run, els: None }
        }
        _ => return None,
    };
    list.splice(a..b, [s]);
    Some(())
}

fn pick<'a, T>(of: &'a [T], rng: &mut Rng) -> Option<&'a T> {
    (!of.is_empty()).then(|| &of[rng.below(of.len() as u32) as usize])
}

mod tests {
    use super::super::super::r#gen::{SWARM, generate};
    use super::super::super::text::{File, program};
    use super::super::{Agree, Disagree, Known, consoles, hosts, judge};
    use super::*;

    fn body(text: &str) -> Vec<Stmt> {
        File::parse(text).expect("a program").case.body
    }

    /// A flag is dead where it is written before it is read, in the list or
    /// in what a region does first; a list's end is the program's only.
    #[test]
    fn a_flag_is_dead_where_it_is_written_before_it_is_read() {
        let scc = body("s_cmp_eq_u32 s0, s1\ns_cselect_b32 s16, 1, 2\ns_add_u32 s17, s0, s1\nstore s16, 8");
        assert_eq!(places(&scc, true, &[Flag::Scc]), [0, 2, 3, 4]);
        assert_eq!(places(&scc, false, &[Flag::Scc]), [0, 2]);
        let vcc = body("v_cmp_lt_u32 v1, v2\nv_cndmask_b32 v3, v1, v2\nrepeat 2 {\n  v_cndmask_b32 v4, v1, v2\n}\nif v_cmp_lt_u32 v1, v2 {\n  v_mov_b32 v5, 1\n}");
        assert_eq!(places(&vcc, true, &[Flag::Vcc]), [0, 3, 4]);
        let looped = body("loop v1 & 3 {\n  s_cselect_b32 s16, 1, 2\n}\nwhile v1 & 3 {\n  s_cselect_b32 s16, 1, 2\n}");
        assert_eq!(places(&looped, true, &[Flag::Scc]), [1, 2]);
    }

    /// Statements that touch the same register or flag keep their order.
    #[test]
    fn a_reorder_keeps_what_depends_on_what() {
        let list = body("v_add_nc_u32 v1, v2, v3\nv_add_nc_u32 v4, v1, 1\nv_cmp_lt_u32 v5, v6\nv_cndmask_b32 v7, v5, v6\nstore v4, 3\nstore v7, 6");
        let mut moved = 0;
        for seed in 0..64 {
            let mut l = list.clone();
            reorder(&mut l, &mut Rng::new(seed));
            let at = |s: &Stmt| l.iter().position(|x| x == s).expect("there");
            assert!(at(&list[0]) < at(&list[1]) && at(&list[1]) < at(&list[4]), "seed {seed}");
            assert!(at(&list[2]) < at(&list[3]) && at(&list[3]) < at(&list[5]), "seed {seed}");
            moved += usize::from(l != list);
        }
        assert!(moved > 32, "{moved} orders of 64 moved a statement");
    }

    /// Every transformation is made, and the console stores of T(P) what it
    /// stores of P: the transformations are exact.
    #[test]
    fn every_transformation_keeps_what_the_console_stores() {
        let mut made = std::collections::BTreeMap::new();
        for seed in (0..80).chain(SWARM..SWARM + 80) {
            let case = generate(seed);
            let want = consoles(&case);
            for n in 0..6 {
                let Some((t, kinds)) = variant(&case, n) else { continue };
                assert!(consoles(&t) == want, "seed {seed:#x} variant {n} ({kinds:?}):\n{}", program(&t));
                kinds.iter().for_each(|k| *made.entry(*k).or_insert(0) += 1);
            }
        }
        for kind in KINDS {
            assert!(made.get(kind).is_some_and(|&n| n > 20), "{kind} made {:?} times", made.get(kind));
        }
    }

    /// The translation of T(P) stores what the console stores where P's
    /// does, and what P's translation stores.
    #[test]
    fn variants_match_the_console_and_their_programs() {
        for seed in (0..30).chain(SWARM..SWARM + 30) {
            let case = generate(seed);
            let p = judge(&case).outcome;
            for n in 0..3 {
                let Some((t, kinds)) = variant(&case, n) else { continue };
                let now = judge(&t).outcome;
                assert!(matches!(p, Disagree(..)) || !matches!(now, Disagree(..)), "seed {seed:#x} variant {n} ({kinds:?}): {now}");
                if matches!(p, Agree | Known(_)) && matches!(now, Agree | Known(_)) {
                    assert_ne!(hosts(&case, &t), "differs", "seed {seed:#x} variant {n} ({kinds:?})");
                }
            }
        }
    }
}
