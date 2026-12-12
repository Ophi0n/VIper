//! Registers and memory: occupancy through register pressure (L5) and spilling past it
//! (L6), a pointer chase through the memory hierarchy (L8), and a group barrier around an
//! exchange in LDS (L10).

use super::valu::MULTIPLY_ADDS;
use super::*;

/// Where the chain of a pointer chase begins in the input: after the header and seeds.
const CHAIN: u32 = HEADER + SEEDS;

/// A chain over `bytes` of memory, one element every `stride` bytes: each element holds
/// the dword index (from [`CHAIN`]) of the next. One cycle through every element, in a
/// random order or in address order.
fn chain(bytes: u64, stride: u32, random: bool) -> Vec<u32> {
    let step = (stride / 4) as usize;
    let count = elements(bytes, stride) as usize;
    let mut order: Vec<usize> = (0..count).collect();
    if random {
        Rng::new(0xC4A5E).shuffle(&mut order[1..]);
    }
    let mut words = vec![0; count * step];
    for at in 0..count {
        let (here, next) = (order[at], order[(at + 1) % count]);
        words[here * step] = (next * step) as u32;
    }
    words
}

fn chase_hlsl(index: &str, mask: &str) -> String {
    format!("{index} = input.Load(4 * ({CHAIN} + ({index} | {mask})));")
}

fn follow(input: &[u32], from: u32, steps: u32) -> u32 {
    (0..steps).fold(from, |at, _| input[(CHAIN + at) as usize])
}

/// L5 and L6: `live` values that stay live across the loop, whatever its body does,
/// because a branch inside it that never runs changes them all.
pub struct Pressure {
    live: u32,
    chase: Option<(u64, u32)>,
    chains: u32,
    unroll: u32,
    spill: bool,
    wave: u32,
    group: u32,
}

impl Pressure {
    pub const PARAMS: &[&str] = &[
        "live",
        "body",
        "footprint_kib",
        "stride",
        "chains",
        "unroll",
        "spill",
        "wave",
        "group",
    ];

    pub fn new(args: &Args) -> Result<Pressure, String> {
        let chase = match args.text("body", "alu")? {
            "alu" => None,
            "chase" => Some((
                u64::from(args.int("footprint_kib", 64)?.max(1)) * 1024,
                stride(args)?,
            )),
            other => return Err(format!("`{other}` is no body: alu or chase")),
        };
        Ok(Pressure {
            live: args.int("live", 32)?.clamp(1, 512),
            chase,
            chains: args.int("chains", 8)?.clamp(1, 32),
            unroll: args.int("unroll", 4)?.max(1),
            spill: args.flag("spill", false)?,
            wave: args.wave()?,
            group: args.group(256)?,
        })
    }

    fn start(&self, t: u32) -> u32 {
        let Some((bytes, stride)) = self.chase else {
            return 0;
        };
        (t.wrapping_mul(7919) % elements(bytes, stride)) * (stride / 4)
    }
}

/// Elements of a chain over `bytes`, one every `stride` bytes.
fn elements(bytes: u64, stride: u32) -> u32 {
    (bytes / u64::from(stride)).clamp(2, u64::from(u32::MAX)) as u32
}

fn stride(args: &Args) -> Result<u32, String> {
    let stride = args.int("stride", 128)?;
    if stride < 4 || stride % 4 != 0 {
        return Err(format!("stride {stride}: a multiple of 4 bytes"));
    }
    Ok(stride)
}

impl Workload for Pressure {
    fn kernel(&self) -> Kernel {
        let n = self.live;
        let mut s = format!(
            "{BINDINGS}{}void main(uint3 id : SV_DispatchThreadID)\n{{\n    uint t = id.x;\n    uint k = input.Load(8);\n    float m = asfloat(input.Load(0));\n",
            attributes(self.wave, self.group)
        );
        for v in 0..n {
            s += &format!(
                "    uint v{v} = {} * k + t;\n",
                seed_hlsl(&format!("t * {n} + {v}"))
            );
        }
        s += "    uint state = t | zero;\n";
        match self.chase {
            Some((bytes, stride)) => {
                s += &format!(
                    "    uint idx = ((t * 7919u) % {}u) * {}u;\n",
                    elements(bytes, stride),
                    stride / 4
                );
            }
            None => {
                for c in 0..self.chains {
                    let seed = seed_hlsl(&format!("t * {} + {c}", self.chains));
                    s += &format!("    float s{c} = asfloat({seed});\n    float x{c} = s{c};\n");
                }
            }
        }
        s += "    [loop] for (uint i = 0; i < iterations; i++)\n    {\n";
        for _ in 0..self.unroll {
            match self.chase {
                Some(_) => s += &format!("        {}\n", chase_hlsl("idx", "zero")),
                None => {
                    for c in 0..self.chains {
                        s += &format!("        x{c} = mad(x{c}, m, s{c});\n");
                    }
                }
            }
        }
        s += match self.chase {
            Some(_) => "        state ^= idx;\n",
            None => "        state ^= asuint(x0);\n",
        };
        s += "        [branch] if (state == sentinel)\n        {\n";
        for v in 0..n {
            s += &format!("            v{v} = v{v} * 3u + state;\n");
        }
        s += "        }\n    }\n    uint h = state";
        for v in 0..n {
            s += &format!(" ^ v{v}");
        }
        if self.chase.is_none() {
            for c in 0..self.chains {
                s += &format!(" ^ asuint(x{c})");
            }
        }
        s += ";\n    output.Store(4 * t, h);\n}\n";
        Kernel {
            source: s,
            profile: "cs_6_6".to_owned(),
            args: Vec::new(),
            group: self.group,
        }
    }

    fn input(&self) -> Vec<u32> {
        let mut input = seeded(23);
        if let Some((bytes, stride)) = self.chase {
            input.extend(chain(bytes, stride, true));
        }
        input
    }

    fn input_key(&self) -> String {
        match self.chase {
            Some((bytes, stride)) => format!("seeds23+chain:{bytes}:{stride}:random"),
            None => "seeds23".to_owned(),
        }
    }

    fn expected(&self, input: &[u32], iterations: u32, groups: u32) -> Vec<u32> {
        let n = self.live;
        (0..groups * self.group)
            .map(|t| {
                let mut v: Vec<u32> = (0..n)
                    .map(|i| {
                        seed(input, t.wrapping_mul(n) + i)
                            .wrapping_mul(ODD)
                            .wrapping_add(t)
                    })
                    .collect();
                let mut state = t;
                let mut idx = self.start(t);
                let seeds: Vec<f32> = (0..self.chains)
                    .map(|c| f32::from_bits(seed(input, t.wrapping_mul(self.chains) + c)))
                    .collect();
                let mut x = seeds.clone();
                for _ in 0..iterations {
                    match self.chase {
                        Some(_) => {
                            idx = follow(input, idx, self.unroll);
                            state ^= idx;
                        }
                        None => {
                            for _ in 0..self.unroll {
                                for (x, s) in x.iter_mut().zip(&seeds) {
                                    *x = *x * HALF + s;
                                }
                            }
                            state ^= x[0].to_bits();
                        }
                    }
                    if state == SENTINEL {
                        v.iter_mut()
                            .for_each(|v| *v = v.wrapping_mul(3).wrapping_add(state));
                    }
                }
                let mut h = v.iter().fold(state, |h, v| h ^ v);
                if self.chase.is_none() {
                    h = x.iter().fold(h, |h, x| h ^ x.to_bits());
                }
                h
            })
            .collect()
    }

    fn rules(&self) -> Vec<Rule> {
        let mut rules = vec![];
        if self.spill {
            rules.push(Rule::stat("scratch", Cmp::AtLeast, 1));
        } else {
            rules.extend(common_rules(self.wave));
        }
        if self.wave != 0 && self.spill {
            rules.push(Rule::stat("wave", Cmp::Eq, u64::from(self.wave)));
        }
        rules.push(match self.chase {
            Some(_) => Rule::in_loop(
                &["buffer_load_dword", "global_load_dword"],
                u64::from(self.unroll),
            ),
            None => Rule::in_loop(MULTIPLY_ADDS, u64::from(self.chains * self.unroll)),
        });
        rules
    }

    fn observe(&self) -> Vec<&'static str> {
        vec![
            "buffer_load_dword",
            "global_load_dword",
            "scratch_*",
            "buffer_store_dword",
            "s_waitcnt",
        ]
    }

    fn ops(&self) -> u64 {
        match self.chase {
            Some(_) => u64::from(self.unroll),
            None => u64::from(self.chains * self.unroll),
        }
    }
}

/// L8: one lane follows a chain through `footprint` bytes, each load's address the
/// value of the one before; by a vector or a scalar load.
pub struct Chase {
    bytes: u64,
    stride: u32,
    random: bool,
    scalar: bool,
    unroll: u32,
}

impl Chase {
    pub const PARAMS: &[&str] = &["footprint_kib", "stride", "pattern", "path", "unroll"];

    pub fn new(args: &Args) -> Result<Chase, String> {
        let random = match args.text("pattern", "random")? {
            "random" => true,
            "sequential" => false,
            other => return Err(format!("`{other}` is no pattern: random or sequential")),
        };
        let scalar = match args.text("path", "vector")? {
            "vector" => false,
            "scalar" => true,
            other => return Err(format!("`{other}` is no path: vector or scalar")),
        };
        Ok(Chase {
            bytes: u64::from(args.int("footprint_kib", 64)?.max(1)) * 1024,
            stride: stride(args)?,
            random,
            scalar,
            unroll: args.int("unroll", 8)?.max(1),
        })
    }
}

impl Workload for Chase {
    fn kernel(&self) -> Kernel {
        let (start, mask) = if self.scalar {
            ("    uint idx = param;\n", "zero")
        } else {
            (
                "    uint lane = WaveGetLaneIndex() & zero;\n    uint idx = param + lane;\n",
                "lane",
            )
        };
        let mut s = format!(
            "{BINDINGS}[numthreads(1, 1, 1)]\nvoid main(uint3 group : SV_GroupID)\n{{\n{start}    [loop] for (uint i = 0; i < iterations; i++)\n    {{\n"
        );
        for _ in 0..self.unroll {
            s += &format!("        {}\n", chase_hlsl("idx", mask));
        }
        s += "    }\n    output.Store(4 * group.x, idx);\n}\n";
        Kernel {
            source: s,
            profile: "cs_6_6".to_owned(),
            args: Vec::new(),
            group: 1,
        }
    }

    fn input(&self) -> Vec<u32> {
        let mut input = seeded(23);
        input.extend(chain(self.bytes, self.stride, self.random));
        input
    }

    fn input_key(&self) -> String {
        let order = if self.random { "random" } else { "sequential" };
        format!("seeds23+chain:{}:{}:{order}", self.bytes, self.stride)
    }

    fn expected(&self, input: &[u32], iterations: u32, groups: u32) -> Vec<u32> {
        vec![follow(input, self.param(), iterations * self.unroll); groups as usize]
    }

    fn rules(&self) -> Vec<Rule> {
        let loads: &[&str] = if self.scalar {
            &["s_buffer_load_dword", "s_load_dword"]
        } else {
            &["buffer_load_dword", "global_load_dword"]
        };
        let mut rules = common_rules(0);
        rules.push(Rule::in_loop(loads, u64::from(self.unroll)));
        rules.push(Rule::in_loop(&["s_waitcnt"], u64::from(self.unroll)));
        rules
    }

    fn observe(&self) -> Vec<&'static str> {
        vec![
            "s_buffer_load_dword",
            "s_load_dword",
            "buffer_load_dword",
            "global_load_dword",
            "s_waitcnt",
        ]
    }

    fn ops(&self) -> u64 {
        u64::from(self.unroll)
    }
}

/// L10, in the group: waves exchange a value through LDS between two group barriers,
/// so that each barrier is needed.
pub struct Barrier {
    group: u32,
    wave: u32,
}

impl Barrier {
    pub const PARAMS: &[&str] = &["group", "wave"];

    pub fn new(args: &Args) -> Result<Barrier, String> {
        let group = args.group(256)?;
        if group < 64 || !group.is_power_of_two() {
            return Err(format!("group {group}: a power of two from 64"));
        }
        Ok(Barrier {
            group,
            wave: args.wave()?,
        })
    }
}

impl Workload for Barrier {
    fn kernel(&self) -> Kernel {
        let g = self.group;
        let source = format!(
            "{BINDINGS}groupshared uint lds[{g}];\n{}void main(uint3 id : SV_DispatchThreadID, uint gi : SV_GroupIndex)\n{{\n    uint x = {};\n    [loop] for (uint i = 0; i < iterations; i++)\n    {{\n        lds[gi] = x;\n        GroupMemoryBarrierWithGroupSync();\n        x = (x * 3u) ^ lds[(gi + 32u) & {}u];\n        GroupMemoryBarrierWithGroupSync();\n    }}\n    output.Store(4 * id.x, x);\n}}\n",
            attributes(self.wave, g),
            seed_hlsl("id.x"),
            g - 1
        );
        Kernel {
            source,
            profile: "cs_6_6".to_owned(),
            args: Vec::new(),
            group: g,
        }
    }

    fn input(&self) -> Vec<u32> {
        seeded(23)
    }

    fn input_key(&self) -> String {
        "seeds23".to_owned()
    }

    fn expected(&self, input: &[u32], iterations: u32, groups: u32) -> Vec<u32> {
        let g = self.group;
        (0..groups)
            .flat_map(|group| {
                let mut x: Vec<u32> = (0..g).map(|i| seed(input, group * g + i)).collect();
                for _ in 0..iterations {
                    let lds = x.clone();
                    for (i, x) in x.iter_mut().enumerate() {
                        *x = x.wrapping_mul(3) ^ lds[(i + 32) & (g as usize - 1)];
                    }
                }
                x
            })
            .collect()
    }

    fn rules(&self) -> Vec<Rule> {
        let mut rules = common_rules(self.wave);
        rules.push(Rule::in_loop(&["s_barrier"], 1));
        rules.push(Rule::in_loop(
            &["ds_write_b32", "ds_write2_b32", "ds_store_b32"],
            1,
        ));
        rules
    }

    fn observe(&self) -> Vec<&'static str> {
        vec!["s_barrier", "ds_write_b32", "ds_read_b32", "s_waitcnt"]
    }

    fn ops(&self) -> u64 {
        2
    }
}
