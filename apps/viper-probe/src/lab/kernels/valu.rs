//! Arithmetic workloads: the empty kernel (L0), independent chains for throughput and one
//! dependent chain for latency (L1, L2, L3, L11), a long straight body (L7) and a branch
//! on an opaque predicate (L9).

use super::*;

pub struct Empty {
    group: u32,
}

impl Empty {
    pub const PARAMS: &[&str] = &["group"];

    pub fn new(args: &Args) -> Result<Empty, String> {
        Ok(Empty {
            group: args.group(64)?,
        })
    }
}

impl Workload for Empty {
    fn kernel(&self) -> Kernel {
        let source = format!(
            "{BINDINGS}{}void main(uint3 id : SV_DispatchThreadID)\n{{\n    if (iterations == sentinel)\n        output.Store(4 * id.x, id.x);\n}}\n",
            attributes(0, self.group)
        );
        Kernel {
            source,
            profile: "cs_6_6".to_owned(),
            args: Vec::new(),
            group: self.group,
        }
    }

    fn input(&self) -> Vec<u32> {
        header()
    }

    fn input_key(&self) -> String {
        "header".to_owned()
    }

    fn expected(&self, _: &[u32], iterations: u32, groups: u32) -> Vec<u32> {
        let threads = groups * self.group;
        if iterations == SENTINEL {
            return (0..threads).collect();
        }
        vec![0; threads as usize]
    }

    fn rules(&self) -> Vec<Rule> {
        common_rules(0)
    }

    fn ops(&self) -> u64 {
        0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Fma,
    Add,
    Mul,
    Rcp,
    Sqrt,
    MulU32,
    Fma16,
}

/// The multiply-adds a driver may emit for `mad`, fused or not.
pub const MULTIPLY_ADDS: &[&str] = &[
    "v_fma_f32",
    "v_fmac_f32",
    "v_fmaak_f32",
    "v_fmamk_f32",
    "v_mac_f32",
    "v_mad_f32",
    "v_madak_f32",
    "v_madmk_f32",
];

impl Op {
    fn parse(text: &str) -> Result<Op, String> {
        Ok(match text {
            "fma" => Op::Fma,
            "add" => Op::Add,
            "mul" => Op::Mul,
            "rcp" => Op::Rcp,
            "sqrt" => Op::Sqrt,
            "mul_u32" => Op::MulU32,
            "fma16" => Op::Fma16,
            _ => {
                return Err(format!(
                    "`{text}` is no operation: fma, add, mul, rcp, sqrt, mul_u32, fma16"
                ));
            }
        })
    }

    fn opcodes(self) -> &'static [&'static str] {
        match self {
            Op::Fma => MULTIPLY_ADDS,
            Op::Add => &["v_add_f32"],
            Op::Mul => &["v_mul_f32"],
            Op::Rcp => &["v_rcp_f32"],
            Op::Sqrt => &["v_sqrt_f32"],
            Op::MulU32 => &["v_mul_lo_u32"],
            Op::Fma16 => &["v_pk_fma_f16"],
        }
    }

    fn prologue(self) -> &'static str {
        match self {
            Op::Fma | Op::Rcp | Op::Sqrt | Op::Add => "    float m = asfloat(input.Load(0));\n",
            Op::Mul => {
                "    float m = asfloat(input.Load(0));\n    float w = asfloat(input.Load(4));\n"
            }
            Op::MulU32 => "    uint k = input.Load(8);\n",
            Op::Fma16 => {
                "    float16_t hm = (float16_t)asfloat(input.Load(0));\n    float16_t2 m = float16_t2(hm, hm);\n"
            }
        }
    }

    fn declare(self, c: u32, chains: u32) -> String {
        let seed = |at: String| seed_hlsl(&at);
        let one = seed(format!("t * {chains} + {c}"));
        match self {
            Op::Fma | Op::Rcp | Op::Sqrt => {
                format!("    float s{c} = asfloat({one});\n    float x{c} = s{c};\n")
            }
            Op::Add => {
                format!("    float s{c} = asfloat({one});\n    precise float x{c} = s{c};\n")
            }
            Op::Mul => format!("    precise float x{c} = asfloat({one});\n"),
            Op::MulU32 => format!("    uint s{c} = {one};\n    uint x{c} = s{c};\n"),
            Op::Fma16 => {
                let (lo, hi) = (
                    seed(format!("t * {} + {}", 2 * chains, 2 * c)),
                    seed(format!("t * {} + {}", 2 * chains, 2 * c + 1)),
                );
                format!(
                    "    float16_t2 s{c} = float16_t2((float16_t)asfloat({lo}), (float16_t)asfloat({hi}));\n    float16_t2 x{c} = s{c};\n"
                )
            }
        }
    }

    fn step(self, c: u32, at: u32) -> String {
        match self {
            Op::Fma | Op::Fma16 => format!("x{c} = mad(x{c}, m, s{c});"),
            Op::Add => format!("x{c} = x{c} + s{c};"),
            Op::Mul if at.is_multiple_of(2) => format!("x{c} = x{c} * m;"),
            Op::Mul => format!("x{c} = x{c} * w;"),
            Op::Rcp => format!("x{c} = rcp(x{c} + s{c});"),
            Op::Sqrt => format!("x{c} = sqrt(x{c} + s{c});"),
            Op::MulU32 => format!("x{c} = (x{c} * k) ^ s{c};"),
        }
    }

    fn store(self, chains: u32) -> String {
        let each =
            |f: &dyn Fn(u32) -> String, by: &str| (0..chains).map(f).collect::<Vec<_>>().join(by);
        let value = match self {
            Op::Rcp | Op::Sqrt => format!("asuint({})", each(&|c| format!("x{c}"), " + ")),
            Op::MulU32 => each(&|c| format!("x{c}"), " ^ "),
            Op::Fma16 => each(
                &|c| format!("((uint)asuint16(x{c}.x) | ((uint)asuint16(x{c}.y) << 16))"),
                " ^ ",
            ),
            _ => each(&|c| format!("asuint(x{c})"), " ^ "),
        };
        format!("    output.Store(4 * t, {value});\n")
    }

    /// One thread's stored dword, step by step as the kernel goes.
    fn reference(self, input: &[u32], t: u32, chains: u32, steps: u32, unroll: u32) -> u32 {
        let seed = |at: u32| seed(input, at);
        let float = |at: u32| f32::from_bits(seed(at));
        match self {
            Op::Fma | Op::Add | Op::Mul => (0..chains)
                .map(|c| {
                    let s = float(t.wrapping_mul(chains) + c);
                    let x = (0..steps).fold(s, |x, j| match self {
                        Op::Fma => x * HALF + s,
                        Op::Add => x + s,
                        _ if (j % unroll).is_multiple_of(2) => x * HALF,
                        _ => x * TWO,
                    });
                    x.to_bits()
                })
                .fold(0, |h, x| h ^ x),
            Op::Rcp | Op::Sqrt => {
                let sum: f32 = (0..chains)
                    .map(|c| {
                        let s = float(t.wrapping_mul(chains) + c);
                        (0..steps).fold(s, |x, _| match self {
                            Op::Rcp => 1.0 / (x + s),
                            _ => (x + s).sqrt(),
                        })
                    })
                    .sum();
                sum.to_bits()
            }
            Op::MulU32 => (0..chains)
                .map(|c| {
                    let s = seed(t.wrapping_mul(chains) + c);
                    (0..steps).fold(s, |x, _| x.wrapping_mul(ODD) ^ s)
                })
                .fold(0, |h, x| h ^ x),
            Op::Fma16 => (0..chains)
                .map(|c| {
                    let lane = |j: u32| {
                        let s = f16_bits(float(t.wrapping_mul(2 * chains) + 2 * c + j));
                        let x =
                            (0..steps).fold(s, |x, _| f16_bits(f16_value(x) * HALF + f16_value(s)));
                        u32::from(x)
                    };
                    lane(0) | (lane(1) << 16)
                })
                .fold(0, |h, x| h ^ x),
        }
    }
}

/// A float in the normal range of halves, to the nearest half (ties to even).
pub fn f16_bits(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = (bits >> 16) & 0x8000;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7f_ffff;
    let mut half = ((exponent as u32) << 10) | (mantissa >> 13);
    let rest = mantissa & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && half & 1 == 1) {
        half += 1;
    }
    (sign | half) as u16
}

pub fn f16_value(h: u16) -> f32 {
    let h = u32::from(h);
    let exponent = (h >> 10) & 0x1f;
    f32::from_bits(((h & 0x8000) << 16) | ((exponent + 127 - 15) << 23) | ((h & 0x3ff) << 13))
}

pub struct Valu {
    op: Op,
    chains: u32,
    unroll: u32,
    wave: u32,
    group: u32,
}

impl Valu {
    pub const PARAMS: &[&str] = &["op", "chains", "unroll", "wave", "group"];
    pub const CODESIZE: &[&str] = &["n", "chains", "wave", "group"];

    pub fn new(args: &Args) -> Result<Valu, String> {
        let valu = Valu {
            op: Op::parse(args.text("op", "fma")?)?,
            chains: args.int("chains", 8)?,
            unroll: args.int("unroll", 8)?,
            wave: args.wave()?,
            group: args.group(256)?,
        };
        if valu.chains == 0 || valu.unroll == 0 || valu.chains > 64 {
            return Err("chains from 1 to 64, unroll 1 or more".to_owned());
        }
        if valu.op == Op::Mul && valu.unroll % 2 == 1 {
            return Err("`mul` halves and doubles in turn: its unroll is even".to_owned());
        }
        Ok(valu)
    }

    /// L7: a body of `n` multiply-adds in a row over `chains` chains.
    pub fn codesize(args: &Args) -> Result<Valu, String> {
        let (n, chains) = (args.int("n", 2048)?, args.int("chains", 8)?);
        if chains == 0 || n == 0 || n % chains != 0 {
            return Err(format!("n {n} is a multiple of chains {chains}"));
        }
        Ok(Valu {
            op: Op::Fma,
            chains,
            unroll: n / chains,
            wave: args.wave()?,
            group: args.group(64)?,
        })
    }
}

impl Workload for Valu {
    fn kernel(&self) -> Kernel {
        let mut s = format!(
            "{BINDINGS}{}void main(uint3 id : SV_DispatchThreadID)\n{{\n    uint t = id.x;\n",
            attributes(self.wave, self.group)
        );
        s += self.op.prologue();
        for c in 0..self.chains {
            s += &self.op.declare(c, self.chains);
        }
        s += "    [loop] for (uint i = 0; i < iterations; i++)\n    {\n";
        for at in 0..self.unroll {
            for c in 0..self.chains {
                s += &format!("        {}\n", self.op.step(c, at));
            }
        }
        s += "    }\n";
        s += &self.op.store(self.chains);
        s += "}\n";
        let args = if self.op == Op::Fma16 {
            vec!["-enable-16bit-types".to_owned()]
        } else {
            Vec::new()
        };
        Kernel {
            source: s,
            profile: "cs_6_6".to_owned(),
            args,
            group: self.group,
        }
    }

    fn input(&self) -> Vec<u32> {
        seeded(if self.op == Op::Fma16 { 10 } else { 23 })
    }

    fn input_key(&self) -> String {
        format!("seeds{}", if self.op == Op::Fma16 { 10 } else { 23 })
    }

    fn expected(&self, input: &[u32], iterations: u32, groups: u32) -> Vec<u32> {
        let steps = iterations * self.unroll;
        (0..groups * self.group)
            .map(|t| self.op.reference(input, t, self.chains, steps, self.unroll))
            .collect()
    }

    fn check(&self) -> Check {
        match self.op {
            Op::Rcp | Op::Sqrt => Check::Relative(1e-4),
            _ => Check::Exact,
        }
    }

    fn rules(&self) -> Vec<Rule> {
        let mut rules = common_rules(self.wave);
        let each = u64::from(self.chains * self.unroll);
        rules.push(Rule::in_loop(self.op.opcodes(), each));
        rules
    }

    fn observe(&self) -> Vec<&'static str> {
        let mut seen: Vec<&str> = self.op.opcodes().to_vec();
        seen.extend([
            "v_add_f32",
            "v_mul_f32",
            "v_pk_fma_f16",
            "v_fma_f16",
            "v_fmac_f16",
        ]);
        seen.dedup();
        seen
    }

    fn ops(&self) -> u64 {
        u64::from(self.chains * self.unroll)
    }
}

/// L9: every thread runs a branch whose predicate the compiler cannot know,
/// `((index ^ sel) & mask) == 0`, the same chains of multiply-adds on either side.
pub struct Diverge {
    mask: u32,
    sel: u32,
    chains: u32,
    unroll: u32,
    wave: u32,
    group: u32,
}

impl Diverge {
    pub const PARAMS: &[&str] = &["pattern", "chains", "unroll", "wave", "group"];

    pub fn new(args: &Args) -> Result<Diverge, String> {
        let (mask, sel) = match args.text("pattern", "even")? {
            "uniform" => (0, 0),
            "even" => (1, 0),
            "half16" => (16, 0),
            "half32" => (32, 0),
            "one-in-64" => (63, 0),
            other => {
                return Err(format!(
                    "`{other}` is no pattern: uniform, even, half16, half32, one-in-64"
                ));
            }
        };
        Ok(Diverge {
            mask,
            sel,
            chains: args.int("chains", 4)?.clamp(1, 64),
            unroll: args.int("unroll", 8)?.max(1),
            wave: args.wave()?,
            group: args.group(64)?,
        })
    }

    fn taken(&self, index: u32) -> bool {
        (index ^ self.sel) & self.mask == 0
    }
}

impl Workload for Diverge {
    fn kernel(&self) -> Kernel {
        let mut s = format!(
            "{BINDINGS}{}void main(uint3 id : SV_DispatchThreadID, uint gi : SV_GroupIndex)\n{{\n    uint t = id.x;\n    bool a = ((gi ^ (param >> 16)) & (param & 0xffff)) == 0;\n",
            attributes(self.wave, self.group)
        );
        s += Op::Fma.prologue();
        for c in 0..self.chains {
            s += &Op::Fma.declare(c, self.chains);
        }
        let body = |sign: &str| {
            (0..self.unroll * self.chains)
                .map(|n| {
                    let c = n % self.chains;
                    format!("            x{c} = mad(x{c}, m, {sign}s{c});\n")
                })
                .collect::<String>()
        };
        s += "    [loop] for (uint i = 0; i < iterations; i++)\n    {\n        [branch] if (a)\n        {\n";
        s += &body("");
        s += "        }\n        else\n        {\n";
        s += &body("-");
        s += "        }\n    }\n";
        s += &Op::Fma.store(self.chains);
        s += "}\n";
        Kernel {
            source: s,
            profile: "cs_6_6".to_owned(),
            args: Vec::new(),
            group: self.group,
        }
    }

    fn input(&self) -> Vec<u32> {
        seeded(23)
    }

    fn input_key(&self) -> String {
        "seeds23".to_owned()
    }

    fn param(&self) -> u32 {
        (self.sel << 16) | self.mask
    }

    fn expected(&self, input: &[u32], iterations: u32, groups: u32) -> Vec<u32> {
        let steps = iterations * self.unroll;
        (0..groups * self.group)
            .map(|t| {
                let sign = if self.taken(t % self.group) {
                    1.0
                } else {
                    -1.0
                };
                (0..self.chains)
                    .map(|c| {
                        let s = f32::from_bits(seed(input, t.wrapping_mul(self.chains) + c));
                        (0..steps).fold(s, |x, _| x * HALF + sign * s).to_bits()
                    })
                    .fold(0, |h, x| h ^ x)
            })
            .collect()
    }

    fn rules(&self) -> Vec<Rule> {
        let mut rules = common_rules(self.wave);
        rules.push(Rule::anywhere(&["s_cbranch_execz"], Cmp::AtLeast, 1));
        rules.push(Rule::in_loop(
            MULTIPLY_ADDS,
            u64::from(2 * self.chains * self.unroll),
        ));
        rules
    }

    fn observe(&self) -> Vec<&'static str> {
        vec![
            "s_cbranch_execz",
            "s_cbranch_execnz",
            "v_cndmask_b32",
            "s_and_saveexec_b32",
            "s_and_saveexec_b64",
        ]
    }

    fn ops(&self) -> u64 {
        u64::from(self.chains * self.unroll)
    }
}
