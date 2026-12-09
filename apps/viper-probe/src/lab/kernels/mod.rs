//! Synthetic workloads, as HLSL text: what each experiment times, what its machine code
//! must hold, and what it stores, computed again on the CPU so that a wrong run fails.
//!
//! Every kernel has the bindings of `gpu::Pipeline`: four root constants at `b0`
//! (`iterations`, `zero`, `sentinel`, `param`), the input at `t0`, the output at `u0`.
//! Nothing it computes is known to the compilers: the loop count, the multipliers and
//! the seeds are read at run time, `zero` is 0 and `sentinel` never matches, and every
//! accumulator reaches the output.

mod forms;
mod memory;
mod valu;

use crate::lab::isa::{Cmp, Rule};
use crate::lab::json::Json;
use crate::lab::plan::Rng;
use crate::lab::spec::Params;

pub use forms::switch;

pub struct Kernel {
    pub source: String,
    pub profile: String,
    /// dxc arguments beyond the profile and the entry point.
    pub args: Vec<String>,
    /// Threads in a group.
    pub group: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Check {
    Exact,
    /// Floats within this relative distance: approximate instructions (`v_rcp_f32`).
    Relative(f32),
}

impl Check {
    pub fn compare(self, expected: &[u32], got: &[u32]) -> Result<(), String> {
        let differ: Vec<usize> = (0..expected.len())
            .filter(|&at| !got.get(at).is_some_and(|&g| self.same(expected[at], g)))
            .collect();
        let Some(&at) = differ.first() else {
            return Ok(());
        };
        let got = got
            .get(at)
            .map_or("nothing".to_owned(), |g| format!("{g:#010x}"));
        Err(format!(
            "dword {at}: the CPU reference has {:#010x}, the adapter {got} ({} of {} dwords differ)",
            expected[at],
            differ.len(),
            expected.len()
        ))
    }

    fn same(self, a: u32, b: u32) -> bool {
        match self {
            Check::Exact => a == b,
            Check::Relative(tolerance) => {
                let (a, b) = (f32::from_bits(a), f32::from_bits(b));
                (a - b).abs() <= tolerance * a.abs().max(b.abs())
            }
        }
    }
}

/// The values of `b0`: `zero` is 0 and `sentinel` never matches what a kernel computes.
pub const ZERO: u32 = 0;
pub const SENTINEL: u32 = 0xFFFF_FFFF;

/// Dwords of uniform values at the head of every input.
pub const HEADER: u32 = 16;
pub const HALF: f32 = 0.5;
pub const TWO: f32 = 2.0;
/// An odd multiplier, for integer chains.
pub const ODD: u32 = 0x9E37_79B1;
/// Per-thread seeds after the header.
pub const SEEDS: u32 = 4096;

pub fn header() -> Vec<u32> {
    let mut h = vec![0; HEADER as usize];
    h[0] = HALF.to_bits();
    h[1] = TWO.to_bits();
    h[2] = ODD;
    h
}

/// The header and floats in [1, 2), with only `mantissa` random bits (10 makes them
/// exact halves).
pub fn seeded(mantissa: u32) -> Vec<u32> {
    let mut rng = Rng::new(0x5EED + u64::from(mantissa));
    let mut input = header();
    let shift = 23 - mantissa;
    input.extend(
        (0..SEEDS)
            .map(|_| 0x3F80_0000 | ((rng.next_u64() as u32 & ((1 << mantissa) - 1)) << shift)),
    );
    input
}

pub fn seed(input: &[u32], index: u32) -> u32 {
    input[(HEADER + (index & (SEEDS - 1))) as usize]
}

/// The HLSL that loads seed `index` (an expression).
pub fn seed_hlsl(index: &str) -> String {
    format!("input.Load(4 * ({HEADER} + (({index}) & {})))", SEEDS - 1)
}

pub const BINDINGS: &str = "\
cbuffer Constants : register(b0) { uint iterations; uint zero; uint sentinel; uint param; };
ByteAddressBuffer input : register(t0);
RWByteAddressBuffer output : register(u0);
";

/// `[WaveSize(n)]` where a wave size is asked for, and `[numthreads(group, 1, 1)]`.
pub fn attributes(wave: u32, group: u32) -> String {
    let size = if wave == 0 {
        String::new()
    } else {
        format!("[WaveSize({wave})]\n")
    };
    format!("{size}[numthreads({group}, 1, 1)]\n")
}

/// What every workload is, whatever its family.
pub trait Workload {
    fn kernel(&self) -> Kernel;
    fn input(&self) -> Vec<u32>;
    /// Workloads with the same key share one input buffer.
    fn input_key(&self) -> String;
    /// The fourth constant of `b0`.
    fn param(&self) -> u32 {
        0
    }
    fn out_dwords(&self, groups: u32) -> usize {
        (groups * self.kernel().group) as usize
    }
    /// What a dispatch of `groups` groups of `iterations` stores, by the CPU.
    fn expected(&self, input: &[u32], iterations: u32, groups: u32) -> Vec<u32>;
    fn check(&self) -> Check {
        Check::Exact
    }
    /// What the machine code must hold for the run to measure what it claims to.
    fn rules(&self) -> Vec<Rule>;
    /// Opcodes counted in the hot loop and recorded, without a verdict.
    fn observe(&self) -> Vec<&'static str> {
        Vec::new()
    }
    /// The measured operations one thread makes in one iteration.
    fn ops(&self) -> u64;
    /// What the variant stands for beyond its parameters (a translator switch).
    fn settings(&self) -> Vec<(&'static str, String)> {
        Vec::new()
    }
    /// The translator form the variant stands for, whose module `lab::translator` makes.
    fn translation(&self) -> Option<&str> {
        None
    }
}

/// Parameters the session reads, not the workload.
pub const SESSION: [&str; 5] = ["groups", "iterations", "mode", "idle_ms", "dispatch"];

pub struct Args<'a> {
    params: &'a Params,
}

impl Args<'_> {
    pub fn int(&self, key: &str, default: u32) -> Result<u32, String> {
        match self.params.get(key) {
            None => Ok(default),
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or(format!("`{key}` is no whole number")),
        }
    }

    pub fn text<'b>(&'b self, key: &str, default: &'b str) -> Result<&'b str, String> {
        match self.params.get(key) {
            None => Ok(default),
            Some(v) => v.as_str().ok_or(format!("`{key}` is no string")),
        }
    }

    pub fn flag(&self, key: &str, default: bool) -> Result<bool, String> {
        match self.params.get(key) {
            None => Ok(default),
            Some(Json::Bool(b)) => Ok(*b),
            Some(_) => Err(format!("`{key}` is no boolean")),
        }
    }

    pub fn wave(&self) -> Result<u32, String> {
        let wave = self.int("wave", 0)?;
        if ![0, 32, 64].contains(&wave) {
            return Err(format!("wave {wave}: 0 (the driver's choice), 32 or 64"));
        }
        Ok(wave)
    }

    pub fn group(&self, default: u32) -> Result<u32, String> {
        let group = self.int("group", default)?;
        if !(1..=1024).contains(&group) {
            return Err(format!("group {group}: from 1 to 1024 threads"));
        }
        Ok(group)
    }
}

/// The workload `name` with `params`; an error names a parameter it does not know.
pub fn workload(name: &str, params: &Params) -> Result<Box<dyn Workload>, String> {
    let args = Args { params };
    let (made, known): (Box<dyn Workload>, &[&str]) = match name {
        "empty" => (Box::new(valu::Empty::new(&args)?), valu::Empty::PARAMS),
        "valu" => (Box::new(valu::Valu::new(&args)?), valu::Valu::PARAMS),
        "codesize" => (Box::new(valu::Valu::codesize(&args)?), valu::Valu::CODESIZE),
        "diverge" => (Box::new(valu::Diverge::new(&args)?), valu::Diverge::PARAMS),
        "forms" => (Box::new(forms::Forms::new(&args)?), forms::Forms::PARAMS),
        "pressure" => (
            Box::new(memory::Pressure::new(&args)?),
            memory::Pressure::PARAMS,
        ),
        "chase" => (Box::new(memory::Chase::new(&args)?), memory::Chase::PARAMS),
        "barrier" => (
            Box::new(memory::Barrier::new(&args)?),
            memory::Barrier::PARAMS,
        ),
        _ => {
            return Err(format!(
                "`{name}` is no workload: empty, valu, codesize, diverge, forms, pressure, chase, barrier"
            ));
        }
    };
    if let Some(unknown) = params
        .keys()
        .find(|k| !SESSION.contains(&k.as_str()) && !known.contains(&k.as_str()))
    {
        return Err(format!(
            "`{unknown}` is no parameter of `{name}`: {}",
            known.join(", ")
        ));
    }
    Ok(made)
}

/// The reference kernel of every round (L1): independent fused multiply-adds at full
/// occupancy, `groups` groups of 256 threads.
pub fn reference() -> Params {
    [
        ("op", Json::Str("fma".to_owned())),
        ("chains", Json::Num(8.0)),
        ("unroll", Json::Num(8.0)),
        ("group", Json::Num(256.0)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

/// Rules every kernel is held to: no scratch, no spill, the wave size asked for.
pub fn common_rules(wave: u32) -> Vec<Rule> {
    let mut rules = vec![
        Rule::stat("scratch", Cmp::Eq, 0),
        Rule::anywhere(&["scratch_*"], Cmp::Eq, 0),
    ];
    if wave != 0 {
        rules.push(Rule::stat("wave", Cmp::Eq, u64::from(wave)));
    }
    rules
}

#[cfg(test)]
mod tests;
