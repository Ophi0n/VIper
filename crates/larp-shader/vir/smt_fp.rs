//! The host's f32 semantics as D3D12 and DXIL leave them free ([`Host`]), the forms
//! `lower.rs` emits a console legacy product and multiply-add in, and what the solver
//! decides of each against the console: the table's entry under a MODE, encoded by
//! `smt_expr.rs` ([`decide`]).
//!
//! The host, by [`Profile`]:
//!
//! - f32 denormals kept, flushed to the zero of their sign (D3D11.3, 3.1.3), read one way
//!   by every operation of the program (the host `proofs.rs` assumes), or flushed or kept
//!   by each operation on its own, on its inputs and on its output: DXIL's
//!   `fp32-denorm-mode` `any`, the default where a module declares none, as the
//!   translator's do;
//! - add and multiply round to nearest even;
//! - `dx.op` FMad fused or not, the driver's choice;
//! - fast-math flags read as Alive-FP's poison: where an operand or the result is a NaN
//!   (`nnan`) or an infinity (`ninf`) the result is any float, and `nsz` gives a zero
//!   either sign; `fast` (unsafe algebra) lets a product and a sum fuse;
//! - FMin and FMax give the number where one operand is a NaN, and of zeros of both signs
//!   either;
//! - a NaN result is any NaN: results are compared as floats, where every NaN is one value
//!   and +0 is not -0.
//!
//! Lines named `lower.rs:N` and `proofs.rs:N` are those of the commit these tests came
//! with (`viper/autolab` at 40c99c8).

use std::time::Duration;

use super::rules::VALUES;
use super::smt::{Query, Solver, Verdict};
use super::smt_expr::{Mode, Words, ZeroTest, in_lane};
use super::spec::{Bin, Cond, Expr, Num, Tri};
use super::table;

/// LLVM 3.7 fast-math flags (`bitcode.rs` `FMF_FAST` is all five).
pub const NNAN: u8 = 1 << 1;
pub const NINF: u8 = 1 << 2;
pub const NSZ: u8 = 1 << 3;
pub const FAST: u8 = 0x1F;
/// `fcmp oeq`.
pub const OEQ: u8 = 1;
/// `fcmp ueq`.
pub const UEQ: u8 = 9;
/// Nearest even, by its long name in double operations: [`Query::uninterpreted`] reads
/// `RNE` as an f32 operation's.
///
/// [`Query::uninterpreted`]: super::smt::Query::uninterpreted
const RN64: &str = "roundNearestTiesToEven";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denormals {
    Preserve,
    Flush,
    /// One reading for every operation: two choices, inputs and outputs.
    Uniform,
    /// Each operation's own two choices.
    Any,
    /// Arithmetic flushes (`true`) or keeps them; each compare, minimum and maximum
    /// decides on its own: what a zero test may read that the product does not.
    Tests(bool),
}

/// What asks whether denormals are flushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    Input,
    Output,
    TestInput,
    TestOutput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fusion {
    Unfused,
    Fused,
    Any,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FastMath {
    /// The flags change nothing (the kindest reading; what `dxil.rs` does).
    Plain,
    Poison,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    pub denormals: Denormals,
    pub fmad: Fusion,
    pub fast: FastMath,
    /// Every freedom but the denormals' taken the console's way: FMad fused, the flags
    /// read as none, a conversion out of range saturated, a shift by the width or more
    /// masked, the zeros of FMin and FMax and of Saturate as the console orders them, a
    /// division exact, Frc's 1 kept. A counterexample on a free host that this one proves
    /// is made of the host's freedom only.
    pub strict: bool,
}

impl Profile {
    /// What `difftest/dxil.rs` runs: denormals kept, FMad not fused, flags read as none.
    pub const INTERPRETER: Profile = Profile { denormals: Denormals::Preserve, fmad: Fusion::Unfused, fast: FastMath::Plain, strict: false };

    /// A D3D12 host with `denormals`, FMad and the flags as free as DXIL leaves them.
    pub const fn d3d(denormals: Denormals) -> Profile {
        Profile { denormals, fmad: Fusion::Any, fast: FastMath::Poison, strict: false }
    }

    /// A host with `denormals` and every other choice the console's.
    pub const fn strict(denormals: Denormals) -> Profile {
        Profile { denormals, fmad: Fusion::Fused, fast: FastMath::Plain, strict: true }
    }

    /// A host with `denormals` and every other choice fixed as `dxil.rs` makes it.
    pub const fn fixed(denormals: Denormals) -> Profile {
        Profile { denormals, ..Profile::INTERPRETER }
    }

    pub fn name(self) -> String {
        let d = match self.denormals {
            Denormals::Preserve => "kept",
            Denormals::Flush => "flushed",
            Denormals::Uniform => "one way for all",
            Denormals::Any => "per operation",
            Denormals::Tests(false) => "kept, tests free",
            Denormals::Tests(true) => "flushed, tests free",
        };
        let rest = if self.strict { ", every other choice the console's" } else { "" };
        format!("host denormals {d}{rest}")
    }
}

/// The console's MODE in each instantiation: as `spec.rs` and both interpreters have it,
/// as the title sets it, and that with the zero test before the flush. (The mixed MODEs,
/// inputs flushed and outputs kept or the other way, have no D3D12 counterpart:
/// `fp32-denorm-mode` is `preserve`, `ftz` or `any`.)
pub const MODES: [Mode; 3] = [Mode::SPEC, Mode::TITLE, Mode { zero_test: ZeroTest::BeforeFlush, ..Mode::TITLE }];
/// The host in each instantiation.
pub const PROFILES: [Profile; 6] = [
    Profile::d3d(Denormals::Preserve),
    Profile::d3d(Denormals::Flush),
    Profile::d3d(Denormals::Uniform),
    Profile::d3d(Denormals::Any),
    Profile::d3d(Denormals::Tests(false)),
    Profile::d3d(Denormals::Tests(true)),
];

/// The host's operations on `Float32` terms, into a question.
pub struct Host<'a> {
    pub q: &'a mut Query,
    pub p: Profile,
    /// The choices the host made, which a counterexample shows.
    pub choices: Vec<String>,
    uniform: Option<(String, String)>,
}

impl<'a> Host<'a> {
    pub fn new(q: &'a mut Query, p: Profile) -> Self {
        Host { q, p, choices: Vec::new(), uniform: None }
    }

    /// A free choice of the host, or on a strict host `console`, the console's.
    pub fn choose_or(&mut self, stem: &str, sort: &str, console: &str) -> String {
        if self.p.strict { console.to_string() } else { self.choose(stem, sort) }
    }

    /// A free choice of the host, of `sort`, which a counterexample shows.
    pub fn choose(&mut self, stem: &str, sort: &str) -> String {
        let c = self.q.fresh(stem, sort);
        self.q.ask(&c);
        self.choices.push(c.clone());
        c
    }

    /// Whether an operation flushes the denormals it reads or writes.
    fn flushes(&mut self, r: Reading) -> String {
        let output = matches!(r, Reading::Output | Reading::TestOutput);
        let test = matches!(r, Reading::TestInput | Reading::TestOutput);
        match self.p.denormals {
            Denormals::Preserve => "false".into(),
            Denormals::Flush => "true".into(),
            Denormals::Tests(arith) if !test => arith.to_string(),
            Denormals::Any | Denormals::Tests(_) => self.choose(if output { "dout" } else { "din" }, "Bool"),
            Denormals::Uniform => {
                if self.uniform.is_none() {
                    let both = (self.choose("din", "Bool"), self.choose("dout", "Bool"));
                    self.uniform = Some(both);
                }
                let (d, o) = self.uniform.clone().expect("chosen");
                if output { o } else { d }
            }
        }
    }

    pub fn bind(&mut self, term: &str) -> String {
        self.q.bind("h", "Float32", term)
    }

    /// `op` (`fp.add`, `fp.sub`, `fp.mul`) of `xs` with fast-math `flags`.
    pub fn arith(&mut self, op: &str, xs: &[&str], flags: u8) -> String {
        let d = self.flushes(Reading::Input);
        let read: Vec<String> = xs.iter().map(|x| format!("(fl {d} {x})")).collect();
        let o = self.flushes(Reading::Output);
        let r = self.bind(&format!("(fl {o} ({op} RNE {}))", read.join(" ")));
        self.flagged(&r, xs, flags)
    }

    /// `r` of operands `xs` under fast-math `flags`.
    fn flagged(&mut self, r: &str, xs: &[&str], flags: u8) -> String {
        if flags == 0 || self.p.fast == FastMath::Plain {
            return r.to_string();
        }
        let all: Vec<&str> = xs.iter().copied().chain([r]).collect();
        let mut poison: Vec<String> = Vec::new();
        if flags & NNAN != 0 {
            poison.extend(all.iter().map(|x| format!("(fp.isNaN {x})")));
        }
        if flags & NINF != 0 {
            poison.extend(all.iter().map(|x| format!("(fp.isInfinite {x})")));
        }
        let mut r = r.to_string();
        if flags & NSZ != 0 {
            let sign = self.choose("nsz", "Bool");
            r = self.bind(&format!("(ite (fp.isZero {r}) (ite {sign} nz pz) {r})"));
        }
        if poison.is_empty() {
            return r;
        }
        let any = self.choose("poison", "Float32");
        self.bind(&format!("(ite (or {}) {any} {r})", poison.join(" ")))
    }

    /// Whether a product and a sum with unsafe algebra are fused.
    pub fn contracts(&mut self) -> String {
        match self.p.fast {
            FastMath::Plain => "false".into(),
            FastMath::Poison => self.choose("contract", "Bool"),
        }
    }

    /// `dx.op` FMad (46).
    pub fn fmad(&mut self, a: &str, b: &str, c: &str) -> String {
        let fused = match self.p.fmad {
            Fusion::Unfused => "false".to_string(),
            Fusion::Fused => "true".to_string(),
            Fusion::Any => self.choose("fused", "Bool"),
        };
        let one = self.arith("fp.fma", &[a, b, c], 0);
        let product = self.arith("fp.mul", &[a, b], 0);
        let two = self.arith("fp.add", &[&product, c], 0);
        self.bind(&format!("(ite {fused} {one} {two})"))
    }

    /// `fcmp` with LLVM predicate `pred` (bit 0 equal, 1 greater, 2 less, 3 unordered).
    pub fn cmp(&mut self, pred: u8, a: &str, b: &str) -> String {
        let d = self.flushes(Reading::TestInput);
        let (x, y) = (format!("(fl {d} {a})"), format!("(fl {d} {b})"));
        let parts = [(1, format!("(fp.eq {x} {y})")), (2, format!("(fp.gt {x} {y})")), (4, format!("(fp.lt {x} {y})")), (8, format!("(or (fp.isNaN {x}) (fp.isNaN {y}))"))];
        let held: Vec<String> = parts.into_iter().filter(|(bit, _)| pred & bit != 0).map(|(_, t)| t).collect();
        self.q.bind("c", "Bool", &format!("(or false {})", held.join(" ")))
    }

    /// `dx.op` FMax (35, `max`) or FMin (36).
    pub fn min_max(&mut self, a: &str, b: &str, max: bool) -> String {
        let d = self.flushes(Reading::TestInput);
        let (x, y) = (format!("(fl {d} {a})"), format!("(fl {d} {b})"));
        let first = self.choose_or("zero", "Bool", &format!("(= (fp.isNegative {x}) {})", !max));
        let order = if max { "fp.gt" } else { "fp.lt" };
        let o = self.flushes(Reading::TestOutput);
        let r = format!("(ite (fp.isNaN {x}) {y} (ite (fp.isNaN {y}) {x} (ite (and (fp.isZero {x}) (fp.isZero {y})) (ite {first} {x} {y}) (ite ({order} {x} {y}) {x} {y}))))");
        self.bind(&format!("(fl {o} {r})"))
    }

    /// `fsub -0, x`, the negation of LLVM 3.7 (it has no `fneg`): `-x` for a number, a
    /// NaN for a NaN (its sign and payload the host's).
    pub fn neg(&mut self, a: &str) -> String {
        let x = self.flushed(a, Reading::Input);
        let r = self.flushed(&format!("(fp.neg {x})"), Reading::Output);
        self.bind(&r)
    }

    /// `dx.op` FAbs (6): the sign cleared.
    pub fn abs(&mut self, a: &str) -> String {
        format!("(fp.abs {a})")
    }

    /// `x` read and a result written as this host treats denormals.
    fn flushed(&mut self, x: &str, r: Reading) -> String {
        let d = self.flushes(r);
        format!("(fl {d} {x})")
    }

    /// `dx.op` Round_ne, Round_ni, Round_pi, Round_z (26 to 29): to an integral float.
    pub fn round(&mut self, rm: &str, a: &str) -> String {
        let x = self.flushed(a, Reading::Input);
        let r = self.flushed(&format!("(fp.roundToIntegral {rm} {x})"), Reading::Output);
        self.bind(&r)
    }

    /// `dx.op` Frc (22): `x - floor(x)` rounded; where that is 1, 1 or the largest float
    /// below it (D3D keeps the result below 1; whether by that is the host's).
    pub fn frc(&mut self, a: &str) -> String {
        let x = self.flushed(a, Reading::Input);
        let r = self.bind(&format!("(fp.sub RNE {x} (fp.roundToIntegral RTN {x}))"));
        let below = self.choose_or("below_one", "Bool", "false");
        let r = self.flushed(&format!("(ite (and {below} (fp.eq {r} (f #x3f800000))) (f #x3f7fffff) {r})"), Reading::Output);
        self.bind(&r)
    }

    /// `dx.op` Saturate (7): to `[0, 1]`, a NaN to +0; the sign of a zero is the host's.
    pub fn saturate(&mut self, a: &str) -> String {
        let x = self.flushed(a, Reading::Input);
        let sign = self.choose_or("zero_sign", "Bool", &format!("(fp.isNegative {x})"));
        let zero = format!("(ite {sign} nz pz)");
        self.bind(&format!("(ite (or (fp.isNaN {x}) (fp.lt {x} pz)) pz (ite (fp.gt {x} (f #x3f800000)) (f #x3f800000) (ite (fp.isZero {x}) {zero} {x})))"))
    }

    /// `fpext` of an f32 to a double: exact, a denormal read as the host's f32 operations
    /// read one.
    pub fn widen(&mut self, a: &str) -> String {
        let x = self.flushed(a, Reading::Input);
        self.q.bind("d", "Float64", &format!("((_ to_fp 11 53) {RN64} {x})"))
    }

    /// `fptrunc` of a double to an f32: rounded to nearest even, a denormal result written
    /// as the host's f32 operations write one.
    pub fn narrow(&mut self, a: &str) -> String {
        let r = self.flushed(&format!("((_ to_fp 8 24) {RN64} {a})"), Reading::Output);
        self.bind(&r)
    }

    /// `op` (`fp.add`, `fp.sub`, `fp.mul`) of two doubles, IEEE binary64 to nearest even.
    /// (No double the exact multiply-add makes is a denormal, so the host's treatment of
    /// double denormals does not enter: `smt_fma.rs`.)
    pub fn arith64(&mut self, op: &str, x: &str, y: &str) -> String {
        self.q.bind("d", "Float64", &format!("({op} {RN64} {x} {y})"))
    }

    /// `fcmp` of two doubles with LLVM predicate `pred`.
    pub fn cmp64(&mut self, pred: u8, x: &str, y: &str) -> String {
        let parts = [(1, format!("(fp.eq {x} {y})")), (2, format!("(fp.gt {x} {y})")), (4, format!("(fp.lt {x} {y})")), (8, format!("(or (fp.isNaN {x}) (fp.isNaN {y}))"))];
        let held: Vec<String> = parts.into_iter().filter(|(bit, _)| pred & bit != 0).map(|(_, t)| t).collect();
        self.q.bind("c", "Bool", &format!("(or false {})", held.join(" ")))
    }

    /// The bits of a double: any whose double it is (a NaN's are the host's).
    pub fn bits64(&mut self, a: &str) -> String {
        let w = self.q.fresh("bits", "(_ BitVec 64)");
        self.q.assert(&format!("(= ((_ to_fp 11 53) {w}) {a})"));
        w
    }

    /// `fdiv`: the quotient rounded to nearest even, then up to two floats away where it is
    /// finite and not zero (D3D's 2.5 ULP for a division; not re-read for this work).
    pub fn div(&mut self, a: &str, b: &str) -> String {
        let d = self.flushes(Reading::Input);
        let r = self.bind(&format!("(fp.div RNE (fl {d} {a}) (fl {d} {b}))"));
        let w = self.q.fresh("quotient", "(_ BitVec 32)");
        self.q.assert(&format!("(= (f {w}) {r})"));
        let step = self.choose_or("ulps", "(_ BitVec 32)", "#x00000000");
        self.q.assert(&format!("(or (= {step} #x00000000) (= {step} #x00000001) (= {step} #x00000002) (= {step} #xffffffff) (= {step} #xfffffffe))"));
        let near = format!("(f (bvadd {w} {step}))");
        let moved = format!("(and (fp.isNormal {r}) (fp.isNormal {near}) (= (fp.isNegative {r}) (fp.isNegative {near})))");
        let o = self.flushes(Reading::Output);
        self.bind(&format!("(fl {o} (ite {moved} {near} {r}))"))
    }
}

/// A legacy product as `lower.rs` `legacy_mul` emits it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    /// `a == 0 || b == 0 ? +0 : a * b`: `LARP_LEGACY_MUL_FORM=or`, RDNA 4's default
    /// (lower.rs:5921, 5944-5950, 5957).
    Or,
    /// `min(|a|, |b|) == 0 ? +0 : a * b`, the default (lower.rs:5921, 5951-5957).
    MinAbs,
    /// `(b == 0 ? +0 : a) * (a == 0 ? +0 : b)`: `masked` (lower.rs:5913-5920).
    Masked,
    /// `a * b` with every fast-math flag: `fast` (lower.rs:5910-5912).
    Fast,
    /// `a * b`: `LARP_FAST_LEGACY_MUL=1` (lower.rs:5906-5908), and `=guarded` where no
    /// factor comes from an operation that makes infinities (lower.rs:5958-5960,
    /// proofs.rs:295-299).
    Plain,
    /// `b == 0 ? +0 : a * b`, `a` a constant `float_value` finds finite and not zero
    /// (lower.rs:5922-5941, 5957; bitcode.rs:439-451).
    ByConstant,
}

pub const FORMS: [Form; 6] = [Form::MinAbs, Form::Or, Form::ByConstant, Form::Masked, Form::Fast, Form::Plain];

/// The zero test of `form` around the product `m` of `a` and `b`, or the whole product
/// where the form has no select.
pub fn legacy(h: &mut Host, form: Form, a: &str, b: &str) -> String {
    match form {
        Form::Fast => h.arith("fp.mul", &[a, b], FAST),
        Form::Plain => h.arith("fp.mul", &[a, b], 0),
        Form::Masked => {
            let (za, zb) = (h.cmp(OEQ, a, "pz"), h.cmp(OEQ, b, "pz"));
            let (a, b) = (format!("(ite {zb} pz {a})"), format!("(ite {za} pz {b})"));
            h.arith("fp.mul", &[&a, &b], 0)
        }
        Form::Or | Form::MinAbs | Form::ByConstant => {
            let m = h.arith("fp.mul", &[a, b], 0);
            let z = zero_test(h, form, a, b);
            format!("(ite {z} pz {m})")
        }
    }
}

pub fn zero_test(h: &mut Host, form: Form, a: &str, b: &str) -> String {
    match form {
        Form::Or => {
            let (za, zb) = (h.cmp(OEQ, a, "pz"), h.cmp(OEQ, b, "pz"));
            format!("(or {za} {zb})")
        }
        Form::ByConstant => h.cmp(OEQ, b, "pz"),
        _ => {
            let (x, y) = (h.abs(a), h.abs(b));
            let least = h.min_max(&x, &y, false);
            h.cmp(OEQ, &least, "pz")
        }
    }
}

/// How `lower.rs` emits a console fused multiply-add (`LARP_FMA_FORM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FmaForm {
    /// `dx.op` FMad (lower.rs:5669).
    FMad,
    /// `fmul` then `fadd`, each with every fast-math flag (lower.rs:5670, 5673-5674).
    Fast,
    /// `fmul` then `fadd` (lower.rs:5671, 5673-5674).
    Split,
    /// The product exact in f64, the sum rounded to odd, then to nearest f32
    /// (`lower.rs` `exact_fma`).
    Exact,
}

pub fn fma(h: &mut Host, form: FmaForm, a: &str, b: &str, c: &str) -> String {
    match form {
        FmaForm::FMad => h.fmad(a, b, c),
        FmaForm::Exact => exact_fma(h, a, b, c),
        FmaForm::Split => {
            let m = h.arith("fp.mul", &[a, b], 0);
            h.arith("fp.add", &[&m, c], 0)
        }
        FmaForm::Fast => {
            let contract = h.contracts();
            let one = h.arith("fp.fma", &[a, b, c], FAST);
            let m = h.arith("fp.mul", &[a, b], FAST);
            let two = h.arith("fp.add", &[&m, c], FAST);
            h.bind(&format!("(ite {contract} {one} {two})"))
        }
    }
}

/// `lower.rs` `exact_fma`: the f32s widened, their product, then [`odd_sum`] of it and
/// the third.
pub fn exact_fma(h: &mut Host, a: &str, b: &str, c: &str) -> String {
    let (a, b, c) = (h.widen(a), h.widen(b), h.widen(c));
    let p = h.arith64("fp.mul", &a, &b);
    odd_sum(h, &p, &c)
}

/// `lower.rs` `exact_fma` past the product: the TwoSum of the doubles `p` and `c`, the
/// sum rounded to odd by the error, then narrowed to an f32.
pub fn odd_sum(h: &mut Host, p: &str, c: &str) -> String {
    let [s, .., e] = two_sum(h, p, c);
    let exact = h.cmp64(UEQ, &e, "(_ +zero 11 53)");
    let (sb, eb) = (h.bits64(&s), h.bits64(&e));
    let odd = format!("(bvor (bvsub {sb} (bvlshr (bvxor {sb} {eb}) #x000000000000003f)) #x0000000000000001)");
    h.narrow(&format!("((_ to_fp 11 53) (ite {exact} {sb} {odd}))"))
}

/// `lower.rs` `two_sum` of the doubles `x` and `y`: the sum, its two parts, their errors,
/// and the error of the sum.
pub fn two_sum(h: &mut Host, x: &str, y: &str) -> [String; 6] {
    let s = h.arith64("fp.add", x, y);
    let y_part = h.arith64("fp.sub", &s, x);
    let x_part = h.arith64("fp.sub", &s, &y_part);
    let x_error = h.arith64("fp.sub", x, &x_part);
    let y_error = h.arith64("fp.sub", y, &y_part);
    let e = h.arith64("fp.add", &x_error, &y_error);
    [s, y_part, x_part, x_error, y_error, e]
}

/// `lower.rs` `fused_legacy`: `+0 + c` where the guard `form` finds a factor zero, else
/// [`exact_fma`].
pub fn fused_legacy_exact(h: &mut Host, form: Form, a: &str, b: &str, c: &str) -> String {
    let fused = exact_fma(h, a, b, c);
    let z = zero_test(h, form, a, b);
    let plus = h.arith("fp.add", &["pz", c], 0);
    format!("(ite {z} {plus} {fused})")
}

/// The console's value of table entry `name` in one lane, the old destination operand
/// `old`.
pub fn console(name: &str, old: usize) -> Expr {
    let entry = table::entry(name).unwrap_or_else(|| panic!("no entry {name}"));
    in_lane(&entry.writes[0].value, old)
}

/// GFX10.3's reading of VOP2 0x06 and VOP3 0x140 (`v_fmac_legacy_f32`,
/// `v_fma_legacy_f32`: LLVM and ACO, `table.rs` `v_mac_legacy_f32`): +0 + c where a
/// factor is a zero, else the fused product and sum.
pub fn fused_legacy() -> Expr {
    let s = |k| Box::new(Expr::Src(k));
    let zero = |k| Box::new(Expr::Cmp(Cond::Eq, Num::F32, s(k), Box::new(Expr::Imm(0))));
    let either = Box::new(Expr::Bin(Bin::Or, zero(0), zero(1)));
    Expr::Select(either, Box::new(Expr::Bin(Bin::FAdd, Box::new(Expr::Imm(0)), s(2))), Box::new(Expr::Tri(Tri::Fma, s(0), s(1), s(2))))
}

/// A claim: the console's `console` (over operands `s0`, `s1`...) is what `host` makes of
/// the same operands read as floats, wherever `facts` hold.
pub struct Case {
    pub name: String,
    pub console: Expr,
    pub operands: usize,
    pub facts: String,
    pub host: Box<dyn Fn(&mut Host, &[String]) -> String>,
    /// Try first a proof with sums and products unknown functions (`Query::uninterpreted`).
    pub arith_unknown: bool,
}

impl Case {
    pub fn new(name: &str, console: Expr, operands: usize, host: impl Fn(&mut Host, &[String]) -> String + 'static) -> Case {
        Case { name: name.to_string(), console, operands, facts: "true".into(), host: Box::new(host), arith_unknown: false }
    }

    pub fn under(self, facts: &str) -> Case {
        Case { facts: facts.to_string(), ..self }
    }
}

/// The legacy product in `form` against the console's `v_mul_legacy_f32`.
pub fn legacy_case(form: Form) -> Case {
    let case = Case::new(&format!("legacy product, {form:?}"), console("v_mul_legacy_f32", 2), 2, move |h, x| legacy(h, form, &x[0], &x[1]));
    match form {
        Form::ByConstant => case.under("(not (or (fp.isNaN (f s0)) (fp.isInfinite (f s0)) (fp.isZero (f s0))))"),
        _ => case,
    }
}

/// `v_mul_f32` as `fmul`: what every float operation shares with the legacy product.
pub fn product_case() -> Case {
    Case::new("v_mul_f32 as fmul", console("v_mul_f32", 2), 2, |h, x| h.arith("fp.mul", &[&x[0], &x[1]], 0))
}

/// A register by itself: the plain product (lower.rs:5903-5905).
pub fn square_case() -> Case {
    let square = Expr::Bin(Bin::LegacyMul, Box::new(Expr::Src(0)), Box::new(Expr::Src(0)));
    Case::new("legacy product of a register by itself, fmul", square, 1, |h, x| h.arith("fp.mul", &[&x[0], &x[0]], 0))
}

/// `v_fma_f32` in `form`.
pub fn fma_case(form: FmaForm) -> Case {
    Case::new(&format!("v_fma_f32, {form:?}"), console("v_fma_f32", 3), 3, move |h, x| fma(h, form, &x[0], &x[1], &x[2]))
}

/// `v_mac_legacy_f32` as `lower.rs` lowers it (the guard, then `fadd`; lower.rs:11392-11395,
/// and `v_mad_legacy_f32` the same, 11399-11411), against the table's entry or GFX10.3's
/// fused reading.
pub fn mac_legacy_case(fused: bool) -> Case {
    let (name, expr) = if fused { ("v_mac_legacy_f32 read as GFX10.3's fused v_fmac_legacy_f32", fused_legacy()) } else { ("v_mac_legacy_f32 as the table has it", console("v_mac_legacy_f32", 2)) };
    let case = Case::new(name, expr, 3, |h, x| {
        let m = legacy(h, Form::MinAbs, &x[0], &x[1]);
        h.arith("fp.add", &[&m, &x[2]], 0)
    });
    Case { arith_unknown: true, ..case }
}

/// Whether `case` holds under the console's `mode` and the host's `profile`.
pub fn decide(z3: &Solver, case: &Case, mode: Mode, profile: Profile) -> (Verdict, Duration) {
    let mut q = Query::new();
    let src: Vec<String> = (0..case.operands).map(|k| format!("s{k}")).collect();
    for s in &src {
        q.declare(s, "(_ BitVec 32)");
        q.ask(s);
    }
    let console = match Words::new(&mut q, mode, src.clone()).float(&case.console) {
        Ok(term) => term,
        Err(why) => return (Verdict::OutOfDomain(why), Duration::ZERO),
    };
    let floats: Vec<String> = src.iter().map(|s| format!("(f {s})")).collect();
    let host = (case.host)(&mut Host::new(&mut q, profile), &floats);
    q.define("console", "Float32", &console);
    q.define("host", "Float32", &host);
    q.ask("console");
    q.ask("host");
    q.assert(&case.facts);
    let name = format!("{} ({}, {})", case.name, mode.name(), profile.name());
    let operands: Vec<&str> = src.iter().map(String::as_str).collect();
    match case.arith_unknown {
        true => z3.prove_abstracted(&name, q, "(= console host)", &operands, &VALUES),
        false => z3.prove_staged(&name, q, "(= console host)", &operands, &VALUES),
    }
}

/// A `proofs.rs` `Fact` of a float as constants of a question: its bounds, whether it may
/// be a NaN, whether a negative tiny value (-0, a negative denormal).
pub struct Fact {
    lo: String,
    hi: String,
    nan: String,
    neg: String,
}

/// The least normal float, `proofs.rs` `TINY`.
const TINY: &str = "((_ to_fp 8 24) #x00800000)";

impl Fact {
    /// A fact named `name`, as `Fact::new` makes them: bounds that are numbers, neither -0
    /// nor a denormal, in order; negative tiny values only where the range holds zero.
    pub fn declare(q: &mut Query, name: &str) -> Fact {
        let f = Fact { lo: format!("{name}.lo"), hi: format!("{name}.hi"), nan: format!("{name}.nan"), neg: format!("{name}.neg") };
        for (x, sort) in [(&f.lo, "Float32"), (&f.hi, "Float32"), (&f.nan, "Bool"), (&f.neg, "Bool")] {
            q.declare(x, sort);
            q.ask(x);
        }
        for bound in [&f.lo, &f.hi] {
            q.assert(&format!("(and (not (fp.isNaN {bound})) (not (fp.isSubnormal {bound})) (not (and (fp.isZero {bound}) (fp.isNegative {bound}))))"));
        }
        q.assert(&format!("(fp.leq {} {})", f.lo, f.hi));
        q.assert(&format!("(=> {} {})", f.neg, f.tiny()));
        f
    }

    /// `Fact::holds` of the tests: `x` is one of the values the fact allows.
    pub fn holds(&self, x: &str) -> String {
        format!(
            "(ite (fp.isNaN {x}) {} (and (fp.leq {} {x}) (fp.leq {x} {}) (or {} (not (and (fp.isNegative {x}) (fp.lt (fp.abs {x}) {TINY}))))))",
            self.nan, self.lo, self.hi, self.neg
        )
    }

    /// May be a zero or a denormal (proofs.rs:74-76).
    fn tiny(&self) -> String {
        format!("(and (fp.leq {} pz) (fp.geq {} pz))", self.lo, self.hi)
    }

    /// Its sign bit is clear wherever it is a number (proofs.rs:79-81).
    fn clean(&self) -> String {
        format!("(and (fp.geq {} pz) (not {}))", self.lo, self.neg)
    }

    /// A number and not an infinite one (proofs.rs:83-90).
    fn finite(&self) -> String {
        format!("(and (not {}) (not (fp.isInfinite {})) (not (fp.isInfinite {})))", self.nan, self.lo, self.hi)
    }

    /// Finite and never tiny: a number, neither a zero nor a denormal nor infinite.
    fn finite_non_zero(&self) -> String {
        format!("(and {} (not {}))", self.finite(), self.tiny())
    }
}

/// `proofs.rs` `tests` (173-176): whether the legacy product of facts `a` and `b` must test
/// each factor.
pub fn tests(a: &Fact, b: &Fact) -> (String, String) {
    let test = |x: &Fact, other: &Fact| format!("(and {} (not (and {} {} {})))", x.tiny(), x.clean(), other.clean(), other.finite());
    (test(a, b), test(b, a))
}

/// A wrong `tests`: no test at all where either factor is finite and never tiny, the
/// reasoning "one factor is finite and not zero, so the product is the plain one", which
/// `-2 x +0 = -0` (the legacy product +0) refutes.
pub fn wrong_tests(a: &Fact, b: &Fact) -> (String, String) {
    let either = format!("(or {} {})", a.finite_non_zero(), b.finite_non_zero());
    (format!("(not {either})"), format!("(not {either})"))
}

/// The legacy product of `a` and `b` after `Module::prove_legacy_products` (proofs.rs:278-312)
/// with tests `left` (`(ta, tb)`) of the guard `form` the lowering wrote: the guard as it
/// was where both are left, one compare of the factor left (proofs.rs:305), or the plain
/// product (proofs.rs:295-299). The product is one instruction, shared.
pub fn proved(h: &mut Host, form: Form, a: &str, b: &str, left: &(String, String)) -> String {
    let m = h.arith("fp.mul", &[a, b], 0);
    let both = zero_test(h, form, a, b);
    let (za, zb) = (h.cmp(OEQ, a, "pz"), h.cmp(OEQ, b, "pz"));
    let (ta, tb) = left;
    format!("(ite (and {ta} {tb}) (ite {both} pz {m}) (ite {ta} (ite {za} pz {m}) (ite {tb} (ite {zb} pz {m}) {m})))")
}

/// Which side of a proof of the legacy product's tests is held against which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Against {
    /// The console's `v_mul_legacy_f32` under a MODE.
    Console(Mode),
    /// The guard as the lowering wrote it, on the same host (refinement of the rewrite).
    Guard,
}

/// Whether the tests `rule` leaves (`tests` or [`wrong_tests`]) give, for every pair of
/// facts and of values they allow, what `against` gives.
pub fn decide_tests(z3: &Solver, name: &str, rule: fn(&Fact, &Fact) -> (String, String), form: Form, against: Against, profile: Profile) -> (Verdict, Duration) {
    let mut q = Query::new();
    for s in ["s0", "s1"] {
        q.declare(s, "(_ BitVec 32)");
        q.ask(s);
    }
    let (fa, fb) = (Fact::declare(&mut q, "a"), Fact::declare(&mut q, "b"));
    q.assert(&fa.holds("(f s0)"));
    q.assert(&fb.holds("(f s1)"));
    let left = rule(&fa, &fb);
    let ta = q.define("ta", "Bool", &left.0);
    let tb = q.define("tb", "Bool", &left.1);
    q.ask(&ta);
    q.ask(&tb);
    let want = match against {
        Against::Console(mode) => {
            Words::new(&mut q, mode, vec!["s0".into(), "s1".into()]).float(&console("v_mul_legacy_f32", 2)).expect("a pure entry")
        }
        Against::Guard => String::new(),
    };
    let mut h = Host::new(&mut q, profile);
    let got = proved(&mut h, form, "(f s0)", "(f s1)", &(ta, tb));
    let want = if against == Against::Guard { legacy(&mut h, form, "(f s0)", "(f s1)") } else { want };
    q.define("want", "Float32", &want);
    q.define("got", "Float32", &got);
    q.ask("want");
    q.ask("got");
    z3.prove_staged(name, q, "(= want got)", &["s0", "s1"], &VALUES)
}
