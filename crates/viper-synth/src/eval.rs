//! The concrete evaluator: what each primitive gives of numbers, under an [`Env`] that fixes
//! every choice the float semantics leave open (denormals, fusion of `fmad`, the zero
//! `fmin`/`fmax` give of two zeros). `encode.rs` states the same in SMT-LIB, with the
//! choices free where the model leaves them free.
//!
//! A NaN result is the first NaN operand quieted, else `0x7FC0_0000`: `vir/spec.rs`'s rule
//! for the console, one admissible choice for the host (whose payload is free).

use serde::{Deserialize, Serialize};

use crate::expr::Expr;
use crate::op::{FPred, IPred, Op};
use crate::ty::Ty;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Env {
    /// Arithmetic (`fadd`, `fsub`, `fmul`, `fneg`, `fma`, `fmad`, `legacy_mul`) flushes
    /// denormal operands and results to the zero of their sign.
    pub flush: bool,
    /// Compares, minimum and maximum flush them.
    pub test_flush: bool,
    /// `fmad` is one rounding.
    pub fused: bool,
    /// Of two zeros of both signs, `fmin` and `fmax` give the first.
    pub zero_first: bool,
    /// The console's legacy product tests its operands for zero before MODE flushes them
    /// (`vir`'s `ZeroTest::BeforeFlush`; the default is after, hypothesis C2).
    pub zero_test_before_flush: bool,
}

impl Env {
    /// The console's MODE as `vir/spec.rs` has it: denormals kept.
    pub const CONSOLE_KEPT: Env = Env {
        flush: false,
        test_flush: false,
        fused: false,
        zero_first: true,
        zero_test_before_flush: false,
    };
    /// The title's MODE (hypothesis C3): f32 denormals flushed, in and out.
    pub const CONSOLE_TITLE: Env = Env {
        flush: true,
        test_flush: true,
        ..Env::CONSOLE_KEPT
    };
    /// A D3D12 host that keeps denormals and does not fuse `fmad` (the owner's driver does
    /// not, measured).
    pub const HOST_KEPT: Env = Env::CONSOLE_KEPT;
    pub const HOST_FLUSHED: Env = Env::CONSOLE_TITLE;

    pub fn name(&self) -> String {
        let d = |on: bool| if on { "flushed" } else { "kept" };
        let mut s = format!("denormals {}", d(self.flush));
        if self.test_flush != self.flush {
            s += &format!(", tests {}", d(self.test_flush));
        }
        if self.fused {
            s += ", fmad fused";
        }
        if !self.zero_first {
            s += ", min/max zeros second";
        }
        if self.zero_test_before_flush {
            s += ", zero test before flush";
        }
        s
    }
}

/// A value, or poison: what LLVM makes of a shift by the width or more, and of anything
/// computed from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Val {
    pub bits: u64,
    pub poison: bool,
}

impl Val {
    pub const POISON: Val = Val {
        bits: 0,
        poison: true,
    };

    pub fn of(bits: u64) -> Val {
        Val {
            bits,
            poison: false,
        }
    }
}

/// Whether `got` is `want` for a result of type `ty`: a float is the same float (every NaN
/// one value, +0 not -0); poison never is.
pub fn same(ty: Ty, want: Val, got: Val) -> bool {
    if want.poison || got.poison {
        return false;
    }
    match ty {
        Ty::F32 => want.bits == got.bits || (is_nan(want.bits as u32) && is_nan(got.bits as u32)),
        _ => want.bits == got.bits,
    }
}

const SIGN: u32 = 0x8000_0000;
const QUIET: u32 = 0x0040_0000;
pub const DEFAULT_NAN: u32 = 0x7FC0_0000;

pub fn is_nan(x: u32) -> bool {
    x & 0x7FFF_FFFF > 0x7F80_0000
}

fn is_denormal(x: u32) -> bool {
    x & 0x7F80_0000 == 0 && x & 0x007F_FFFF != 0
}

fn is_zero(x: u32) -> bool {
    x & 0x7FFF_FFFF == 0
}

fn flush(on: bool, x: u32) -> u32 {
    if on && is_denormal(x) { x & SIGN } else { x }
}

fn f(x: u32) -> f32 {
    f32::from_bits(x)
}

/// The bits of `r`, the result of an operation on `operands`: the NaN rule, then the
/// output flush.
fn result(r: f32, operands: &[u32], flush_out: bool) -> u32 {
    if r.is_nan() {
        return operands
            .iter()
            .find(|x| is_nan(**x))
            .map_or(DEFAULT_NAN, |x| x | QUIET);
    }
    flush(flush_out, r.to_bits())
}

fn arith(on: bool, operands: &[u32], op: impl Fn(&[f32]) -> f32) -> u32 {
    let mut read = [0f32; 3];
    for (slot, &x) in read.iter_mut().zip(operands) {
        *slot = f(flush(on, x));
    }
    result(op(&read[..operands.len()]), operands, on)
}

fn legacy_mul(env: &Env, a: u32, b: u32) -> u32 {
    let (x, y) = (flush(env.flush, a), flush(env.flush, b));
    let zero = if env.zero_test_before_flush {
        is_zero(a) || is_zero(b)
    } else {
        is_zero(x) || is_zero(y)
    };
    if zero {
        0
    } else {
        result(f(x) * f(y), &[a, b], env.flush)
    }
}

/// `dx.op` FMin/FMax (`max`), or the console's `v_min_f32`/`v_max_f32` (`console`).
fn min_max(env: &Env, a: u32, b: u32, max: bool, console: bool) -> u32 {
    let (x, y) = (flush(env.test_flush, a), flush(env.test_flush, b));
    let r = if is_nan(x) {
        y
    } else if is_nan(y) {
        x
    } else if is_zero(x) && is_zero(y) {
        match (console, max) {
            (true, false) => x | y,
            (true, true) => x & y,
            (false, _) if env.zero_first => x,
            (false, _) => y,
        }
    } else if max == (f(x) > f(y)) {
        x
    } else {
        y
    };
    flush(env.test_flush, r)
}

fn fcmp(env: &Env, p: FPred, a: u32, b: u32) -> bool {
    let (x, y) = (f(flush(env.test_flush, a)), f(flush(env.test_flush, b)));
    let (lt, eq, gt, uno) = p.holds();
    match x.partial_cmp(&y) {
        None => uno,
        Some(std::cmp::Ordering::Less) => lt,
        Some(std::cmp::Ordering::Equal) => eq,
        Some(std::cmp::Ordering::Greater) => gt,
    }
}

fn icmp(p: IPred, t: Ty, a: u64, b: u64) -> bool {
    let (sa, sb) = (t.signed(a), t.signed(b));
    match p {
        IPred::Eq => a == b,
        IPred::Ne => a != b,
        IPred::Ult => a < b,
        IPred::Ule => a <= b,
        IPred::Ugt => a > b,
        IPred::Uge => a >= b,
        IPred::Slt => sa < sb,
        IPred::Sle => sa <= sb,
        IPred::Sgt => sa > sb,
        IPred::Sge => sa >= sb,
    }
}

/// D3D11's `ubfe`/`ibfe` of `value`.
fn bfe(value: u32, offset: u32, width: u32, signed: bool) -> u32 {
    let (w, o) = (width & 31, offset & 31);
    if w == 0 {
        return 0;
    }
    if w + o < 32 {
        let up = value << (32 - w - o);
        return if signed {
            ((up as i32) >> (32 - w)) as u32
        } else {
            up >> (32 - w)
        };
    }
    if signed {
        ((value as i32) >> o) as u32
    } else {
        value >> o
    }
}

/// `vir/spec.rs`'s `BfeU`/`BfeI`: five bits of offset and width, a signed field past bit
/// 31 extended from bit 31.
fn console_bfe(a: u32, b: u32, c: u32, signed: bool) -> u32 {
    let (offset, width) = (b & 31, c & 31);
    let field = if width == 0 {
        0
    } else {
        a >> offset & (u32::MAX >> (32 - width))
    };
    match (signed, width) {
        (false, _) => field,
        (true, 0) => 0,
        (true, _) if offset + width >= 32 => ((a as i32) >> offset) as u32,
        (true, _) => (((field << (32 - width)) as i32) >> (32 - width)) as u32,
    }
}

fn first_bit_high(x: u32) -> u32 {
    if x == 0 { u32::MAX } else { x.leading_zeros() }
}

fn sext24(x: u32) -> u32 {
    (((x << 8) as i32) >> 8) as u32
}

/// `op` of `args` (each of type `arg0`'s width where it matters), giving a `ret`.
pub fn apply(op: Op, ret: Ty, arg0: Ty, args: &[Val], env: &Env) -> Val {
    if op == Op::Select {
        if args[0].poison {
            return Val::POISON;
        }
        return if args[0].bits & 1 != 0 {
            args[1]
        } else {
            args[2]
        };
    }
    if args.iter().any(|a| a.poison) {
        return Val::POISON;
    }
    let mut x = [0u64; 4];
    for (slot, a) in x.iter_mut().zip(args) {
        *slot = a.bits;
    }
    let w = |k: usize| x[k] as u32;
    let mask = ret.mask();
    let bits = arg0.bits();
    let value = match op {
        Op::Add => x[0].wrapping_add(x[1]) & mask,
        Op::Sub => x[0].wrapping_sub(x[1]) & mask,
        Op::Mul => x[0].wrapping_mul(x[1]) & mask,
        Op::And => x[0] & x[1],
        Op::Or => x[0] | x[1],
        Op::Xor => x[0] ^ x[1],
        Op::Not => !x[0] & mask,
        Op::Shl | Op::LShr | Op::AShr if x[1] >= u64::from(bits) => return Val::POISON,
        Op::Shl => (x[0] << x[1]) & mask,
        Op::LShr => x[0] >> x[1],
        Op::AShr => (arg0.signed(x[0]) >> x[1]) as u64 & mask,
        Op::UMin => x[0].min(x[1]),
        Op::UMax => x[0].max(x[1]),
        Op::SMin => arg0.signed(x[0]).min(arg0.signed(x[1])) as u64 & mask,
        Op::SMax => arg0.signed(x[0]).max(arg0.signed(x[1])) as u64 & mask,
        Op::ICmp(p) => u64::from(icmp(p, arg0, x[0], x[1])),
        Op::Select => unreachable!("taken above"),
        Op::ZExt | Op::Bitcast => x[0],
        Op::SExt => arg0.signed(x[0]) as u64 & mask,
        Op::Trunc => x[0] & mask,
        Op::Ubfe | Op::Ibfe => u64::from(bfe(w(0), w(1), w(2), op == Op::Ibfe)),
        Op::Bfi => {
            let (o, width) = (w(1) & 31, w(2) & 31);
            let field = ((1u32 << width) - 1) << o;
            u64::from((w(0) << o) & field | w(3) & !field)
        }
        Op::Countbits => u64::from(w(0).count_ones()),
        Op::FirstbitLo => u64::from(if w(0) == 0 {
            u32::MAX
        } else {
            w(0).trailing_zeros()
        }),
        Op::FirstbitHi => u64::from(first_bit_high(w(0))),
        Op::FirstbitSHi => u64::from(first_bit_high(if (w(0) as i32) < 0 { !w(0) } else { w(0) })),
        Op::UMad => x[0].wrapping_mul(x[1]).wrapping_add(x[2]) & mask,
        Op::FAdd => u64::from(arith(env.flush, &[w(0), w(1)], |v| v[0] + v[1])),
        Op::FSub => u64::from(arith(env.flush, &[w(0), w(1)], |v| v[0] - v[1])),
        Op::FMul => u64::from(arith(env.flush, &[w(0), w(1)], |v| v[0] * v[1])),
        Op::FNeg => u64::from(arith(env.flush, &[SIGN, w(0)], |v| v[0] - v[1])),
        Op::FAbs => x[0] & 0x7FFF_FFFF,
        Op::Fma => u64::from(arith(env.flush, &[w(0), w(1), w(2)], |v| {
            v[0].mul_add(v[1], v[2])
        })),
        Op::FMad if env.fused => u64::from(arith(env.flush, &[w(0), w(1), w(2)], |v| {
            v[0].mul_add(v[1], v[2])
        })),
        Op::FMad => {
            let m = arith(env.flush, &[w(0), w(1)], |v| v[0] * v[1]);
            u64::from(arith(env.flush, &[m, w(2)], |v| v[0] + v[1]))
        }
        Op::FMin | Op::FMax => u64::from(min_max(env, w(0), w(1), op == Op::FMax, false)),
        Op::CFMin | Op::CFMax => u64::from(min_max(env, w(0), w(1), op == Op::CFMax, true)),
        Op::FCmp(p) => u64::from(fcmp(env, p, w(0), w(1))),
        Op::LegacyMul => u64::from(legacy_mul(env, w(0), w(1))),
        Op::CShl => u64::from(w(0) << (w(1) & 31)),
        Op::CLShr => u64::from(w(0) >> (w(1) & 31)),
        Op::CAShr => u64::from(((w(0) as i32) >> (w(1) & 31)) as u32),
        Op::CBfeU | Op::CBfeI => u64::from(console_bfe(w(0), w(1), w(2), op == Op::CBfeI)),
        Op::Mul24U => u64::from((w(0) & 0xFF_FFFF).wrapping_mul(w(1) & 0xFF_FFFF)),
        Op::Mul24I => u64::from(sext24(w(0)).wrapping_mul(sext24(w(1)))),
    };
    Val::of(value)
}

/// The value of `e` with variables `inputs`.
pub fn eval(e: &Expr, inputs: &[u64], env: &Env, var_tys: &[Ty]) -> Val {
    match e {
        Expr::Var(k) => Val::of(inputs[*k]),
        Expr::Const(_, x) => Val::of(*x),
        Expr::App(op, ret, args) => {
            let vals: Vec<Val> = args.iter().map(|a| eval(a, inputs, env, var_tys)).collect();
            let arg0 = arg_ty(&args[0], var_tys);
            apply(*op, *ret, arg0, &vals, env)
        }
    }
}

fn arg_ty(e: &Expr, var_tys: &[Ty]) -> Ty {
    match e {
        Expr::Var(k) => var_tys[*k],
        Expr::Const(t, _) | Expr::App(_, t, _) => *t,
    }
}

/// `e` with every operation of constants replaced by its value (none that is poison).
pub fn fold(e: &Expr, env: &Env) -> Expr {
    let Expr::App(op, ret, args) = e else {
        return e.clone();
    };
    let args: Vec<Expr> = args.iter().map(|a| fold(a, env)).collect();
    let folded = Expr::App(*op, *ret, args.clone());
    if !args.iter().all(Expr::is_const) {
        return folded;
    }
    let v = eval(&folded, &[], env, &[]);
    if v.poison {
        folded
    } else {
        Expr::Const(*ret, v.bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expr::{parse, vars};

    fn run(text: &str, vars_text: &str, inputs: &[u64], env: &Env) -> Val {
        let v = vars(vars_text);
        let tys: Vec<Ty> = v.iter().map(|v| v.ty).collect();
        eval(&parse(text, &v).unwrap(), inputs, env, &tys)
    }

    #[test]
    fn integers_wrap_and_shifts_past_the_width_are_poison() {
        let k = &Env::HOST_KEPT;
        assert_eq!(run("(add x 1:i32)", "x:i32", &[0xFFFF_FFFF], k), Val::of(0));
        assert_eq!(run("(shl x 32:i32)", "x:i32", &[1], k), Val::POISON);
        assert_eq!(run("(console.shl x 33:i32)", "x:i32", &[1], k), Val::of(2));
        assert_eq!(
            run("(select c x (shl x 40:i32))", "c:i1 x:i32", &[1, 5], k),
            Val::of(5)
        );
        assert_eq!(
            run("(ashr x 4:i32)", "x:i32", &[0x8000_0000], k),
            Val::of(0xF800_0000)
        );
        assert_eq!(
            run("(icmp.slt x 0:i32)", "x:i32", &[0x8000_0000], k),
            Val::of(1)
        );
        assert_eq!(
            run("(sext:i64 x)", "x:i32", &[0x8000_0000], k),
            Val::of(0xFFFF_FFFF_8000_0000)
        );
        assert_eq!(
            run("(trunc:i16 x)", "x:i32", &[0x1234_5678], k),
            Val::of(0x5678)
        );
    }

    #[test]
    fn bit_fields_follow_d3d11() {
        let k = &Env::HOST_KEPT;
        assert_eq!(
            run("(ubfe x 8:i32 4:i32)", "x:i32", &[0xABCD], k),
            Val::of(0xB)
        );
        assert_eq!(
            run("(ibfe x 8:i32 4:i32)", "x:i32", &[0xABCD], k),
            Val::of(0xFFFF_FFFB)
        );
        assert_eq!(
            run("(ubfe x 28:i32 8:i32)", "x:i32", &[0xF000_0000], k),
            Val::of(0xF)
        );
        assert_eq!(
            run("(ibfe x 28:i32 8:i32)", "x:i32", &[0xF000_0000], k),
            Val::of(0xFFFF_FFFF)
        );
        assert_eq!(run("(ubfe x 3:i32 0:i32)", "x:i32", &[0xFF], k), Val::of(0));
        assert_eq!(
            run(
                "(bfi x 4:i32 8:i32 y)",
                "x:i32 y:i32",
                &[0xAB, 0xFFFF_FFFF],
                k
            ),
            Val::of(0xFFFF_FABF)
        );
        assert_eq!(run("(firstbithi x)", "x:i32", &[1], k), Val::of(31));
        assert_eq!(
            run("(firstbithi x)", "x:i32", &[0], k),
            Val::of(0xFFFF_FFFF)
        );
        assert_eq!(run("(firstbitlo x)", "x:i32", &[8], k), Val::of(3));
        assert_eq!(
            run("(firstbitshi x)", "x:i32", &[0xFFFF_FFFE], k),
            Val::of(31)
        );
    }

    #[test]
    fn the_legacy_product_is_plus_zero_after_the_flush() {
        let (kept, title) = (&Env::CONSOLE_KEPT, &Env::CONSOLE_TITLE);
        let inf = u64::from(f32::INFINITY.to_bits());
        assert_eq!(
            run("(legacy_mul a b)", "a:f32 b:f32", &[0x8000_0000, inf], kept),
            Val::of(0)
        );
        assert_eq!(
            run("(legacy_mul a b)", "a:f32 b:f32", &[1, inf], kept),
            Val::of(inf)
        );
        assert_eq!(
            run("(legacy_mul a b)", "a:f32 b:f32", &[1, inf], title),
            Val::of(0)
        );
        let before = Env {
            zero_test_before_flush: true,
            ..Env::CONSOLE_TITLE
        };
        let minus_one = u64::from((-1.0f32).to_bits());
        assert_eq!(
            run("(legacy_mul a b)", "a:f32 b:f32", &[1, minus_one], &before),
            Val::of(0x8000_0000)
        );
        assert_eq!(
            run(
                "(fmul a b)",
                "a:f32 b:f32",
                &[0x8000_0000, 0x3F80_0000],
                kept
            ),
            Val::of(0x8000_0000)
        );
    }

    #[test]
    fn minimum_and_maximum_of_zeros_differ_between_console_and_host() {
        let host = &Env::HOST_KEPT;
        let second = &Env {
            zero_first: false,
            ..Env::HOST_KEPT
        };
        assert_eq!(
            run("(console.fmin a b)", "a:f32 b:f32", &[0, 0x8000_0000], host),
            Val::of(0x8000_0000)
        );
        assert_eq!(
            run("(console.fmax a b)", "a:f32 b:f32", &[0x8000_0000, 0], host),
            Val::of(0)
        );
        assert_eq!(
            run("(fmin a b)", "a:f32 b:f32", &[0, 0x8000_0000], host),
            Val::of(0)
        );
        assert_eq!(
            run("(fmin a b)", "a:f32 b:f32", &[0, 0x8000_0000], second),
            Val::of(0x8000_0000)
        );
        assert_eq!(
            run(
                "(fmax a b)",
                "a:f32 b:f32",
                &[0x7FC0_0000, 0x3F80_0000],
                host
            ),
            Val::of(0x3F80_0000)
        );
    }

    #[test]
    fn fneg_is_a_subtraction_from_minus_zero() {
        let (kept, flushed) = (&Env::HOST_KEPT, &Env::HOST_FLUSHED);
        assert_eq!(run("(fneg a)", "a:f32", &[0], kept), Val::of(0x8000_0000));
        assert_eq!(run("(fneg a)", "a:f32", &[1], kept), Val::of(0x8000_0001));
        assert_eq!(
            run("(fneg a)", "a:f32", &[1], flushed),
            Val::of(0x8000_0000)
        );
        assert_eq!(
            run("(fabs a)", "a:f32", &[0xFFC1_2345], flushed),
            Val::of(0x7FC1_2345)
        );
    }

    #[test]
    fn an_unfused_fmad_rounds_twice() {
        let (a, b, c) = (2.0f32.to_bits(), f32::MAX.to_bits(), (-f32::MAX).to_bits());
        let inputs = [u64::from(a), u64::from(b), u64::from(c)];
        let fused = Env {
            fused: true,
            ..Env::HOST_KEPT
        };
        assert_eq!(
            run(
                "(fmad a b c)",
                "a:f32 b:f32 c:f32",
                &inputs,
                &Env::HOST_KEPT
            ),
            Val::of(u64::from(f32::INFINITY.to_bits()))
        );
        assert_eq!(
            run("(fmad a b c)", "a:f32 b:f32 c:f32", &inputs, &fused),
            Val::of(u64::from(b))
        );
    }

    #[test]
    fn constants_fold_but_poison_stays() {
        let v = vars("x:i32");
        let e = parse(
            "(and (lshr x (and 8:i32 31:i32)) (sub (shl 1:i32 4:i32) 1:i32))",
            &v,
        )
        .unwrap();
        assert_eq!(
            fold(&e, &Env::HOST_KEPT).show(&v),
            "(and (lshr x 8:i32) 15:i32)"
        );
        let p = parse("(add x (shl 1:i32 32:i32))", &v).unwrap();
        assert_eq!(fold(&p, &Env::HOST_KEPT), p);
    }
}
