//! The built-in problems: Hacker's Delight as Brahma poses it (P1 to P25, with known
//! solutions), and VIper's: the legacy product and its guards, `fma` under facts, the
//! integer idioms the translator emits, sequences of console instructions.
//!
//! A specification is written apart from its known solution where the language allows (the
//! lowest set bit by `firstbitlo` rather than `x & -x`). The baselines are the forms
//! `crates/larp-shader/src/emit/lower.rs` emits, written out by hand from the code
//! (`legacy_mul` and its guards, the `v_mul_*_u24`, `v_mad_*_u24`, `v_bfe_*`, `v_bfi_b32`,
//! `v_bfm_b32`, `v_mbcnt` and `v_med3_i32` arms, `LARP_FMA_FORM`); each is proved against
//! the specification like any form found, which checks the copy.

use crate::enumerate::Grammar;
use crate::eval::Env;
use crate::synth::{Baseline, Freedom, Problem};
use crate::ty::Ty;

fn grammar(ops: &[&str], consts: &[&str], types: &[Ty]) -> Grammar {
    Grammar {
        ops: ops.iter().map(|s| s.to_string()).collect(),
        consts: consts.iter().map(|s| s.to_string()).collect(),
        types: types.to_vec(),
    }
}

fn problem(
    id: &str,
    family: &str,
    title: &str,
    vars: &str,
    spec: &str,
    g: Grammar,
    max_size: usize,
) -> Problem {
    Problem {
        id: id.into(),
        family: family.into(),
        title: title.into(),
        vars: vars.into(),
        spec: spec.into(),
        pre: None,
        spec_env: Env::HOST_KEPT,
        target_envs: vec![Env::HOST_KEPT],
        extra: Vec::new(),
        grammar: g,
        max_size,
        baselines: Vec::new(),
        assumptions: Vec::new(),
        known: None,
        hypotheses: Vec::new(),
        fact_vars: Vec::new(),
    }
}

impl Problem {
    fn known(self, size: usize) -> Problem {
        Problem {
            known: Some(size),
            ..self
        }
    }

    fn when(self, pre: &str) -> Problem {
        Problem {
            pre: Some(pre.into()),
            ..self
        }
    }

    fn baseline(mut self, name: &str, expr: &str) -> Problem {
        self.baselines.push(Baseline {
            name: name.into(),
            expr: expr.into(),
        });
        self
    }

    fn hypothesis(mut self, expr: &str) -> Problem {
        self.hypotheses.push(expr.into());
        self
    }

    fn facts_on(self, vars: &[&str]) -> Problem {
        Problem {
            fact_vars: vars.iter().map(|v| v.to_string()).collect(),
            ..self
        }
    }

    fn envs(self, spec: Env, targets: &[Env]) -> Problem {
        Problem {
            spec_env: spec,
            target_envs: targets.to_vec(),
            ..self
        }
    }

    fn free(self, extra: &[Freedom]) -> Problem {
        Problem {
            extra: extra.to_vec(),
            ..self
        }
    }

    fn assume(self, what: &[&str]) -> Problem {
        Problem {
            assumptions: what.iter().map(|s| s.to_string()).collect(),
            ..self
        }
    }
}

const BRAHMA: [&str; 15] = [
    "add", "sub", "and", "or", "xor", "not", "shl", "lshr", "ashr", "icmp.eq", "icmp.ne",
    "icmp.ult", "icmp.ule", "icmp.slt", "select",
];

fn brahma() -> Grammar {
    grammar(
        &BRAHMA,
        &["0:i32", "1:i32", "-1:i32", "31:i32"],
        &[Ty::I32, Ty::I1],
    )
}

fn dxil_int(extra: &[&str]) -> Grammar {
    let ops: Vec<&str> = BRAHMA
        .iter()
        .copied()
        .chain([
            "mul",
            "umin",
            "umax",
            "smin",
            "smax",
            "countbits",
            "firstbitlo",
            "firstbithi",
        ])
        .collect();
    let consts: Vec<&str> = ["0:i32", "1:i32", "-1:i32", "31:i32"]
        .into_iter()
        .chain(extra.iter().copied())
        .collect();
    grammar(&ops, &consts, &[Ty::I32, Ty::I1])
}

/// The number of leading zeros of `x`, 32 for 0 (Hacker's Delight's `nlz`).
fn nlz(x: &str) -> String {
    format!("(select (icmp.eq {x} 0:i32) 32:i32 (firstbithi {x}))")
}

/// Brahma's 25 problems (Gulwani et al., PLDI 2011), those this language states.
pub fn bench() -> Vec<Problem> {
    let p = |n: &str, title: &str, vars: &str, spec: &str, size: usize, known: usize| {
        problem(
            &format!("hd-p{n}"),
            "hackers-delight",
            title,
            vars,
            spec,
            brahma(),
            size,
        )
        .known(known)
    };
    vec![
        p(
            "01",
            "turn off the rightmost 1-bit",
            "x:i32",
            "(select (icmp.eq x 0:i32) 0:i32 (xor x (shl 1:i32 (firstbitlo x))))",
            3,
            2,
        ),
        p(
            "02",
            "test whether x is of the form 2^n - 1",
            "x:i32",
            "(select (icmp.eq x -1:i32) 0:i32 (and x (not (sub (shl 1:i32 (firstbitlo (not x))) 1:i32))))",
            3,
            2,
        ),
        p(
            "03",
            "isolate the rightmost 1-bit",
            "x:i32",
            "(select (icmp.eq x 0:i32) 0:i32 (shl 1:i32 (firstbitlo x)))",
            3,
            2,
        ),
        p(
            "04",
            "mask of the rightmost 1-bit and the trailing 0s",
            "x:i32",
            "(select (icmp.eq x 0:i32) -1:i32 (sub (shl 2:i32 (firstbitlo x)) 1:i32))",
            3,
            2,
        ),
        p(
            "05",
            "right-propagate the rightmost 1-bit",
            "x:i32",
            "(select (icmp.eq x 0:i32) -1:i32 (or x (sub (shl 1:i32 (firstbitlo x)) 1:i32)))",
            3,
            2,
        ),
        p(
            "06",
            "turn on the rightmost 0-bit",
            "x:i32",
            "(select (icmp.eq x -1:i32) -1:i32 (or x (shl 1:i32 (firstbitlo (not x)))))",
            3,
            2,
        ),
        p(
            "07",
            "isolate the rightmost 0-bit",
            "x:i32",
            "(select (icmp.eq x -1:i32) 0:i32 (shl 1:i32 (firstbitlo (not x))))",
            3,
            3,
        ),
        p(
            "08",
            "mask of the trailing 0s",
            "x:i32",
            "(select (icmp.eq x 0:i32) -1:i32 (sub (shl 1:i32 (firstbitlo x)) 1:i32))",
            3,
            3,
        ),
        p(
            "09",
            "absolute value",
            "x:i32",
            "(select (icmp.slt x 0:i32) (mul x -1:i32) x)",
            4,
            3,
        ),
        p(
            "10",
            "nlz(x) == nlz(y)",
            "x:i32 y:i32",
            "(icmp.eq (firstbithi x) (firstbithi y))",
            3,
            3,
        ),
        p(
            "11",
            "nlz(x) < nlz(y)",
            "x:i32 y:i32",
            &format!("(icmp.ult {} {})", nlz("x"), nlz("y")),
            3,
            3,
        ),
        p(
            "12",
            "nlz(x) <= nlz(y)",
            "x:i32 y:i32",
            &format!("(icmp.ule {} {})", nlz("x"), nlz("y")),
            3,
            3,
        ),
        p(
            "13",
            "sign function",
            "x:i32",
            "(select (icmp.slt x 0:i32) -1:i32 (select (icmp.eq x 0:i32) 0:i32 1:i32))",
            4,
            4,
        ),
        p(
            "14",
            "floor of the average without overflow",
            "x:i32 y:i32",
            "(trunc:i32 (lshr (add (zext:i64 x) (zext:i64 y)) 1:i64))",
            4,
            4,
        ),
        p(
            "15",
            "ceiling of the average without overflow",
            "x:i32 y:i32",
            "(trunc:i32 (lshr (add (add (zext:i64 x) (zext:i64 y)) 1:i64) 1:i64))",
            4,
            4,
        ),
        p(
            "16",
            "maximum of two unsigned integers",
            "x:i32 y:i32",
            "(select (icmp.ule y x) x y)",
            3,
            2,
        ),
        p(
            "17",
            "turn off the rightmost contiguous string of 1-bits",
            "x:i32",
            "(and x (add x (and x (sub 0:i32 x))))",
            4,
            4,
        ),
        p(
            "18",
            "test whether x is a power of 2",
            "x:i32",
            "(icmp.eq (countbits x) 1:i32)",
            4,
            5,
        ),
        p(
            "21",
            "cycle through three values",
            "x:i32 a:i32 b:i32 c:i32",
            "(select (icmp.eq x a) b (select (icmp.eq x b) c a))",
            4,
            4,
        ),
        p("22", "parity", "x:i32", "(and (countbits x) 1:i32)", 5, 8),
        p("23", "population count", "x:i32", "(countbits x)", 5, 16),
        p(
            "24",
            "round up to the next power of 2",
            "x:i32",
            "(select (icmp.ule x 1:i32) x (shl 2:i32 (sub 31:i32 (firstbithi (sub x 1:i32)))))",
            5,
            12,
        ),
        p(
            "25",
            "high word of a 32x32 product",
            "x:i32 y:i32",
            "(trunc:i32 (lshr (mul (zext:i64 x) (zext:i64 y)) 32:i64))",
            4,
            16,
        ),
    ]
}

/// The same with DXIL's own operations (minimum, maximum, bit counts) in the grammar.
pub fn bench_dxil() -> Vec<Problem> {
    let p = |n: &str, title: &str, vars: &str, spec: &str, size: usize, known: usize| {
        problem(
            &format!("hd-dxil-p{n}"),
            "hackers-delight-dxil",
            title,
            vars,
            spec,
            dxil_int(&[]),
            size,
        )
        .known(known)
    };
    vec![
        p(
            "09",
            "absolute value",
            "x:i32",
            "(select (icmp.slt x 0:i32) (mul x -1:i32) x)",
            3,
            2,
        ),
        p(
            "13",
            "sign function",
            "x:i32",
            "(select (icmp.slt x 0:i32) -1:i32 (select (icmp.eq x 0:i32) 0:i32 1:i32))",
            3,
            2,
        ),
        p(
            "16",
            "maximum of two unsigned integers",
            "x:i32 y:i32",
            "(select (icmp.ule y x) x y)",
            2,
            1,
        ),
        p(
            "18",
            "test whether x is a power of 2",
            "x:i32",
            "(icmp.eq (countbits x) 1:i32)",
            3,
            2,
        ),
        p("22", "parity", "x:i32", "(and (countbits x) 1:i32)", 3, 2),
        p("23", "population count", "x:i32", "(countbits x)", 2, 1),
    ]
}

const LEGACY: [&str; 12] = [
    "fmul", "fabs", "fneg", "fmin", "fmax", "fcmp.oeq", "fcmp.une", "fcmp.ueq", "fcmp.one",
    "select", "or", "and",
];
const MINABS: &str = "(select (fcmp.oeq (fmin (fabs a) (fabs b)) 0.0:f32) 0.0:f32 (fmul a b))";
const OR: &str = "(select (or (fcmp.oeq a 0.0:f32) (fcmp.oeq b 0.0:f32)) 0.0:f32 (fmul a b))";
const INT_ZERO_TEST: &str = "(select (icmp.eq (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0:i32) 0.0:f32 (fmul a b))";
const EXPONENT_TEST: &str = "(select (icmp.ult (umin (shl (bitcast:i32 a) 1:i32) (shl (bitcast:i32 b) 1:i32)) 0x01000000:i32) 0.0:f32 (fmul a b))";
const FREEDOMS: [Freedom; 4] = [
    Freedom::Uniform,
    Freedom::PerOperation,
    Freedom::TestsFree,
    Freedom::Zeros,
];

fn legacy_grammar() -> Grammar {
    grammar(
        &LEGACY,
        &["0.0:f32", "-0.0:f32", "1.0:f32"],
        &[Ty::F32, Ty::I1],
    )
}

fn legacy_int_grammar() -> Grammar {
    let ops: Vec<&str> = LEGACY
        .iter()
        .copied()
        .chain(["bitcast", "shl", "umin", "icmp.eq", "icmp.ult"])
        .collect();
    grammar(
        &ops,
        &["0.0:f32", "0:i32", "1:i32", "0x01000000:i32"],
        &[Ty::F32, Ty::I1, Ty::I32],
    )
}

fn second(env: Env) -> Env {
    Env {
        zero_first: false,
        ..env
    }
}

/// Console MODE kept (`vir/spec.rs`), title's MODE (C3), title's with the zero test before
/// the flush (C2 inverted).
fn modes() -> [(&'static str, Env, Env, &'static [&'static str]); 3] {
    let before = Env {
        zero_test_before_flush: true,
        ..Env::CONSOLE_TITLE
    };
    [
        ("kept", Env::CONSOLE_KEPT, Env::HOST_KEPT, &["C1"]),
        (
            "title",
            Env::CONSOLE_TITLE,
            Env::HOST_FLUSHED,
            &["C1", "C2", "C3"],
        ),
        (
            "title-test-before-flush",
            before,
            Env::HOST_FLUSHED,
            &["C1", "C2 inverted", "C3"],
        ),
    ]
}

fn legacy() -> Vec<Problem> {
    let mut out = Vec::new();
    for (name, console, host, assumed) in modes() {
        let general = problem(
            &format!("legacy-mul/{name}"),
            "legacy-mul",
            &format!("v_mul_legacy_f32, console {name}"),
            "a:f32 b:f32",
            "(legacy_mul a b)",
            legacy_grammar(),
            5,
        )
        .envs(console, &[host, second(host)])
        .free(&FREEDOMS)
        .assume(assumed)
        .baseline("minabs", MINABS)
        .baseline("or", OR);
        out.push(general);
        let robust = problem(
            &format!("legacy-mul/{name}/integer-tests"),
            "legacy-mul",
            &format!("v_mul_legacy_f32, console {name}, integer zero tests"),
            "a:f32 b:f32",
            "(legacy_mul a b)",
            legacy_int_grammar(),
            4,
        )
        .envs(
            console,
            &[
                host,
                second(host),
                Env {
                    test_flush: !host.flush,
                    ..host
                },
            ],
        )
        .free(&FREEDOMS)
        .assume(assumed)
        .baseline("minabs", MINABS)
        .baseline("or", OR)
        .hypothesis(INT_ZERO_TEST)
        .hypothesis(EXPONENT_TEST);
        out.push(robust);
    }
    let finite = "(fcmp.olt (fabs k) 0x7f800000:f32)";
    let normal = format!("(and {finite} (fcmp.uge (fabs k) 0x00800000:f32))");
    let by_constant = "(select (fcmp.oeq b 0.0:f32) 0.0:f32 (fmul k b))";
    for (name, console, host, assumed) in modes().into_iter().take(2) {
        let constant = |id: &str, title: &str, pre: &str, size: usize| {
            problem(
                &format!("legacy-mul/{name}/{id}"),
                "legacy-mul-constant",
                &format!("v_mul_legacy_f32 by a constant {title}, console {name}"),
                "k:f32 b:f32",
                "(legacy_mul k b)",
                legacy_grammar(),
                size,
            )
            .when(pre)
            .envs(console, &[host, second(host)])
            .free(&FREEDOMS)
            .assume(assumed)
            .baseline("by-constant", by_constant)
            .facts_on(&["k"])
        };
        let minabs = "(select (fcmp.oeq (fmin (fabs k) (fabs b)) 0.0:f32) 0.0:f32 (fmul k b))";
        let bits = "(and (bitcast:i32 k) 0x7fffffff:i32)";
        let finite_nonzero =
            format!("(and (icmp.ne {bits} 0:i32) (icmp.ult {bits} 0x7f800000:i32))");
        out.push(
            constant(
                "constant-finite-nonzero",
                "finite and not zero as lower.rs tests it (on the bits, a denormal is not zero)",
                &finite_nonzero,
                4,
            )
            .baseline("minabs", minabs),
        );
        out.push(
            constant("constant-normal", "normal", &normal, 3)
                .hypothesis("(fadd (fmul k b) 0.0:f32)"),
        );
    }
    out.push(
        problem(
            "legacy-mac/kept",
            "legacy-mul",
            "v_mul_legacy_f32 then v_add_f32 (v_mac_legacy_f32), console kept",
            "a:f32 b:f32 c:f32",
            "(fadd (legacy_mul a b) c)",
            grammar(
                &["fmul", "fadd", "fabs", "fmin", "fcmp.oeq", "select", "or"],
                &["0.0:f32"],
                &[Ty::F32, Ty::I1],
            ),
            4,
        )
        .envs(Env::CONSOLE_KEPT, &[Env::HOST_KEPT, second(Env::HOST_KEPT)])
        .assume(&["C1", "C4"])
        .baseline("minabs then fadd", &format!("(fadd {MINABS} c)")),
    );
    out
}

fn fma() -> Vec<Problem> {
    let ops = ["fmul", "fadd", "fsub", "fmad", "fneg"];
    let host_free = [
        Env::HOST_KEPT,
        Env {
            fused: true,
            ..Env::HOST_KEPT
        },
    ];
    let flushed_free = [
        Env::HOST_FLUSHED,
        Env {
            fused: true,
            ..Env::HOST_FLUSHED
        },
    ];
    let mut out = Vec::new();
    for (name, console, hosts) in [
        ("kept", Env::CONSOLE_KEPT, host_free),
        ("title", Env::CONSOLE_TITLE, flushed_free),
    ] {
        let p = |id: &str, title: &str, vars: &str, spec: &str, consts: &[&str], size: usize| {
            problem(&format!("fma/{name}/{id}"), "fma", &format!("{title}, console {name}"), vars, spec, grammar(&ops, consts, &[Ty::F32]), size)
                .envs(console, &hosts)
                .free(&[Freedom::PerOperation])
                .assume(&["the owner's driver does not fuse FMad (measured); the target is proved for either choice"])
        };
        out.push(
            p(
                "general",
                "v_fma_f32",
                "a:f32 b:f32 c:f32",
                "(fma a b c)",
                &["0.0:f32"],
                2,
            )
            .baseline("fmad (LARP_FMA_FORM default)", "(fmad a b c)")
            .baseline("split", "(fadd (fmul a b) c)"),
        );
        out.push(
            p(
                "minus-zero",
                "v_fma_f32 a, b, -0",
                "a:f32 b:f32",
                "(fma a b -0.0:f32)",
                &["-0.0:f32", "0.0:f32"],
                2,
            )
            .baseline("fmad", "(fmad a b -0.0:f32)"),
        );
        out.push(
            p(
                "negate",
                "v_fma_f32 x, -1.0, c",
                "x:f32 c:f32",
                "(fma x -1.0:f32 c)",
                &["-1.0:f32"],
                2,
            )
            .baseline("fmad", "(fmad x -1.0:f32 c)"),
        );
        out.push(
            p(
                "decode-normal",
                "v_fma_f32 x, 2.0, -1.0",
                "x:f32",
                "(fma x 2.0:f32 -1.0:f32)",
                &["2.0:f32", "-1.0:f32"],
                2,
            )
            .baseline("fmad", "(fmad x 2.0:f32 -1.0:f32)"),
        );
        for (k, text) in [("2.0", "two"), ("0.5", "half"), ("4.0", "four")] {
            out.push(
                p(
                    &format!("times-{text}"),
                    &format!("v_fma_f32 x, {k}, c"),
                    "x:f32 c:f32",
                    &format!("(fma x {k}:f32 c)"),
                    &[&format!("{k}:f32")],
                    2,
                )
                .baseline("fmad", &format!("(fmad x {k}:f32 c)"))
                .hypothesis(&format!("(fmad x {k}:f32 c)"))
                .facts_on(&["x"]),
            );
        }
    }
    out
}

/// `v_bfe_u32 x, o, w` as `lower.rs` lowers it: the width masked (`m31`), then `bfe`,
/// whose test for a width of 32 or more serves `s_bfe_u32`'s seven-bit width.
fn bfe_u(o: &str, w: &str) -> String {
    format!(
        "(and (lshr x (and {o} 31:i32)) (select (icmp.uge (and {w} 31:i32) 32:i32) -1:i32 (sub (shl 1:i32 (and (and {w} 31:i32) 31:i32)) 1:i32)))"
    )
}

fn ints() -> Vec<Problem> {
    let p = |id: &str,
             title: &str,
             vars: &str,
             spec: &str,
             ops: &[&str],
             consts: &[&str],
             size: usize| {
        problem(
            &format!("int/{id}"),
            "int",
            title,
            vars,
            spec,
            grammar(ops, consts, &[Ty::I32, Ty::I1]),
            size,
        )
    };
    let u24 = |x: &str| format!("(lshr (shl {x} 8:i32) 8:i32)");
    let i24 = |x: &str| format!("(ashr (shl {x} 8:i32) 8:i32)");
    let w2 = "(and (and w 31:i32) 31:i32)";
    let r = format!(
        "(and (ashr x (and o 31:i32)) (select (icmp.uge (and w 31:i32) 32:i32) -1:i32 (sub (shl 1:i32 {w2}) 1:i32)))"
    );
    let left = format!("(and (sub 32:i32 {w2}) 31:i32)");
    let bfe_i = format!(
        "(select (or (icmp.uge (and w 31:i32) 32:i32) (icmp.eq {w2} 0:i32)) {r} (ashr (shl {r} {left}) {left}))"
    );
    let pick = |pred: &str, x: &str, y: &str| format!("(select (icmp.{pred} {x} {y}) {x} {y})");
    let med3 = pick(
        "sgt",
        &pick("slt", "a", "b"),
        &pick("slt", &pick("sgt", "a", "b"), "c"),
    );
    vec![
        p(
            "mul-u32-u24",
            "v_mul_u32_u24",
            "a:i32 b:i32",
            "(console.mul_u32_u24 a b)",
            &["mul", "and", "lshr", "shl", "ubfe"],
            &["0x00ffffff:i32", "8:i32", "0:i32", "24:i32"],
            3,
        )
        .baseline("lower.rs", &format!("(mul {} {})", u24("a"), u24("b"))),
        p(
            "mul-u32-u24-by-12",
            "v_mul_u32_u24 by 12",
            "a:i32",
            "(console.mul_u32_u24 a 12:i32)",
            &["mul", "and", "lshr", "shl"],
            &["0x00ffffff:i32", "8:i32", "12:i32"],
            2,
        )
        .baseline("lower.rs", &format!("(mul {} {})", u24("a"), u24("12:i32"))),
        p(
            "mul-i32-i24",
            "v_mul_i32_i24",
            "a:i32 b:i32",
            "(console.mul_i32_i24 a b)",
            &["mul", "ashr", "shl", "ibfe"],
            &["8:i32", "0:i32", "24:i32"],
            3,
        )
        .baseline("lower.rs", &format!("(mul {} {})", i24("a"), i24("b"))),
        p(
            "mad-u32-u24",
            "v_mad_u32_u24",
            "a:i32 b:i32 c:i32",
            "(add (console.mul_u32_u24 a b) c)",
            &["mul", "add", "and", "umad"],
            &["0x00ffffff:i32"],
            4,
        )
        .baseline(
            "lower.rs",
            &format!("(add (mul {} {}) c)", u24("a"), u24("b")),
        ),
        p(
            "bfe-u32",
            "v_bfe_u32 with run-time offset and width",
            "x:i32 o:i32 w:i32",
            "(console.bfe_u32 x o w)",
            &["ubfe", "and", "lshr", "shl", "sub"],
            &["31:i32", "1:i32"],
            2,
        )
        .baseline("lower.rs", &bfe_u("o", "w")),
        p(
            "bfe-i32",
            "v_bfe_i32 with run-time offset and width",
            "x:i32 o:i32 w:i32",
            "(console.bfe_i32 x o w)",
            &["ibfe", "and", "ashr", "shl", "sub"],
            &["31:i32", "1:i32"],
            2,
        )
        .baseline("lower.rs", &bfe_i),
        p(
            "bfe-u32-8-4",
            "v_bfe_u32 x, 8, 4",
            "x:i32",
            "(console.bfe_u32 x 8:i32 4:i32)",
            &["ubfe", "and", "lshr"],
            &["8:i32", "4:i32", "15:i32"],
            2,
        )
        .baseline("lower.rs", &bfe_u("8:i32", "4:i32")),
        p(
            "bfi",
            "v_bfi_b32",
            "m:i32 a:i32 b:i32",
            "(or (and m a) (and (not m) b))",
            &["and", "or", "xor", "not"],
            &[],
            3,
        )
        .baseline("lower.rs", "(or (and m a) (and (xor m -1:i32) b))"),
        p(
            "bfm",
            "v_bfm_b32",
            "a:i32 b:i32",
            "(console.shl (sub (console.shl 1:i32 a) 1:i32) b)",
            &["bfi", "shl", "sub", "and"],
            &["-1:i32", "0:i32", "1:i32", "31:i32"],
            2,
        )
        .baseline(
            "lower.rs",
            "(shl (sub (shl 1:i32 (and a 31:i32)) 1:i32) (and b 31:i32))",
        ),
        p(
            "lane-high-half",
            "v_mbcnt_hi_u32_b32: lanes below in the high half",
            "l:i32",
            "(select (icmp.ult l 32:i32) 0:i32 (sub l 32:i32))",
            &["umax", "sub", "select", "icmp.ult"],
            &["32:i32", "0:i32"],
            2,
        )
        .baseline(
            "lower.rs",
            "(select (icmp.ult l 32:i32) 0:i32 (sub l 32:i32))",
        ),
        p(
            "lane-mask-below",
            "v_mbcnt mask of the lanes below",
            "n:i32",
            "(select (icmp.uge n 32:i32) -1:i32 (sub (console.shl 1:i32 n) 1:i32))",
            &[
                "shl", "lshr", "sub", "and", "umin", "select", "icmp.ult", "not", "ubfe", "bfi",
            ],
            &["1:i32", "-1:i32", "31:i32", "32:i32", "0:i32"],
            4,
        )
        .when("(icmp.ule n 64:i32)")
        .baseline(
            "lower.rs",
            "(select (icmp.uge n 32:i32) -1:i32 (sub (shl 1:i32 (and n 31:i32)) 1:i32))",
        ),
        p(
            "med3-i32",
            "v_med3_i32",
            "a:i32 b:i32 c:i32",
            &med3,
            &["smin", "smax"],
            &[],
            4,
        )
        .baseline("lower.rs", &med3),
        p(
            "min3-u32",
            "v_min3_u32",
            "a:i32 b:i32 c:i32",
            &pick("ult", &pick("ult", "a", "b"), "c"),
            &["umin"],
            &[],
            2,
        )
        .baseline("lower.rs", &pick("ult", &pick("ult", "a", "b"), "c")),
        problem(
            "int/mul-hi-u32",
            "int",
            "v_mul_hi_u32",
            "a:i32 b:i32",
            "(trunc:i32 (lshr (mul (zext:i64 a) (zext:i64 b)) 32:i64))",
            grammar(
                &["mul", "lshr", "zext", "trunc", "umad", "add"],
                &["32:i64"],
                &[Ty::I32, Ty::I64],
            ),
            5,
        )
        .baseline(
            "lower.rs",
            "(trunc:i32 (lshr (mul (zext:i64 a) (zext:i64 b)) 32:i64))",
        ),
        p(
            "lshl-add",
            "v_lshl_add_u32 with a run-time shift",
            "a:i32 s:i32 c:i32",
            "(add (console.shl a s) c)",
            &["shl", "add", "and", "umad"],
            &["31:i32"],
            3,
        )
        .baseline("lower.rs", "(add (shl a (and s 31:i32)) c)"),
        p(
            "scale-add",
            "v_lshl_add_u32 a, 2, c",
            "a:i32 c:i32",
            "(add (console.shl a 2:i32) c)",
            &["shl", "add", "umad", "mul"],
            &["2:i32", "4:i32"],
            2,
        )
        .baseline("lower.rs", "(add (shl a (and 2:i32 31:i32)) c)"),
    ]
}

fn sequences() -> Vec<Problem> {
    let p = |id: &str,
             title: &str,
             vars: &str,
             spec: &str,
             ops: &[&str],
             consts: &[&str],
             size: usize| {
        problem(
            &format!("seq/{id}"),
            "sequence",
            title,
            vars,
            spec,
            grammar(ops, consts, &[Ty::I32]),
            size,
        )
    };
    vec![
        p(
            "mul24-add",
            "v_mul_u32_u24 v1, 12, v0; v_add_nc_u32 v1, v1, s0",
            "a:i32 c:i32",
            "(add (console.mul_u32_u24 12:i32 a) c)",
            &["mul", "add", "and", "umad"],
            &["12:i32", "0x00ffffff:i32"],
            3,
        )
        .baseline(
            "lower.rs",
            "(add (mul (lshr (shl 12:i32 8:i32) 8:i32) (lshr (shl a 8:i32) 8:i32)) c)",
        ),
        p(
            "bfe-scale-add",
            "v_bfe_u32 v1, v0, 8, 8; v_lshlrev_b32 v1, 2, v1; v_add_nc_u32 v1, s0, v1",
            "x:i32 y:i32",
            "(add y (console.shl (console.bfe_u32 x 8:i32 8:i32) 2:i32))",
            &["ubfe", "lshr", "and", "shl", "add", "umad"],
            &["8:i32", "2:i32", "255:i32", "6:i32", "0x3fc:i32", "4:i32"],
            3,
        )
        .baseline(
            "lower.rs",
            "(add y (shl (and (lshr x (and 8:i32 31:i32)) 255:i32) (and 2:i32 31:i32)))",
        ),
    ]
}

/// VIper's problems.
pub fn viper() -> Vec<Problem> {
    [legacy(), fma(), ints(), sequences()].concat()
}

/// A set by name: `bench`, `bench-dxil`, `viper`, `all`, or a family or an id prefix.
pub fn set(name: &str) -> Vec<Problem> {
    let all: Vec<Problem> = [bench(), bench_dxil(), viper()].concat();
    match name {
        "all" => all,
        "bench" => bench(),
        "bench-dxil" => bench_dxil(),
        "viper" => viper(),
        _ => all
            .into_iter()
            .filter(|p| p.family == name || p.id.starts_with(name))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_problem_reads_and_its_baselines_type_check() {
        let all = set("all");
        assert!(all.len() > 50, "{}", all.len());
        let mut ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "ids are unique");
        for p in &all {
            let ty = p.spec().ty(&p.vars());
            p.pre();
            p.grammar.ops();
            p.grammar.consts();
            for b in &p.baselines {
                assert_eq!(p.parse(&b.expr).ty(&p.vars()), ty, "{}: {}", p.id, b.name);
            }
            for h in &p.hypotheses {
                assert_eq!(p.parse(h).ty(&p.vars()), ty, "{}: {h}", p.id);
            }
        }
    }
}
