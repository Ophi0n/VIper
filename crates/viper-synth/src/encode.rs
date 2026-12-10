//! The language in SMT-LIB, by a walk over the tree: every value is a bit-vector (a float
//! its bits), with beside it whether it is defined (not poison).
//!
//! A [`Model`] is an [`Env`] where the choices may be left free, as the host model of
//! `vir/smt_fp.rs` leaves them: denormals read one way by every operation (`Uniform`), by
//! each operation on its own (`Any`, DXIL's `fp32-denorm-mode` `any`), or by compares,
//! minimum and maximum on their own (`TestsFree`); `fmad` fused or not; the zero
//! `fmin`/`fmax` give of two zeros; the payload of a NaN result. A proof holds for every
//! choice; a counterexample shows the choices that make it.

use crate::eval::Env;
use crate::expr::Expr;
use crate::op::{FPred, IPred, Op};
use crate::smt::Query;
use crate::ty::Ty;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Denormals {
    /// Arithmetic flushes (`arith`) or keeps them, and compares, minimum and maximum
    /// (`tests`).
    Fixed { arith: bool, tests: bool },
    /// One reading for every operation of the expression: two choices, inputs and outputs.
    Uniform,
    /// Each operation's own two choices.
    Any,
    /// Arithmetic fixed; each compare, minimum and maximum chooses on its own.
    TestsFree { arith: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Choice {
    Yes,
    No,
    Free,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Model {
    pub denormals: Denormals,
    /// `fmad` is fused.
    pub fused: Choice,
    /// `fmin`/`fmax` give the first of two zeros of both signs.
    pub zero_first: Choice,
    /// A NaN result is any NaN (the host); else `vir`'s rule (the console).
    pub nan_free: bool,
    pub zero_test_before_flush: bool,
}

fn choice(b: bool) -> Choice {
    if b { Choice::Yes } else { Choice::No }
}

impl Model {
    /// The model that makes every choice as `env` does.
    pub fn exact(env: &Env, nan_free: bool) -> Model {
        Model {
            denormals: Denormals::Fixed {
                arith: env.flush,
                tests: env.test_flush,
            },
            fused: choice(env.fused),
            zero_first: choice(env.zero_first),
            nan_free,
            zero_test_before_flush: env.zero_test_before_flush,
        }
    }

    /// The D3D12 host that `env` is one instance of: NaN payloads and the zero of
    /// `fmin`/`fmax` free.
    pub fn host(env: &Env) -> Model {
        Model {
            zero_first: Choice::Free,
            ..Model::exact(env, true)
        }
    }

    pub fn with_denormals(self, denormals: Denormals) -> Model {
        Model { denormals, ..self }
    }

    pub fn with_fusion(self, fused: Choice) -> Model {
        Model { fused, ..self }
    }

    pub fn name(&self) -> String {
        let d = |on: bool| if on { "flushed" } else { "kept" };
        let mut s = match self.denormals {
            Denormals::Fixed { arith, tests } if arith == tests => {
                format!("denormals {}", d(arith))
            }
            Denormals::Fixed { arith, tests } => {
                format!("denormals {}, tests {}", d(arith), d(tests))
            }
            Denormals::Uniform => "denormals one way for all".to_string(),
            Denormals::Any => "denormals per operation".to_string(),
            Denormals::TestsFree { arith } => format!("denormals {}, tests free", d(arith)),
        };
        s += match self.fused {
            Choice::Yes => ", fmad fused",
            Choice::No => "",
            Choice::Free => ", fmad free",
        };
        s += match self.zero_first {
            Choice::Yes => "",
            Choice::No => ", min/max zeros second",
            Choice::Free => ", min/max zeros free",
        };
        if self.nan_free {
            s += ", NaN payload free";
        }
        if self.zero_test_before_flush {
            s += ", zero test before flush";
        }
        s
    }
}

/// What asks whether a denormal is flushed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reading {
    Input,
    Output,
    TestInput,
    TestOutput,
}

/// An encoded value: its term and whether it is defined.
#[derive(Debug, Clone, PartialEq)]
pub struct Term {
    pub v: String,
    pub def: String,
}

pub fn lit(ty: Ty, x: u64) -> String {
    format!("(_ bv{} {})", x & ty.mask(), ty.bits())
}

fn bool_bv(b: &str) -> String {
    format!("(ite {b} #b1 #b0)")
}

fn and(parts: &[&str]) -> String {
    let real: Vec<&str> = parts.iter().copied().filter(|p| *p != "true").collect();
    match real.len() {
        0 => "true".to_string(),
        1 => real[0].to_string(),
        _ => format!("(and {})", real.join(" ")),
    }
}

pub struct Enc<'q> {
    pub q: &'q mut Query,
    pub m: Model,
    uniform: Option<(String, String)>,
    /// The free choices made, which a counterexample shows.
    pub choices: Vec<String>,
}

impl<'q> Enc<'q> {
    pub fn new(q: &'q mut Query, m: Model) -> Self {
        Enc {
            q,
            m,
            uniform: None,
            choices: Vec::new(),
        }
    }

    fn choose(&mut self, stem: &str, sort: &str) -> String {
        let c = self.q.fresh(stem, sort);
        self.q.ask(&c);
        self.choices.push(c.clone());
        c
    }

    fn pick(&mut self, c: Choice, stem: &str) -> String {
        match c {
            Choice::Yes => "true".into(),
            Choice::No => "false".into(),
            Choice::Free => self.choose(stem, "Bool"),
        }
    }

    /// Whether an operation flushes the denormals it reads or writes: `true`, `false` or a
    /// choice.
    fn flushes(&mut self, r: Reading) -> String {
        let test = matches!(r, Reading::TestInput | Reading::TestOutput);
        let output = matches!(r, Reading::Output | Reading::TestOutput);
        let stem = if output { "dout" } else { "din" };
        match self.m.denormals {
            Denormals::Fixed { arith, tests } => (if test { tests } else { arith }).to_string(),
            Denormals::TestsFree { arith } if !test => arith.to_string(),
            Denormals::Any | Denormals::TestsFree { .. } => self.choose(stem, "Bool"),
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

    fn fl(on: &str, x: String) -> String {
        match on {
            "false" => x,
            "true" => format!("(flush {x})"),
            _ => format!("(fl {on} {x})"),
        }
    }

    fn flush_bits(on: &str, x: &str) -> String {
        match on {
            "false" => x.to_string(),
            _ => format!("(flushbits {on} {x})"),
        }
    }

    /// The bits of float `r`, the result of an operation of `operands`.
    fn bits(&mut self, r: &str, operands: &[&str]) -> String {
        let w = self.q.fresh("w", "(_ BitVec 32)");
        self.q.assert(&format!("(= (f {w}) {r})"));
        if self.m.nan_free {
            return w;
        }
        let rule = operands
            .iter()
            .rev()
            .fold("#x7fc00000".to_string(), |rest, x| {
                format!("(ite (fp.isNaN (f {x})) (bvor {x} #x00400000) {rest})")
            });
        format!("(ite (fp.isNaN {r}) {rule} {w})")
    }

    /// `op` (`fp.add`...) of `operands` with this model's reading of denormals.
    fn arith(&mut self, op: &str, operands: &[&str]) -> String {
        let d = self.flushes(Reading::Input);
        let read: Vec<String> = operands
            .iter()
            .map(|x| Self::fl(&d, format!("(f {x})")))
            .collect();
        let o = self.flushes(Reading::Output);
        let r = self.q.bind(
            "r",
            "Float32",
            &Self::fl(&o, format!("({op} RNE {})", read.join(" "))),
        );
        self.bits(&r, operands)
    }

    fn legacy_mul(&mut self, a: &str, b: &str) -> String {
        let d = self.flushes(Reading::Input);
        let (x, y) = (
            Self::fl(&d, format!("(f {a})")),
            Self::fl(&d, format!("(f {b})")),
        );
        let zero = match self.m.zero_test_before_flush {
            false => format!("(or (fp.isZero {x}) (fp.isZero {y}))"),
            true => format!("(or (fp.isZero (f {a})) (fp.isZero (f {b})))"),
        };
        let o = self.flushes(Reading::Output);
        let product = Self::fl(&o, format!("(fp.mul RNE {x} {y})"));
        let r = self
            .q
            .bind("r", "Float32", &format!("(ite {zero} pz {product})"));
        self.bits(&r, &[a, b])
    }

    fn fcmp(&mut self, p: FPred, a: &str, b: &str) -> String {
        let d = self.flushes(Reading::TestInput);
        let (x, y) = (
            Self::fl(&d, format!("(f {a})")),
            Self::fl(&d, format!("(f {b})")),
        );
        let (lt, eq, gt, uno) = p.holds();
        let parts = [
            (lt, format!("(fp.lt {x} {y})")),
            (eq, format!("(fp.eq {x} {y})")),
            (gt, format!("(fp.gt {x} {y})")),
            (uno, format!("(or (fp.isNaN {x}) (fp.isNaN {y}))")),
        ];
        let held: Vec<String> = parts
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, t)| t)
            .collect();
        bool_bv(&format!("(or false {})", held.join(" ")))
    }

    fn min_max(&mut self, a: &str, b: &str, max: bool, console: bool) -> String {
        let d = self.flushes(Reading::TestInput);
        let (x, y) = (
            self.q.bind("m", "(_ BitVec 32)", &Self::flush_bits(&d, a)),
            self.q.bind("m", "(_ BitVec 32)", &Self::flush_bits(&d, b)),
        );
        let zeros = match (console, max) {
            (true, false) => format!("(bvor {x} {y})"),
            (true, true) => format!("(bvand {x} {y})"),
            (false, _) => {
                let first = self.pick(self.m.zero_first, "zero");
                format!("(ite {first} {x} {y})")
            }
        };
        let (fx, fy) = (format!("(f {x})"), format!("(f {y})"));
        let order = if max {
            format!("(ite (fp.gt {fx} {fy}) {x} {y})")
        } else {
            format!("(ite (fp.gt {fx} {fy}) {y} {x})")
        };
        let r = format!(
            "(ite (fp.isNaN {fx}) {y} (ite (fp.isNaN {fy}) {x} (ite (and (fp.isZero {fx}) (fp.isZero {fy})) {zeros} {order})))"
        );
        let o = self.flushes(Reading::TestOutput);
        Self::flush_bits(&o, &r)
    }

    fn fmad(&mut self, a: &str, b: &str, c: &str) -> String {
        let fused = self.pick(self.m.fused, "fused");
        if fused == "true" {
            return self.arith("fp.fma", &[a, b, c]);
        }
        let product = self.arith("fp.mul", &[a, b]);
        let product = self.q.bind("p", "(_ BitVec 32)", &product);
        let two = self.arith("fp.add", &[&product, c]);
        if fused == "false" {
            return two;
        }
        let one = self.arith("fp.fma", &[a, b, c]);
        format!("(ite {fused} {one} {two})")
    }

    /// `e` over variables `vars` (terms) of types `tys`.
    pub fn expr(&mut self, e: &Expr, vars: &[String], tys: &[Ty]) -> Term {
        match e {
            Expr::Var(k) => Term {
                v: vars[*k].clone(),
                def: "true".into(),
            },
            Expr::Const(t, x) => Term {
                v: lit(*t, *x),
                def: "true".into(),
            },
            Expr::App(op, ret, args) => {
                let terms: Vec<Term> = args.iter().map(|a| self.expr(a, vars, tys)).collect();
                let arg0 = match &args[0] {
                    Expr::Var(k) => tys[*k],
                    Expr::Const(t, _) | Expr::App(_, t, _) => *t,
                };
                let (v, def) = self.app(*op, *ret, arg0, &terms);
                let v = self.q.bind("t", &ret.sort(), &v);
                let def = if def == "true" {
                    def
                } else {
                    self.q.bind("d", "Bool", &def)
                };
                Term { v, def }
            }
        }
    }

    fn app(&mut self, op: Op, ret: Ty, arg0: Ty, t: &[Term]) -> (String, String) {
        let a: Vec<&str> = t.iter().map(|t| t.v.as_str()).collect();
        let defs: Vec<&str> = t.iter().map(|t| t.def.as_str()).collect();
        let all = and(&defs);
        if op == Op::Select {
            let def = and(&[
                defs[0],
                &format!("(ite (= {} #b1) {} {})", a[0], defs[1], defs[2]),
            ]);
            return (format!("(ite (= {} #b1) {} {})", a[0], a[1], a[2]), def);
        }
        let w = arg0.bits();
        let k = |x: u64| lit(arg0, x);
        let shifted = |name: &str| {
            (
                format!("({name} {} {})", a[0], a[1]),
                and(&[&all, &format!("(bvult {} {})", a[1], k(u64::from(w)))]),
            )
        };
        let v = match op {
            Op::Shl => return shifted("bvshl"),
            Op::LShr => return shifted("bvlshr"),
            Op::AShr => return shifted("bvashr"),
            Op::Add => format!("(bvadd {} {})", a[0], a[1]),
            Op::Sub => format!("(bvsub {} {})", a[0], a[1]),
            Op::Mul => format!("(bvmul {} {})", a[0], a[1]),
            Op::And => format!("(bvand {} {})", a[0], a[1]),
            Op::Or => format!("(bvor {} {})", a[0], a[1]),
            Op::Xor => format!("(bvxor {} {})", a[0], a[1]),
            Op::Not => format!("(bvnot {})", a[0]),
            Op::UMin => format!("(ite (bvult {0} {1}) {0} {1})", a[0], a[1]),
            Op::UMax => format!("(ite (bvugt {0} {1}) {0} {1})", a[0], a[1]),
            Op::SMin => format!("(ite (bvslt {0} {1}) {0} {1})", a[0], a[1]),
            Op::SMax => format!("(ite (bvsgt {0} {1}) {0} {1})", a[0], a[1]),
            Op::ICmp(p) => bool_bv(&icmp(p, a[0], a[1])),
            Op::ZExt => format!("((_ zero_extend {}) {})", ret.bits() - w, a[0]),
            Op::SExt => format!("((_ sign_extend {}) {})", ret.bits() - w, a[0]),
            Op::Trunc => format!("((_ extract {} 0) {})", ret.bits() - 1, a[0]),
            Op::Bitcast => a[0].to_string(),
            Op::Ubfe => bfe(a[0], a[1], a[2], "bvlshr"),
            Op::Ibfe => bfe(a[0], a[1], a[2], "bvashr"),
            Op::Bfi => {
                let (o, width) = (
                    format!("(bvand {} #x0000001f)", a[1]),
                    format!("(bvand {} #x0000001f)", a[2]),
                );
                let field = format!("(bvshl (bvsub (bvshl #x00000001 {width}) #x00000001) {o})");
                format!(
                    "(bvor (bvand (bvshl {} {o}) {field}) (bvand {} (bvnot {field})))",
                    a[0], a[3]
                )
            }
            Op::Countbits => (0..32)
                .map(|i| format!("((_ zero_extend 31) ((_ extract {i} {i}) {}))", a[0]))
                .reduce(|s, b| format!("(bvadd {s} {b})"))
                .expect("32 bits"),
            Op::FirstbitLo => (0..32).rev().fold("#xffffffff".to_string(), |rest, i| {
                format!(
                    "(ite (= ((_ extract {i} {i}) {}) #b1) (_ bv{i} 32) {rest})",
                    a[0]
                )
            }),
            Op::FirstbitHi => first_bit_high(a[0]),
            Op::FirstbitSHi => first_bit_high(&format!(
                "(ite (bvslt {0} #x00000000) (bvnot {0}) {0})",
                a[0]
            )),
            Op::UMad => format!("(bvadd (bvmul {} {}) {})", a[0], a[1], a[2]),
            Op::FAdd => self.arith("fp.add", &[a[0], a[1]]),
            Op::FSub => self.arith("fp.sub", &[a[0], a[1]]),
            Op::FMul => self.arith("fp.mul", &[a[0], a[1]]),
            Op::FNeg => self.arith("fp.sub", &["#x80000000", a[0]]),
            Op::FAbs => format!("(bvand {} #x7fffffff)", a[0]),
            Op::Fma => self.arith("fp.fma", &[a[0], a[1], a[2]]),
            Op::FMad => self.fmad(a[0], a[1], a[2]),
            Op::FMin | Op::FMax => self.min_max(a[0], a[1], op == Op::FMax, false),
            Op::CFMin | Op::CFMax => self.min_max(a[0], a[1], op == Op::CFMax, true),
            Op::FCmp(p) => self.fcmp(p, a[0], a[1]),
            Op::LegacyMul => self.legacy_mul(a[0], a[1]),
            Op::CShl => format!("(bvshl {} (bvand {} #x0000001f))", a[0], a[1]),
            Op::CLShr => format!("(bvlshr {} (bvand {} #x0000001f))", a[0], a[1]),
            Op::CAShr => format!("(bvashr {} (bvand {} #x0000001f))", a[0], a[1]),
            Op::CBfeU | Op::CBfeI => console_bfe(a[0], a[1], a[2], op == Op::CBfeI),
            Op::Mul24U => format!(
                "(bvmul (bvand {} #x00ffffff) (bvand {} #x00ffffff))",
                a[0], a[1]
            ),
            Op::Mul24I => format!(
                "(bvmul ((_ sign_extend 8) ((_ extract 23 0) {})) ((_ sign_extend 8) ((_ extract 23 0) {})))",
                a[0], a[1]
            ),
            Op::Select => unreachable!("taken above"),
        };
        (v, all)
    }
}

fn icmp(p: IPred, a: &str, b: &str) -> String {
    let name = match p {
        IPred::Eq => return format!("(= {a} {b})"),
        IPred::Ne => return format!("(not (= {a} {b}))"),
        IPred::Ult => "bvult",
        IPred::Ule => "bvule",
        IPred::Ugt => "bvugt",
        IPred::Uge => "bvuge",
        IPred::Slt => "bvslt",
        IPred::Sle => "bvsle",
        IPred::Sgt => "bvsgt",
        IPred::Sge => "bvsge",
    };
    format!("({name} {a} {b})")
}

fn bfe(value: &str, offset: &str, width: &str, shift: &str) -> String {
    let (o, w) = (
        format!("(bvand {offset} #x0000001f)"),
        format!("(bvand {width} #x0000001f)"),
    );
    let up = format!("(bvshl {value} (bvsub (bvsub #x00000020 {w}) {o}))");
    format!(
        "(ite (= {w} #x00000000) #x00000000 (ite (bvult (bvadd {w} {o}) #x00000020) ({shift} {up} (bvsub #x00000020 {w})) ({shift} {value} {o})))"
    )
}

/// `vir/smt_expr.rs`'s `BfeU`/`BfeI`.
fn console_bfe(a: &str, b: &str, c: &str, signed: bool) -> String {
    let (offset, width) = (
        format!("(bvand {b} #x0000001f)"),
        format!("(bvand {c} #x0000001f)"),
    );
    let field = format!(
        "(ite (= {width} #x00000000) #x00000000 (bvand (bvlshr {a} {offset}) (bvlshr #xffffffff (bvsub #x00000020 {width}))))"
    );
    if !signed {
        return field;
    }
    let up = format!("(bvsub #x00000020 {width})");
    let past = format!("(bvuge (bvadd {offset} {width}) #x00000020)");
    format!(
        "(ite (= {width} #x00000000) #x00000000 (ite {past} (bvashr {a} {offset}) (bvashr (bvshl {field} {up}) {up})))"
    )
}

fn first_bit_high(x: &str) -> String {
    (0..32).fold("#xffffffff".to_string(), |rest, i| {
        format!(
            "(ite (= ((_ extract {i} {i}) {x}) #b1) (_ bv{} 32) {rest})",
            31 - i
        )
    })
}
