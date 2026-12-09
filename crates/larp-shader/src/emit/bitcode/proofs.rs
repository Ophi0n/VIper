//! What is certain of a 32-bit float in a module ([`Fact`]), and the legacy products
//! whose zero tests that makes unnecessary (`LARP_LEGACY_MUL_PROOFS`; `lower.rs`
//! `legacy_mul`).
//!
//! A legacy product is +0 where a factor is zero and the plain product elsewhere: the
//! lowering writes the product, a test of the factors against zero and a select. The
//! test of a factor is unnecessary where that factor is never zero, and where the plain
//! product is +0 whenever it is: both factors with their sign bit clear and the other
//! one finite ([`tests`]). Anything else keeps its test: `-0 x 5` is -0 and `0 x inf` is
//! NaN where the legacy product is +0.
//!
//! The host is taken to add and multiply as IEEE 754 does, rounding to nearest, and to
//! treat denormals one way in every operation: it may read a denormal operand as the
//! zero of its sign and write a denormal result as the zero of its sign. So a denormal
//! counts here both as a zero and as a number that is not one ("tiny": a zero or a
//! denormal). What the compare of a zero test and the product read differently of one
//! denormal is not covered, here or by the single compare `legacy_mul` already writes
//! for a constant factor.
//!
//! Facts go forward through the blocks in reverse postorder, so a value that goes
//! round a loop is unknown, as is everything no rule below is certain of: loads,
//! inputs, fused products, roots, flagged arithmetic.
//!
//! `LARP_FAST_LEGACY_MUL=guarded` comes after the proofs and proves nothing: it takes
//! the plain product wherever no factor comes from an operation that makes an infinity
//! of finite numbers (`Module::from_inf_source`), which is not exact.

use std::collections::HashSet;

use super::*;

const TINY: f32 = f32::MIN_POSITIVE;
const INF: f32 = f32::INFINITY;

/// What a 32-bit float may be: a NaN where `nan`, else a number from `lo` to `hi`
/// (neither a denormal), and of the negative tiny ones (-0, a negative denormal) only
/// where `neg_tiny`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fact {
    lo: f32,
    hi: f32,
    nan: bool,
    neg_tiny: bool,
}

impl Fact {
    pub const UNKNOWN: Fact = Fact { lo: -INF, hi: INF, nan: true, neg_tiny: true };

    /// The numbers from `lo` to `hi`. A bound among the denormals moves out, to zero or
    /// to the least normal, so that the range holds every denormal of that sign with its
    /// zero; a negative one says there are negative tiny values.
    fn new(lo: f32, hi: f32, nan: bool, neg_tiny: bool) -> Fact {
        let out = |x: f32, down: bool| match (x.abs() < TINY, x != 0.0 && (x < 0.0) == down) {
            (false, _) => x,
            (true, false) => 0.0,
            (true, true) if down => -TINY,
            (true, true) => TINY,
        };
        let denormal = |x: f32| x < 0.0 && x > -TINY;
        let (neg_tiny, lo, hi) = (neg_tiny || denormal(lo) || denormal(hi), out(lo, true), out(hi, false));
        Fact { lo, hi, nan, neg_tiny: neg_tiny && lo <= 0.0 && hi >= 0.0 }
    }

    /// The float of these bits.
    fn of(bits: u32) -> Fact {
        let x = f32::from_bits(bits);
        if x.is_nan() {
            return Fact::UNKNOWN;
        }
        Fact::new(x, x, false, x.is_sign_negative())
    }

    /// May be a zero or a denormal.
    fn tiny(self) -> bool {
        self.lo <= 0.0 && self.hi >= 0.0
    }

    /// Its sign bit is clear wherever it is a number.
    fn clean(self) -> bool {
        self.lo >= 0.0 && !self.neg_tiny
    }

    fn infinite(self) -> bool {
        self.lo == -INF || self.hi == INF
    }

    /// A number, and not an infinite one.
    fn finite(self) -> bool {
        !self.nan && !self.infinite()
    }

    /// Either value.
    fn join(self, o: Fact) -> Fact {
        Fact { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi), nan: self.nan || o.nan, neg_tiny: self.neg_tiny || o.neg_tiny }
    }

    fn abs(self) -> Fact {
        let (a, b) = (self.lo.abs(), self.hi.abs());
        Fact { lo: if self.tiny() { 0.0 } else { a.min(b) }, hi: a.max(b), nan: self.nan, neg_tiny: false }
    }

    /// The sum: -0 only of two -0, and a negative denormal only where the least sum is
    /// below zero (a term that may be one has a bound below zero).
    fn add(self, o: Fact) -> Fact {
        // (an infinity of each sign: a NaN)
        if (self.lo + o.hi).is_nan() || (self.hi + o.lo).is_nan() {
            return Fact::UNKNOWN;
        }
        let lo = self.lo + o.lo;
        Fact::new(lo, self.hi + o.hi, self.nan || o.nan, lo < 0.0 || self.neg_tiny && o.neg_tiny)
    }

    /// The difference: the sum with the other's opposite, which is -0 of +0.
    fn sub(self, o: Fact) -> Fact {
        self.add(Fact { lo: -o.hi, hi: -o.lo, nan: o.nan, neg_tiny: o.tiny() })
    }

    /// The product of two values: its bounds are those of the four products of the
    /// factors' bounds (rounding keeps order), its sign bit is set where the factors'
    /// differ.
    fn mul(self, o: Fact) -> Fact {
        // (zero by an infinity: a NaN)
        if self.tiny() && o.infinite() || o.tiny() && self.infinite() {
            return Fact::UNKNOWN;
        }
        let corners = [self.lo * o.lo, self.lo * o.hi, self.hi * o.lo, self.hi * o.hi];
        let (lo, hi) = corners.iter().fold((INF, -INF), |(lo, hi), &c| (lo.min(c), hi.max(c)));
        let negative = |f: Fact| f.lo < 0.0 || f.neg_tiny;
        let neg_tiny = negative(self) && o.hi >= 0.0 || negative(o) && self.hi >= 0.0;
        Fact::new(lo, hi, self.nan || o.nan, neg_tiny)
    }

    /// The product of a value by itself: never below +0.
    fn square(self) -> Fact {
        let a = self.abs();
        Fact::new(a.lo * a.lo, a.hi * a.hi, self.nan, false)
    }

    /// DXIL's FMax (`max`) or FMin: the number where one operand is a NaN, and of zeros
    /// of both signs either (the fix-up of `lower.rs` `max_min` picks one of them).
    fn max_min(self, o: Fact, max: bool) -> Fact {
        // The bound a NaN on one side leaves to the other side alone.
        let alone = |a: f32, b: f32, both: f32, either: f32| match (self.nan, o.nan) {
            (false, false) => both,
            (true, false) => b,
            (false, true) => a,
            (true, true) => either,
        };
        let (least, most) = (self.lo.min(o.lo), self.hi.max(o.hi));
        let (lo, hi) = match max {
            true => (alone(self.lo, o.lo, self.lo.max(o.lo), least), most),
            false => (least, alone(self.hi, o.hi, self.hi.min(o.hi), most)),
        };
        Fact::new(lo, hi, self.nan && o.nan, self.neg_tiny || o.neg_tiny)
    }

    /// DXIL's Saturate: from 0 to 1, 0 of a NaN. Which zero it gives of -0, of a NaN and
    /// of a negative number is the host's: +0 for certain only of what is [`Self::clean`].
    fn saturate(self) -> Fact {
        let lo = if self.nan { 0.0 } else { self.lo.clamp(0.0, 1.0) };
        Fact::new(lo, self.hi.clamp(0.0, 1.0), false, self.nan || !self.clean())
    }

    /// Rounded to an integer, whichever way: -0 of what is below zero.
    fn round(self) -> Fact {
        Fact::new(self.lo.floor(), self.hi.ceil(), self.nan, self.lo < 0.0 || self.neg_tiny)
    }
}

/// Whether a legacy product must test each of its factors against zero: not one that is
/// never tiny, and not one whose every zero leaves the plain product +0 (both factors
/// with their sign bit clear, the other finite).
pub(crate) fn tests(a: Fact, b: Fact) -> (bool, bool) {
    let test = |x: Fact, other: Fact| x.tiny() && !(x.clean() && other.clean() && other.finite());
    (test(a, b), test(b, a))
}

/// A legacy product as the lowering wrote it: the plain `product` of `a` and `b`, the
/// zero test (the instructions between the two) and `result`, the select of +0 or the
/// product on it. `tests`: which factors the test asks about. `plain`: the guarded mode
/// takes the plain product whatever is proved.
pub(super) struct LegacyProduct {
    a: V,
    b: V,
    product: V,
    result: V,
    tests: (bool, bool),
    plain: bool,
}

impl Module {
    /// Keeps a legacy product ([`LegacyProduct`]) for [`Self::prove_legacy_products`].
    pub fn legacy_product(&mut self, a: V, b: V, product: V, result: V, tests: (bool, bool), plain: bool) {
        self.legacy_products.push(LegacyProduct { a, b, product, result, tests, plain });
    }

    /// For the facts, `fixed` is `plain`: the FMax or FMin `plain` with its zeros
    /// ordered (`lower.rs` `max_min`), which [`Fact::max_min`] covers.
    pub fn min_max_of(&mut self, fixed: V, plain: V) {
        if let V::Inst(i) = fixed {
            self.min_max.insert(i, plain);
        }
    }

    fn fact_of(&self, facts: &[Option<Fact>], v: V) -> Fact {
        let ty = |t: Ty| &self.types[t.0 as usize];
        match v {
            V::Const(c) => match self.consts[c as usize] {
                (t, Const::Float(bits)) if *ty(t) == TypeDef::Float => Fact::of(bits),
                // (a machine immediate, read as a float through a bitcast)
                (t, Const::Int(x)) if *ty(t) == TypeDef::Int(32) => Fact::of(x as u32),
                _ => Fact::UNKNOWN,
            },
            V::Inst(i) => facts[i as usize].unwrap_or(Fact::UNKNOWN),
            _ => Fact::UNKNOWN,
        }
    }

    /// The fact of instruction `i` from those of its operands: of a float, or of a dword
    /// that carries one's bits (a register's value between two bitcasts). None where
    /// nothing is certain.
    fn fact(&self, facts: &[Option<Fact>], i: u32) -> Option<Fact> {
        let inst = &self.insts[i as usize];
        let of = |v: V| self.fact_of(facts, v);
        let float = |t: Ty| self.types[t.0 as usize] == TypeDef::Float;
        let dword = |t: Ty| float(t) || self.types[t.0 as usize] == TypeDef::Int(32);
        let narrow = |v: V| matches!(self.types[self.type_of(v).0 as usize], TypeDef::Int(bits) if bits <= 32);
        if let Some(&plain) = self.min_max.get(&i) {
            return Some(of(plain));
        }
        Some(match &inst.op {
            Op::Select(_, t, f) if dword(inst.ty) => of(*t).join(of(*f)),
            Op::Phi(incoming) if dword(inst.ty) => incoming.iter().map(|&(v, _)| of(v)).reduce(Fact::join)?,
            Op::Cast(Cast::Bitcast, x) if dword(inst.ty) && dword(self.type_of(*x)) => of(*x),
            Op::Cast(Cast::UiToFp, x) if float(inst.ty) && narrow(*x) => Fact::new(0.0, self.u32_upper_bound(*x, 5) as f32, false, false),
            Op::Cast(Cast::SiToFp, x) if float(inst.ty) && narrow(*x) => Fact::new(i32::MIN as f32, i32::MAX as f32, false, false),
            Op::Bin(Bin::Mul, a, b) if float(inst.ty) && inst.flags == 0 && a == b => of(*a).square(),
            Op::Bin(op, a, b) if float(inst.ty) && inst.flags == 0 => match op {
                Bin::Add => of(*a).add(of(*b)),
                Bin::Sub => of(*a).sub(of(*b)),
                Bin::Mul => of(*a).mul(of(*b)),
                _ => return None,
            },
            Op::Call(f, args) if float(inst.ty) => {
                let opcode = self.int_value(*args.first()?)?;
                match (self.funcs[*f as usize].name.as_str(), opcode, &args[1..]) {
                    ("dx.op.unary.f32", 6, [x]) => of(*x).abs(),
                    ("dx.op.unary.f32", 7, [x]) => of(*x).saturate(),
                    ("dx.op.unary.f32", 26..=29, [x]) => of(*x).round(),
                    ("dx.op.binary.f32", 35 | 36, [a, b]) => of(*a).max_min(of(*b), opcode == 35),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }

    /// The fact of every instruction, each after its operands' (but what comes round a
    /// loop, which stays unknown).
    fn facts(&self) -> Vec<Option<Fact>> {
        let mut facts = vec![None; self.insts.len()];
        for b in self.analyze().0 {
            for &i in self.blocks[b].phis.iter().chain(&self.blocks[b].body) {
                facts[i as usize] = self.fact(&facts, i);
            }
        }
        facts
    }

    /// Rewrites each legacy product the lowering kept with fewer zero tests than it has.
    /// With `proofs` (`LARP_LEGACY_MUL_PROOFS`), those it needs ([`tests`]): the plain
    /// product in the select's place, or one compare of a factor in the place of the
    /// test's last instruction. Then, of a product the guarded mode takes plain
    /// ([`LegacyProduct`]), the plain product whatever tests are left. Counts in
    /// [`Self::legacy_proofs`] the products proved to need no test, those left one
    /// compare where there were two tests, those as they were, and those the guarded
    /// mode made plain.
    pub fn prove_legacy_products(&mut self, proofs: bool) {
        if self.legacy_products.is_empty() {
            return;
        }
        let facts = if proofs { self.facts() } else { Vec::new() };
        let mut gone = HashSet::new();
        for p in std::mem::take(&mut self.legacy_products) {
            let (V::Inst(product), V::Inst(result)) = (p.product, p.result) else { continue };
            let Op::Select(V::Inst(test), zero, _) = self.insts[result as usize].op else { continue };
            debug_assert_eq!(test + 1, result, "a zero test ends before its select");
            let needs = match proofs {
                false => (true, true),
                // (a value by itself: the plain product, as `legacy_mul` has it)
                true if p.a == p.b => (false, false),
                true => tests(self.fact_of(&facts, p.a), self.fact_of(&facts, p.b)),
            };
            let left = (p.tests.0 && needs.0, p.tests.1 && needs.1);
            if left == (false, false) || p.plain {
                self.insts[result as usize] = self.insts[product as usize].clone();
                gone.extend(product..result);
                self.legacy_proofs[if left == (false, false) { 0 } else { 3 }] += 1;
                continue;
            }
            if left == p.tests {
                self.legacy_proofs[2] += 1;
                continue;
            }
            self.insts[test as usize].op = Op::Cmp(pred::OEQ, if left.0 { p.a } else { p.b }, zero);
            gone.extend(product + 1..test);
            self.legacy_proofs[1] += 1;
        }
        for block in &mut self.blocks {
            block.body.retain(|i| !gone.contains(i));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Floats every fact is tried on: zeros, the least and the largest denormal, the
    /// least normal and its neighbour, numbers inside and at the bounds of [`BOUNDS`],
    /// the largest float, infinities, NaNs; each with both signs.
    const SAMPLES: [u32; 17] = [
        0,
        1,
        0x007F_FFFF,
        0x0080_0000,
        0x0080_0001,
        0x0DA2_4260,
        0x3F00_0000,
        0x3F80_0000,
        0x3FC0_0000,
        0x4000_0000,
        0x4040_0000,
        0x5F80_0000,
        0x7149_F2CA,
        0x7F7F_FFFF,
        0x7F80_0000,
        0x7FC0_0000,
        0x7F80_0001,
    ];
    const BOUNDS: [f32; 9] = [-INF, -1e30, -2.0, -TINY, 0.0, TINY, 2.0, 1e30, INF];

    fn samples() -> Vec<u32> {
        SAMPLES.iter().flat_map(|&s| [s, s | 0x8000_0000]).collect()
    }

    fn holds(f: Fact, bits: u32) -> bool {
        let x = f32::from_bits(bits);
        if x.is_nan() {
            return f.nan;
        }
        f.lo <= x && x <= f.hi && (f.neg_tiny || !(x.is_sign_negative() && x.abs() < TINY))
    }

    /// Every range between two of [`BOUNDS`], with and without NaN and the negative tiny
    /// values, the fact of each sample, and nothing known.
    fn facts() -> Vec<Fact> {
        let mut all = vec![Fact::UNKNOWN];
        all.extend(samples().into_iter().map(Fact::of));
        for (n, &lo) in BOUNDS.iter().enumerate() {
            for &hi in &BOUNDS[n..] {
                all.extend([(false, false), (false, true), (true, false), (true, true)].map(|(nan, neg)| Fact::new(lo, hi, nan, neg)));
            }
        }
        all
    }

    fn of(f: Fact) -> Vec<u32> {
        samples().into_iter().filter(|&s| holds(f, s)).collect()
    }

    /// A denormal as the zero of its sign, where the host does that.
    fn flush(bits: u32, on: bool) -> u32 {
        if on && bits & 0x7F80_0000 == 0 { bits & 0x8000_0000 } else { bits }
    }

    /// The four hosts: denormal operands read as zeros or not, denormal results written
    /// as zeros or not.
    const HOSTS: [(bool, bool); 4] = [(false, false), (false, true), (true, false), (true, true)];

    /// `rule` is sound for the operation `op` (every result a host may give): on every
    /// host, the result of values the facts hold of is one the rule's fact holds of.
    fn sound2(name: &str, rule: fn(Fact, Fact) -> Fact, op: fn(f32, f32) -> Vec<f32>) {
        let all: Vec<(Fact, Vec<u32>)> = facts().into_iter().map(|f| (f, of(f))).collect();
        for (fa, xs) in &all {
            for (fb, ys) in &all {
                let fr = rule(*fa, *fb);
                let bound = |x: f32| x == 0.0 || x.abs() >= TINY;
                assert!(fr.lo <= fr.hi && bound(fr.lo) && bound(fr.hi), "{name}: {fa:?} {fb:?} gives {fr:?}");
                for (&x, &y) in xs.iter().flat_map(|x| ys.iter().map(move |y| (x, y))) {
                    for (reads, writes) in HOSTS {
                        for r in op(f32::from_bits(flush(x, reads)), f32::from_bits(flush(y, reads))) {
                            let r = flush(r.to_bits(), writes);
                            assert!(holds(fr, r), "{name}: {x:#010x} of {fa:?}, {y:#010x} of {fb:?} give {r:#010x}, not of {fr:?}");
                        }
                    }
                }
            }
        }
    }

    fn sound1(name: &str, rule: fn(Fact) -> Fact, op: fn(f32) -> Vec<f32>) {
        for fa in facts() {
            let fr = rule(fa);
            for x in of(fa) {
                for (reads, writes) in HOSTS {
                    for r in op(f32::from_bits(flush(x, reads))) {
                        let r = flush(r.to_bits(), writes);
                        assert!(holds(fr, r), "{name}: {x:#010x} of {fa:?} gives {r:#010x}, not of {fr:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_fact_holds_of_its_float_and_of_what_a_host_makes_of_it() {
        for s in samples() {
            let f = Fact::of(s);
            assert!(holds(f, s) && holds(f, flush(s, true)), "{s:#010x}: {f:?}");
        }
        assert_eq!(Fact::of(0x4000_0000), Fact { lo: 2.0, hi: 2.0, nan: false, neg_tiny: false });
        assert_eq!(Fact::of(0x8000_0000), Fact { lo: 0.0, hi: 0.0, nan: false, neg_tiny: true });
        assert_eq!(Fact::of(1), Fact { lo: 0.0, hi: TINY, nan: false, neg_tiny: false });
        assert_eq!(Fact::of(0x8000_0001), Fact { lo: -TINY, hi: 0.0, nan: false, neg_tiny: true });
        // Every fact tried is closed under the host's flush.
        for f in facts() {
            for x in of(f) {
                assert!(holds(f, flush(x, true)), "{x:#010x} of {f:?}");
            }
        }
    }

    #[test]
    fn the_rules_of_sums_and_products_are_sound() {
        sound2("add", Fact::add, |x, y| vec![x + y]);
        sound2("sub", Fact::sub, |x, y| vec![x - y]);
        sound2("mul", Fact::mul, |x, y| vec![x * y]);
        sound1("square", Fact::square, |x| vec![x * x]);
    }

    #[test]
    fn the_rules_of_joins_and_of_the_operations_on_one_float_are_sound() {
        sound2("join", Fact::join, |x, y| vec![x, y]);
        sound1("abs", Fact::abs, |x| vec![x.abs()]);
        sound1("round", Fact::round, |x| vec![x.round_ties_even(), x.floor(), x.ceil(), x.trunc()]);
        // Saturate: of a NaN, of -0 and of what is below zero, a zero of either sign.
        sound1("saturate", Fact::saturate, |x| match x {
            x if x.is_nan() || x.is_sign_negative() => vec![0.0, -0.0],
            x => vec![x.min(1.0)],
        });
    }

    #[test]
    fn the_rules_of_the_maximum_and_the_minimum_are_sound() {
        // The number where one operand is none; of two zeros, either.
        fn op(x: f32, y: f32, max: bool) -> Vec<f32> {
            match (x.is_nan(), y.is_nan()) {
                (true, _) => vec![y],
                (_, true) => vec![x],
                _ if x == y => vec![x, y],
                _ => vec![if (x > y) == max { x } else { y }],
            }
        }
        sound2("max", |a, b| a.max_min(b, true), |x, y| op(x, y, true));
        sound2("min", |a, b| a.max_min(b, false), |x, y| op(x, y, false));
    }

    /// The rule of the zero tests: on every host, for every pair of values the facts hold
    /// of, the product with the tests [`tests`] leaves is, bit for bit, the product with
    /// both.
    #[test]
    fn the_tests_left_give_the_legacy_product() {
        let all: Vec<(Fact, Vec<u32>)> = facts().into_iter().map(|f| (f, of(f))).collect();
        let (mut tried, mut fewer) = (0u32, 0u32);
        for (fa, xs) in &all {
            for (fb, ys) in &all {
                let (of_a, of_b) = tests(*fa, *fb);
                fewer += u32::from(!(of_a && of_b) && !xs.is_empty() && !ys.is_empty());
                for (&x, &y) in xs.iter().flat_map(|x| ys.iter().map(move |y| (x, y))) {
                    for (reads, writes) in HOSTS {
                        let (a, b) = (f32::from_bits(flush(x, reads)), f32::from_bits(flush(y, reads)));
                        let product = flush((a * b).to_bits(), writes);
                        let legacy = if a == 0.0 || b == 0.0 { 0 } else { product };
                        let left = if of_a && a == 0.0 || of_b && b == 0.0 { 0 } else { product };
                        let same = left == legacy || f32::from_bits(left).is_nan() && f32::from_bits(legacy).is_nan();
                        assert!(same, "{x:#010x} of {fa:?} by {y:#010x} of {fb:?}: {left:#010x} with tests {:?}, not {legacy:#010x}", (of_a, of_b));
                        tried += 1;
                    }
                }
            }
        }
        assert!(tried > 1_000_000 && fewer > 1000, "{tried} products, {fewer} pairs of facts with a test left out");
    }

    #[test]
    fn a_test_is_left_out_only_where_it_is_certain() {
        let (count, load) = (Fact::new(0.0, 255.0, false, false), Fact::UNKNOWN);
        let (two, minus_two) = (Fact::of(0x4000_0000), Fact::of(0xC000_0000));
        let signed = Fact::new(-8.0, 8.0, false, false);
        let at_least_two = load.max_min(two, true);
        assert_eq!(at_least_two, Fact { lo: 2.0, hi: INF, nan: false, neg_tiny: false });
        assert_eq!(tests(count, count), (false, false));
        assert_eq!(tests(count, two), (false, false));
        assert_eq!(tests(load, load), (true, true));
        assert_eq!(tests(two, load), (false, true));
        assert_eq!(tests(at_least_two, load), (false, true));
        // 0 x inf; -2 x 0 = -0; -3 x 0 = -0; -0 x 2 = -0.
        assert_eq!(tests(count, at_least_two), (true, false));
        assert_eq!(tests(count, minus_two), (true, false));
        assert_eq!(tests(signed, signed), (true, true));
        assert_eq!(tests(Fact::of(0x8000_0000), two), (true, false));
        // A denormal constant may be read as a zero: the other factor's sign and
        // finiteness decide, as for a zero.
        assert_eq!(tests(Fact::of(1), load), (true, true));
        assert_eq!(tests(Fact::of(1), count), (false, false));
        // 1 - saturate(x) of a clean x is clean; saturate of a load may be -0.
        let one = Fact::of(0x3F80_0000);
        assert!(one.sub(count.saturate()).clean() && !load.saturate().clean());
        assert_eq!(load.saturate(), Fact { lo: 0.0, hi: 1.0, nan: false, neg_tiny: true });
        // A sum or a product of finite values may be infinite.
        let big = Fact::new(0.0, 3e38, false, false);
        assert!(!big.add(big).finite() && !big.mul(big).finite() && count.mul(count).finite());
    }

    fn module() -> (Module, usize, V, V) {
        let mut m = Module::default();
        let (f32t, i32t) = (m.float(), m.int(32));
        let ty = m.func_ty(f32t, vec![]);
        let load = m.function("load", ty, None, false);
        let ty = m.func_ty(i32t, vec![]);
        let word = m.function("word", ty, None, false);
        let b = m.new_block();
        m.terminate(b, Term::Ret);
        (m, b, load, word)
    }

    fn call(m: &mut Module, b: usize, name: &str, opcode: u32, args: &[V]) -> V {
        let (f32t, i32t) = (m.float(), m.int(32));
        let ty = m.func_ty(f32t, std::iter::once(i32t).chain(args.iter().map(|_| f32t)).collect());
        let f = m.function(name, ty, None, false);
        let mut all = vec![m.i32(opcode)];
        all.extend_from_slice(args);
        m.call(b, f, all)
    }

    /// The facts of a module's instructions: conversions, bitcasts of a register's
    /// dword, selects, joins, flagged arithmetic, the `dx.op`s, and what goes round a
    /// loop.
    #[test]
    fn facts_follow_the_instructions() {
        let (mut m, b, load, word) = module();
        let (f32t, i32t) = (m.float(), m.int(32));
        let (x, w) = (m.call(b, load, vec![]), m.call(b, word, vec![]));
        let byte = m.i32(0xFF);
        let low = m.bin(b, Bin::And, w, byte);
        let count = m.cast(b, Cast::UiToFp, low, f32t);
        let signed = m.cast(b, Cast::SiToFp, w, f32t);
        let dword = m.cast(b, Cast::Bitcast, count, i32t);
        let back = m.cast(b, Cast::Bitcast, dword, f32t);
        let two = m.i32(0x4000_0000);
        let cond = m.bool(true);
        let picked = m.select(b, cond, two, dword);
        let sum = m.bin(b, Bin::Add, count, count);
        let fast = m.bin_flags(b, Bin::Add, count, count, FMF_FAST);
        let quotient = m.bin(b, Bin::SDiv, count, count);
        let square = m.bin(b, Bin::Mul, x, x);
        let abs = call(&mut m, b, "dx.op.unary.f32", 6, &[x]);
        let saturated = call(&mut m, b, "dx.op.unary.f32", 7, &[abs]);
        let floor = call(&mut m, b, "dx.op.unary.f32", 27, &[signed]);
        let root = call(&mut m, b, "dx.op.unary.f32", 24, &[count]);
        let k = m.f32(0x4000_0000);
        let max = call(&mut m, b, "dx.op.binary.f32", 35, &[x, k]);
        let fused = call(&mut m, b, "dx.op.tertiary.f32", 46, &[count, count, count]);
        let fixed = m.select(b, cond, x, max);
        m.min_max_of(fixed, max);
        // A join of two counts, and one of a count and what goes round the loop.
        let (head, exit) = (m.new_block(), m.new_block());
        m.terminate(b, Term::Br(head));
        let joined = m.phi(head, i32t);
        let round = m.phi(head, f32t);
        let next = m.bin(head, Bin::Add, round, count);
        m.set_phi(joined, vec![(dword, b), (two, head)]);
        m.set_phi(round, vec![(count, b), (next, head)]);
        m.terminate(head, Term::CondBr(cond, head, exit));
        m.terminate(exit, Term::Ret);
        let facts = m.facts();
        let of = |v: V| m.fact_of(&facts, v);
        let range = |lo, hi| Fact { lo, hi, nan: false, neg_tiny: false };
        assert_eq!(of(count), range(0.0, 255.0));
        assert_eq!(of(signed), range(i32::MIN as f32, i32::MAX as f32));
        assert_eq!((of(dword), of(back)), (of(count), of(count)));
        assert_eq!(of(picked), range(0.0, 255.0));
        assert_eq!(of(joined), range(0.0, 255.0));
        assert_eq!(of(sum), range(0.0, 510.0));
        assert_eq!(of(square), Fact { lo: 0.0, hi: INF, nan: true, neg_tiny: false });
        assert_eq!(of(abs), Fact { lo: 0.0, hi: INF, nan: true, neg_tiny: false });
        assert_eq!(of(saturated), Fact { lo: 0.0, hi: 1.0, nan: false, neg_tiny: true });
        assert_eq!(of(floor), Fact { neg_tiny: true, ..of(signed) });
        assert_eq!(of(max), range(2.0, INF));
        assert_eq!(of(fixed), of(max));
        for unknown in [x, w, fast, quotient, root, fused, round, next] {
            assert_eq!(of(unknown), Fact::UNKNOWN, "{unknown:?}");
        }
    }

    /// A product that has one compare already (`legacy_mul`'s, for a constant factor)
    /// gets no other: a denormal constant, which a host may read as a zero, by a load
    /// stays as it is, and by a count is the plain product.
    #[test]
    fn a_test_the_lowering_left_out_is_not_put_back() {
        let (mut m, b, load, word) = module();
        let f32t = m.float();
        let (x, w) = (m.call(b, load, vec![]), m.call(b, word, vec![]));
        let count = m.cast(b, Cast::UiToFp, w, f32t);
        let (denormal, zero) = (m.f32(1), m.f32(0));
        let mut product = |m: &mut Module, other: V| {
            let product = m.bin(b, Bin::Mul, denormal, other);
            let test = m.cmp(b, pred::OEQ, other, zero);
            let result = m.select(b, test, zero, product);
            m.legacy_product(denormal, other, product, result, (false, true), false);
            (test, result)
        };
        let ((test, kept), (_, plain)) = (product(&mut m, x), product(&mut m, count));
        m.prove_legacy_products(true);
        assert_eq!(m.legacy_proofs, [1, 0, 1, 0]);
        let op = |v: V| match v {
            V::Inst(i) => m.insts[i as usize].op.clone(),
            _ => unreachable!(),
        };
        assert!(matches!(op(kept), Op::Select(t, ..) if t == test) && matches!(op(test), Op::Cmp(pred::OEQ, of, _) if of == x));
        assert!(matches!(op(plain), Op::Bin(Bin::Mul, p, q) if p == denormal && q == count));
    }

    /// What the guarded mode keeps a test for: a quotient, an exp, a log and the roots,
    /// behind bitcasts, a magnitude and `0 - x`; nothing else.
    #[test]
    fn the_operations_that_make_infinities_are_told() {
        let (mut m, b, load, _) = module();
        let (f32t, i32t) = (m.float(), m.int(32));
        let x = m.call(b, load, vec![]);
        let one = m.f32(0x3F80_0000);
        let quotient = m.bin(b, Bin::SDiv, one, x);
        for code in [21, 23, 24, 25] {
            let made = call(&mut m, b, "dx.op.unary.f32", code, &[x]);
            assert!(m.from_inf_source(made), "{code}");
        }
        let dword = m.cast(b, Cast::Bitcast, quotient, i32t);
        let back = m.cast(b, Cast::Bitcast, dword, f32t);
        let abs = call(&mut m, b, "dx.op.unary.f32", 6, &[back]);
        let minus_zero = m.f32(0x8000_0000);
        let negated = m.bin(b, Bin::Sub, minus_zero, abs);
        assert!(m.from_inf_source(quotient) && m.from_inf_source(negated));
        let (sum, product) = (m.bin(b, Bin::Add, quotient, x), m.bin(b, Bin::Mul, x, x));
        let floor = call(&mut m, b, "dx.op.unary.f32", 27, &[quotient]);
        let max = call(&mut m, b, "dx.op.binary.f32", 35, &[quotient, x]);
        for other in [x, one, sum, product, floor, max] {
            assert!(!m.from_inf_source(other), "{other:?}");
        }
    }

    /// The zero test of a legacy product as `legacy_mul` writes it: the minimum of the
    /// magnitudes compared with zero, or a compare of each factor.
    fn legacy(m: &mut Module, b: usize, x: V, y: V, minimum: bool) -> V {
        let product = m.bin(b, Bin::Mul, x, y);
        let zero = m.f32(0);
        let test = if minimum {
            let (ax, ay) = (call(m, b, "dx.op.unary.f32", 6, &[x]), call(m, b, "dx.op.unary.f32", 6, &[y]));
            let least = call(m, b, "dx.op.binary.f32", 36, &[ax, ay]);
            m.cmp(b, pred::OEQ, least, zero)
        } else {
            let (zx, zy) = (m.cmp(b, pred::OEQ, x, zero), m.cmp(b, pred::OEQ, y, zero));
            m.bin(b, Bin::Or, zx, zy)
        };
        let result = m.select(b, test, zero, product);
        m.legacy_product(x, y, product, result, (true, true), false);
        result
    }

    /// Each rewrite, of both forms of the test: the instructions left are the product
    /// alone, or the product, one compare of the factor that needs it and the select.
    #[test]
    fn a_legacy_product_keeps_the_tests_it_needs() {
        for minimum in [true, false] {
            let (mut m, b, load, word) = module();
            let f32t = m.float();
            let (x, w) = (m.call(b, load, vec![]), m.call(b, word, vec![]));
            let (count, other_count) = (m.cast(b, Cast::UiToFp, w, f32t), m.cast(b, Cast::UiToFp, w, f32t));
            let k = m.f32(0x4000_0000);
            let never_zero = m.bin(b, Bin::Add, count, k);
            let before = m.blocks[b].body.len();
            let plain = legacy(&mut m, b, count, other_count, minimum);
            let squared = legacy(&mut m, b, x, x, minimum);
            let one = legacy(&mut m, b, x, never_zero, minimum);
            let other = legacy(&mut m, b, never_zero, x, minimum);
            let kept = legacy(&mut m, b, x, count, minimum);
            let all = m.blocks[b].body.len() - before;
            m.prove_legacy_products(true);
            assert_eq!(m.legacy_proofs, [2, 2, 1, 0]);
            let op = |v: V| match v {
                V::Inst(i) => m.insts[i as usize].op.clone(),
                _ => unreachable!(),
            };
            assert!(matches!(op(plain), Op::Bin(Bin::Mul, p, q) if p == count && q == other_count));
            assert!(matches!(op(squared), Op::Bin(Bin::Mul, p, q) if p == x && q == x));
            let asked = |v: V| match op(v) {
                Op::Select(test, ..) => match op(test) {
                    Op::Cmp(pred::OEQ, of, _) => Some(of),
                    _ => None,
                },
                _ => None,
            };
            assert_eq!((asked(one), asked(other)), (Some(x), Some(x)));
            assert!(asked(kept).is_none_or(|of| of != x && of != count));
            // 2 products alone, 2 of three instructions, 1 as it was.
            let whole = if minimum { 6 } else { 5 };
            assert_eq!(m.blocks[b].body.len() - before, 2 + 2 * 3 + whole);
            assert_eq!(all, 5 * whole);
        }
    }
}
