//! The expression language of `spec.rs` in SMT-LIB, by a walk over the tree: a word is a
//! `(_ BitVec 32)`; a float operation reads its words as `Float32` and gives the bits of
//! its result, with the NaN rule of `spec.rs` (the first NaN operand quieted, else
//! `0x7FC0_0000`). Each primitive means here what `interp.rs` makes it mean; the tests
//! hold the two against each other on special and random values.
//!
//! [`Mode`] is the console's MODE for f32: [`Mode::SPEC`] is `spec.rs`'s (denormals
//! kept, nearest even); the others flush denormals as MODE's `FP_DENORM` field says, to
//! the zero of their sign, on the inputs (`daz`) and the outputs (`ftz`) of arithmetic,
//! minimum and maximum. Of the legacy product, whether the zero test reads the operands
//! before or after that flush is [`ZeroTest`] (not stated by any source read).
//!
//! Only pure expressions encode: an expression that reads EXEC, a mask, the old
//! destination or memory is out of the domain, by name.

use std::time::Duration;

use super::rules::{Fact, Rule};
use super::smt::{Answer, Query, Solver, Value, Verdict, hex};
use super::spec::{Bin, Cond, Expr, Num, Tri, Un};

/// When the console's legacy product tests its operands for zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZeroTest {
    /// After MODE flushed a denormal operand: a denormal is a zero where MODE flushes
    /// inputs (AMD's `rocjitsu` emulator; the ISA guide was not read).
    AfterFlush,
    /// On the operands as read: a denormal is never a zero, its product is.
    BeforeFlush,
}

/// The console's MODE for f32 operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mode {
    pub daz: bool,
    pub ftz: bool,
    pub zero_test: ZeroTest,
    /// The rounding of arithmetic: an SMT-LIB rounding mode, or the name of a declared
    /// `RoundingMode` constant (any of the five).
    pub rm: &'static str,
}

impl Mode {
    /// `spec.rs`'s: denormals kept (both interpreters of the tests run this).
    pub const SPEC: Mode = Mode { daz: false, ftz: false, zero_test: ZeroTest::AfterFlush, rm: "RNE" };
    /// The title's FLOAT_MODE (0xC0 in every program record: `FP_DENORM` 0 for f32,
    /// denormals flushed on input and output; rounding to nearest even).
    pub const TITLE: Mode = Mode { daz: true, ftz: true, ..Mode::SPEC };

    pub fn name(self) -> String {
        let flush = match (self.daz, self.ftz) {
            (false, false) => "kept",
            (true, true) => "flushed",
            (true, false) => "flushed in",
            (false, true) => "flushed out",
        };
        let rounding = if self.rm == "RNE" { String::new() } else { format!(", rounding {}", self.rm) };
        match self.zero_test {
            ZeroTest::AfterFlush => format!("{flush}{rounding}"),
            ZeroTest::BeforeFlush => format!("{flush}{rounding}, zero test before the flush"),
        }
    }
}

/// The words of a pure expression, its operands `src` (terms of 32-bit words), under a
/// console `mode`, into question `q`.
pub struct Words<'a> {
    pub q: &'a mut Query,
    pub mode: Mode,
    pub src: Vec<String>,
}

fn bool_word(b: &str) -> String {
    format!("(ite {b} #x00000001 #x00000000)")
}

/// The NaN rule of `spec.rs`: the first NaN of `operands` quieted, else the default NaN.
fn nan_rule(operands: &[&str]) -> String {
    operands.iter().rev().fold("#x7fc00000".to_string(), |rest, x| format!("(ite (fp.isNaN (f {x})) (bvor {x} #x00400000) {rest})"))
}

impl Words<'_> {
    pub fn new(q: &mut Query, mode: Mode, src: Vec<String>) -> Words<'_> {
        Words { q, mode, src }
    }

    /// The word `e` is, or why it is outside the encoding.
    pub fn word(&mut self, e: &Expr) -> Result<String, String> {
        Ok(match e {
            Expr::Src(k) => self.src.get(*k).cloned().ok_or_else(|| format!("operand {k} of {} given", self.src.len()))?,
            Expr::Imm(x) => hex(*x),
            Expr::Un(op, a) => {
                let a = self.word(a)?;
                self.un(*op, &a)
            }
            Expr::Bin(Bin::FAdd | Bin::FSub | Bin::FMul | Bin::LegacyMul, a, b) => {
                let r = self.float(e)?;
                let (a, b) = (self.word(a)?, self.word(b)?);
                self.bits(&r, &nan_rule(&[&a, &b]))
            }
            Expr::Tri(Tri::Fma, a, b, c) => {
                let r = self.float(e)?;
                let (a, b, c) = (self.word(a)?, self.word(b)?, self.word(c)?);
                self.bits(&r, &nan_rule(&[&a, &b, &c]))
            }
            Expr::Bin(op, a, b) => {
                let (a, b) = (self.word(a)?, self.word(b)?);
                self.bin(*op, &a, &b)
            }
            Expr::Tri(op, a, b, c) => {
                let (a, b, c) = (self.word(a)?, self.word(b)?, self.word(c)?);
                self.tri(*op, &a, &b, &c)
            }
            Expr::Cmp(cond, num, a, b) => {
                let (a, b) = (self.word(a)?, self.word(b)?);
                bool_word(&self.holds(*cond, *num, &a, &b))
            }
            Expr::Select(c, t, e) => {
                let (c, t, e) = (self.word(c)?, self.word(t)?, self.word(e)?);
                format!("(ite (distinct {c} #x00000000) {t} {e})")
            }
            other => return Err(format!("{} is not a pure expression", node(other))),
        })
    }

    /// The float `e` is. Of arithmetic, its result before it is made bits: the same float
    /// as `(f word)`, the theory having one NaN, and a chain of operations stays a chain
    /// of floats the solver can match against another.
    pub fn float(&mut self, e: &Expr) -> Result<String, String> {
        let rm = self.mode.rm;
        let term = match e {
            Expr::Bin(op @ (Bin::FAdd | Bin::FSub | Bin::FMul), a, b) => {
                let name = match op {
                    Bin::FAdd => "fp.add",
                    Bin::FSub => "fp.sub",
                    _ => "fp.mul",
                };
                let (x, y) = (self.read(a)?, self.read(b)?);
                self.output(format!("({name} {rm} {x} {y})"))
            }
            Expr::Bin(Bin::LegacyMul, a, b) => {
                let (x, y) = (self.read(a)?, self.read(b)?);
                let zero = match self.mode.zero_test {
                    ZeroTest::AfterFlush => format!("(or (fp.isZero {x}) (fp.isZero {y}))"),
                    ZeroTest::BeforeFlush => format!("(or (fp.isZero {}) (fp.isZero {}))", self.float(a)?, self.float(b)?),
                };
                format!("(ite {zero} pz {})", self.output(format!("(fp.mul {rm} {x} {y})")))
            }
            Expr::Tri(Tri::Fma, a, b, c) => {
                let (x, y, z) = (self.read(a)?, self.read(b)?, self.read(c)?);
                self.output(format!("(fp.fma {rm} {x} {y} {z})"))
            }
            _ => return Ok(format!("(f {})", self.word(e)?)),
        };
        Ok(self.q.bind("r", "Float32", &term))
    }

    /// The float `e` is as an operation reads it under MODE.
    fn read(&mut self, e: &Expr) -> Result<String, String> {
        let x = self.float(e)?;
        Ok(if self.mode.daz { format!("(flush {x})") } else { x })
    }

    /// The bits of float `r`, or `nan` where it is a NaN: a fresh word the float of which
    /// is `r` (one for any number; any NaN's for a NaN, which `nan` replaces).
    fn bits(&mut self, r: &str, nan: &str) -> String {
        let w = self.q.fresh("w", "(_ BitVec 32)");
        self.q.assert(&format!("(= (f {w}) {r})"));
        format!("(ite (fp.isNaN {r}) {nan} {w})")
    }

    /// Operand `x` as an operation reads it under MODE.
    fn input(&self, x: &str) -> String {
        if self.mode.daz { format!("(flush (f {x}))") } else { format!("(f {x})") }
    }

    fn output(&self, r: String) -> String {
        if self.mode.ftz { format!("(flush {r})") } else { r }
    }

    /// The bits of `x` as an operation reads them under MODE.
    fn input_bits(&self, x: &str) -> String {
        if self.mode.daz { format!("(ite (fp.isSubnormal (f {x})) (bvand {x} #x80000000) {x})") } else { x.to_string() }
    }

    fn output_bits(&self, x: String) -> String {
        if self.mode.ftz { format!("(ite (fp.isSubnormal (f {x})) (bvand {x} #x80000000) {x})") } else { x }
    }

    fn un(&mut self, op: Un, a: &str) -> String {
        let x = format!("(f {a})");
        match op {
            Un::FAbs => format!("(bvand {a} #x7fffffff)"),
            Un::FromI32 => self.bits(&format!("((_ to_fp 8 24) RNE {a})"), "#x7fc00000"),
            Un::FromU32 => self.bits(&format!("((_ to_fp_unsigned 8 24) RNE {a})"), "#x7fc00000"),
            Un::ToI32 => format!(
                "(ite (fp.isNaN {x}) #x00000000 (ite (fp.geq {x} (f #x4f000000)) #x7fffffff (ite (fp.lt {x} (f #xcf000000)) #x80000000 ((_ fp.to_sbv 32) RTZ {x}))))"
            ),
            Un::ToU32 => format!("(ite (fp.isNaN {x}) #x00000000 (ite (fp.geq {x} (f #x4f800000)) #xffffffff (ite (fp.lt {x} pz) #x00000000 ((_ fp.to_ubv 32) RTZ {x}))))"),
            Un::Low => format!("(bvand {a} #x0000ffff)"),
            Un::F32ToF16 => {
                let half = format!("((_ to_fp 5 11) RNE {x})");
                let h = self.q.fresh("h", "(_ BitVec 16)");
                self.q.assert(&format!("(= ((_ to_fp 5 11) {h}) {half})"));
                let nan = format!("(bvor (bvand (bvlshr {a} #x00000010) #x00008000) #x00007e00 (bvand (bvlshr {a} #x0000000d) #x000003ff))");
                format!("(ite (fp.isNaN {x}) {nan} ((_ zero_extend 16) {h}))")
            }
            Un::F16ToF32 => {
                let half = format!("((_ to_fp 5 11) ((_ extract 15 0) {a}))");
                let nan = format!("(bvor (bvshl (bvand (bvlshr {a} #x0000000f) #x00000001) #x0000001f) #x7f800000 (bvshl (bvand {a} #x000003ff) #x0000000d))");
                let w = self.q.fresh("w", "(_ BitVec 32)");
                self.q.assert(&format!("(= (f {w}) ((_ to_fp 8 24) RNE {half}))"));
                format!("(ite (fp.isNaN {half}) {nan} {w})")
            }
        }
    }

    fn bin(&mut self, op: Bin, a: &str, b: &str) -> String {
        let int = |name: &str| format!("({name} {a} {b})");
        let shift = |name: &str| format!("({name} {a} (bvand {b} #x0000001f))");
        match op {
            Bin::Add => int("bvadd"),
            Bin::Sub => int("bvsub"),
            Bin::Mul => int("bvmul"),
            Bin::And => int("bvand"),
            Bin::Or => int("bvor"),
            Bin::Xor => int("bvxor"),
            Bin::AndNot => format!("(bvand {a} (bvnot {b}))"),
            Bin::Shl => shift("bvshl"),
            Bin::Shr => shift("bvlshr"),
            Bin::Sar => shift("bvashr"),
            Bin::MinI => format!("(ite (bvslt {a} {b}) {a} {b})"),
            Bin::MaxI => format!("(ite (bvsgt {a} {b}) {a} {b})"),
            Bin::MinU => format!("(ite (bvult {a} {b}) {a} {b})"),
            Bin::MaxU => format!("(ite (bvugt {a} {b}) {a} {b})"),
            Bin::FAdd | Bin::FSub | Bin::FMul | Bin::LegacyMul => unreachable!("`word` encodes arithmetic through `float`"),
            Bin::FMin | Bin::FMax => {
                let (a, b) = (self.input_bits(a), self.input_bits(b));
                let (x, y) = (format!("(f {a})"), format!("(f {b})"));
                let (zeros, pick) = match op {
                    Bin::FMin => (format!("(bvor {a} {b})"), format!("(ite (fp.lt {x} {y}) {a} {b})")),
                    _ => (format!("(bvand {a} {b})"), format!("(ite (fp.geq {x} {y}) {a} {b})")),
                };
                let r = format!("(ite (fp.isNaN {x}) {b} (ite (fp.isNaN {y}) {a} (ite (and (fp.isZero {x}) (fp.isZero {y})) {zeros} {pick})))");
                self.output_bits(r)
            }
            Bin::WithLow => format!("(bvor (bvand {a} #xffff0000) (bvand {b} #x0000ffff))"),
        }
    }

    fn tri(&mut self, op: Tri, a: &str, b: &str, c: &str) -> String {
        let (offset, width) = (format!("(bvand {b} #x0000001f)"), format!("(bvand {c} #x0000001f)"));
        let field = format!("(ite (= {width} #x00000000) #x00000000 (bvand (bvlshr {a} {offset}) (bvlshr #xffffffff (bvsub #x00000020 {width}))))");
        match op {
            Tri::Fma => unreachable!("`word` encodes arithmetic through `float`"),
            Tri::BfeU => field,
            Tri::BfeI => {
                let up = format!("(bvsub #x00000020 {width})");
                let past = format!("(bvuge (bvadd {offset} {width}) #x00000020)");
                format!("(ite (= {width} #x00000000) #x00000000 (ite {past} (bvashr {a} {offset}) (bvashr (bvshl {field} {up}) {up})))")
            }
        }
    }

    /// Whether `cond` holds of `a` and `b` read as `num`.
    pub fn holds(&self, cond: Cond, num: Num, a: &str, b: &str) -> String {
        let (lt, eq, gt, unordered) = match num {
            Num::F32 => {
                let (x, y) = (self.input(a), self.input(b));
                (format!("(fp.lt {x} {y})"), format!("(fp.eq {x} {y})"), format!("(fp.gt {x} {y})"), format!("(or (fp.isNaN {x}) (fp.isNaN {y}))"))
            }
            Num::I32 => (format!("(bvslt {a} {b})"), format!("(= {a} {b})"), format!("(bvsgt {a} {b})"), "false".to_string()),
            Num::U32 => (format!("(bvult {a} {b})"), format!("(= {a} {b})"), format!("(bvugt {a} {b})"), "false".to_string()),
        };
        let or = |p: &str, q: &str| format!("(or {p} {q})");
        let not = |p: String| format!("(not {p})");
        match cond {
            Cond::Lt => lt,
            Cond::Eq => eq,
            Cond::Le => or(&lt, &eq),
            Cond::Gt => gt,
            Cond::Lg => or(&lt, &gt),
            Cond::Ge => or(&gt, &eq),
            Cond::O => not(unordered),
            Cond::U => unordered,
            Cond::Nge => not(or(&gt, &eq)),
            Cond::Nlg => not(or(&lt, &gt)),
            Cond::Ngt => not(gt),
            Cond::Nle => not(or(&lt, &eq)),
            Cond::Neq => not(eq),
            Cond::Nlt => not(lt),
        }
    }
}

fn node(e: &Expr) -> &'static str {
    match e {
        Expr::Old => "the old destination (Old)",
        Expr::Scc => "SCC",
        Expr::Vcc => "VCC",
        Expr::Exec => "EXEC",
        Expr::Masked(_) => "a write under EXEC (Masked)",
        Expr::Broadcast(_) => "a wave number in every lane (Broadcast)",
        Expr::FirstLane(_) => "a first-lane read (FirstLane)",
        Expr::AsMask(_) => "a number read as a mask (AsMask)",
        Expr::MaskWord(_) => "a mask read as a number (MaskWord)",
        Expr::MaskBit(_) => "a lane's bit (MaskBit)",
        Expr::Any(_) => "Any",
        Expr::Ballot(_) => "a ballot",
        Expr::Both(..) => "a mask intersection (Both)",
        Expr::Load(..) => "a load",
        _ => "a pure node",
    }
}

/// What `e` gives in one lane EXEC holds: a write under EXEC is its value, and the old
/// destination is operand `old`.
pub fn in_lane(e: &Expr, old: usize) -> Expr {
    let g = |x: &Expr| Box::new(in_lane(x, old));
    match e {
        Expr::Masked(x) => in_lane(x, old),
        Expr::Old => Expr::Src(old),
        Expr::Un(op, a) => Expr::Un(*op, g(a)),
        Expr::Bin(op, a, b) => Expr::Bin(*op, g(a), g(b)),
        Expr::Tri(op, a, b, c) => Expr::Tri(*op, g(a), g(b), g(c)),
        Expr::Cmp(c, n, a, b) => Expr::Cmp(*c, *n, g(a), g(b)),
        Expr::Select(c, t, f) => Expr::Select(g(c), g(t), g(f)),
        other => other.clone(),
    }
}

/// What rule facts say of operand words `src`, as `rules.rs` `Fact::holds` reads them.
pub fn fact(f: Fact, src: &[String]) -> String {
    let x = |k: usize| format!("(f {})", src[k]);
    match f {
        Fact::FiniteNonZero(k) => format!("(not (or (fp.isNaN {0}) (fp.isInfinite {0}) (fp.isZero {0})))", x(k)),
        Fact::NeverTiny(k) => format!("(or (fp.isNaN {0}) (fp.isInfinite {0}) (fp.isNormal {0}))", x(k)),
        Fact::Clean(k) => format!("(or (fp.isNaN {0}) (not (fp.isNegative {0})))", x(k)),
        Fact::Finite(k) => format!("(not (or (fp.isNaN {0}) (fp.isInfinite {0})))", x(k)),
    }
}

/// A rule decided at full width, Crocus's way: whether its facts can hold at all (else it
/// would be true by vacuity), then whether both sides give the same word wherever they do.
pub struct Decided {
    pub name: &'static str,
    /// Operand words where the facts hold, from the first question.
    pub applies: Option<Vec<u32>>,
    pub verdict: Verdict,
    pub took: Duration,
}

fn operands(n: usize) -> Vec<String> {
    (0..n).map(|k| format!("s{k}")).collect()
}

fn declared(n: usize) -> Query {
    let mut q = Query::new();
    for s in operands(n) {
        q.declare(&s, "(_ BitVec 32)");
        q.ask(&s);
    }
    q
}

pub fn decide(z3: &Solver, rule: &Rule) -> Decided {
    let src = operands(rule.operands);
    let facts = format!("(and true {})", rule.facts.iter().map(|&f| fact(f, &src)).collect::<Vec<_>>().join(" "));
    decide_under(z3, rule, &facts)
}

/// [`decide`] with the facts as a term over the operands `s0`, `s1`...
pub fn decide_under(z3: &Solver, rule: &Rule, facts: &str) -> Decided {
    let mut q = declared(rule.operands);
    q.assert(facts);
    let (applies, first) = z3.check(&format!("{} (facts)", rule.name), &q);
    let decided = |applies, verdict, took| Decided { name: rule.name, applies, verdict, took };
    let witness = match applies {
        Answer::Sat(values) => values.iter().map(|(_, v)| v.word()).collect(),
        Answer::Unsat => return decided(None, Verdict::OutOfDomain("its facts never hold: true by vacuity".into()), first),
        Answer::Unknown(why) => return decided(None, Verdict::Unknown(format!("whether its facts hold: {why}")), first),
    };
    let mut q = declared(rule.operands);
    let mut words = Words::new(&mut q, Mode::SPEC, operands(rule.operands));
    let sides = words.word(&rule.lhs).and_then(|l| Ok((l, words.word(&rule.rhs)?)));
    let (lhs, rhs) = match sides {
        Ok(sides) => sides,
        Err(why) => return decided(Some(witness), Verdict::OutOfDomain(why), first),
    };
    q.define("lhs", "(_ BitVec 32)", &lhs);
    q.define("rhs", "(_ BitVec 32)", &rhs);
    q.ask("lhs");
    q.ask("rhs");
    q.assert(facts);
    let names = operands(rule.operands);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (verdict, second) = z3.prove_staged(rule.name, q, "(= lhs rhs)", &names, &super::rules::VALUES);
    decided(Some(witness), verdict, first + second)
}

/// The words of `e` for each operand tuple of `envs`, by the solver: the encoding
/// evaluated on numbers, to be held against `interp.rs`.
pub fn evaluate(z3: &Solver, name: &str, e: &Expr, mode: Mode, envs: &[Vec<u32>]) -> Result<Vec<u32>, String> {
    let mut q = Query::new();
    for (i, env) in envs.iter().enumerate() {
        let term = Words::new(&mut q, mode, env.iter().map(|&x| hex(x)).collect()).word(e)?;
        q.define(&format!("r{i}"), "(_ BitVec 32)", &term);
        q.ask(&format!("r{i}"));
    }
    match z3.check(name, &q).0 {
        Answer::Sat(values) => Ok(values.into_iter().map(|(_, v): (String, Value)| v.word()).collect()),
        other => Err(format!("{name}: {other:?}")),
    }
}
