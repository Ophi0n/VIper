//! L4: the forms `crates/larp-shader` emits for a console legacy product (`0 × anything
//! = 0`) and for a console fused multiply-add, written as the HLSL that compiles to the
//! same DXIL operations, in chains that time them.
//!
//! This file is the only place that knows the translator's strategies. Today they are
//! environment switches read once per process (`LARP_LEGACY_MUL_FORM`, `LARP_FMA_FORM`,
//! `LARP_FAST_LEGACY_MUL`, `emit/lower.rs`), so the forms are reproduced here by hand;
//! once the translator takes its options as a value (branch `viper/autolab-options`),
//! [`translator_form`] is what to replace by a translation of a small console program
//! under each option.

use super::valu::MULTIPLY_ADDS;
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    /// `min(|a|, |b|) == 0 ? +0 : a × b`: the translator's guard on RDNA 2.
    MinAbs,
    /// `a == 0 || b == 0 ? +0 : a × b`: `LARP_LEGACY_MUL_FORM=or`, the RDNA 4 default.
    Or,
    /// `(b == 0 ? 0 : a) × (a == 0 ? 0 : b)`: `LARP_LEGACY_MUL_FORM=masked`.
    Masked,
    /// `a × b` without a flag: `LARP_FAST_LEGACY_MUL=1`.
    Plain,
    /// `a × b` with every fast-math flag: `LARP_LEGACY_MUL_FORM=fast`.
    Fast,
    /// `dx.op` FMad: `LARP_FMA_FORM` unset or `fmad`.
    FMad,
    /// `fmul` then `fadd`, every fast-math flag: `LARP_FMA_FORM=fast`.
    MulAddFast,
    /// `fmul` then `fadd` without a flag: `LARP_FMA_FORM=split`.
    MulAddSplit,
}

const FORMS: [(&str, Form, &str); 8] = [
    (
        "minabs",
        Form::MinAbs,
        "LARP_LEGACY_MUL_FORM=minabs (the default on RDNA 2)",
    ),
    (
        "or",
        Form::Or,
        "LARP_LEGACY_MUL_FORM=or (the default on RDNA 4)",
    ),
    ("masked", Form::Masked, "LARP_LEGACY_MUL_FORM=masked"),
    ("plain", Form::Plain, "LARP_FAST_LEGACY_MUL=1"),
    ("fast", Form::Fast, "LARP_LEGACY_MUL_FORM=fast"),
    ("fmad", Form::FMad, "LARP_FMA_FORM=fmad (the default)"),
    ("mul-add-fast", Form::MulAddFast, "LARP_FMA_FORM=fast"),
    ("mul-add-split", Form::MulAddSplit, "LARP_FMA_FORM=split"),
];

/// The translator switch a form stands for.
pub fn translator_form(name: &str) -> Option<&'static str> {
    FORMS
        .iter()
        .find(|(n, _, _)| *n == name)
        .map(|(_, _, s)| *s)
}

impl Form {
    /// Whether the translator's DXIL carries no fast-math flag for this form: then the
    /// HLSL is `precise`.
    fn precise(self) -> bool {
        !matches!(self, Form::Fast | Form::MulAddFast | Form::FMad)
    }

    /// One step of a chain: `x` becomes the console's `x × m + s` (`m` is 0.5, so the
    /// product is exact and every form gives the same bits).
    fn step(self, c: u32) -> String {
        let (x, s) = (format!("x{c}"), format!("s{c}"));
        let product = match self {
            Form::MinAbs => format!("(min(abs({x}), abs(m)) == 0.0f ? 0.0f : {x} * m)"),
            Form::Or => format!("(({x} == 0.0f || m == 0.0f) ? 0.0f : {x} * m)"),
            Form::Masked => format!("((m == 0.0f ? 0.0f : {x}) * ({x} == 0.0f ? 0.0f : m))"),
            Form::Plain | Form::Fast | Form::MulAddFast | Form::MulAddSplit => format!("{x} * m"),
            Form::FMad => return format!("{x} = mad({x}, m, {s});"),
        };
        format!("{x} = {product} + {s};")
    }
}

pub struct Forms {
    name: String,
    form: Form,
    precise: bool,
    chains: u32,
    unroll: u32,
    wave: u32,
    group: u32,
}

impl Forms {
    pub const PARAMS: &[&str] = &["form", "precise", "chains", "unroll", "wave", "group"];

    pub fn new(args: &Args) -> Result<Forms, String> {
        let name = args.text("form", "minabs")?;
        let Some(&(_, form, _)) = FORMS.iter().find(|(n, _, _)| *n == name) else {
            let names: Vec<&str> = FORMS.iter().map(|(n, _, _)| *n).collect();
            return Err(format!("`{name}` is no form: {}", names.join(", ")));
        };
        Ok(Forms {
            name: name.to_owned(),
            form,
            precise: args.flag("precise", form.precise())?,
            chains: args.int("chains", 8)?.clamp(1, 64),
            unroll: args.int("unroll", 4)?.max(1),
            wave: args.wave()?,
            group: args.group(256)?,
        })
    }
}

impl Workload for Forms {
    fn kernel(&self) -> Kernel {
        let mut s = format!(
            "{BINDINGS}// {}\n{}void main(uint3 id : SV_DispatchThreadID)\n{{\n    uint t = id.x;\n    float m = asfloat(input.Load(0));\n",
            translator_form(&self.name).unwrap_or_default(),
            attributes(self.wave, self.group)
        );
        let precise = if self.precise { "precise " } else { "" };
        for c in 0..self.chains {
            let seed = seed_hlsl(&format!("t * {} + {c}", self.chains));
            s += &format!("    float s{c} = asfloat({seed});\n    {precise}float x{c} = s{c};\n");
        }
        s += "    [loop] for (uint i = 0; i < iterations; i++)\n    {\n";
        for _ in 0..self.unroll {
            for c in 0..self.chains {
                s += &format!("        {}\n", self.form.step(c));
            }
        }
        s += "    }\n";
        let all: Vec<String> = (0..self.chains).map(|c| format!("asuint(x{c})")).collect();
        s += &format!("    output.Store(4 * t, {});\n}}\n", all.join(" ^ "));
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

    fn expected(&self, input: &[u32], iterations: u32, groups: u32) -> Vec<u32> {
        let steps = iterations * self.unroll;
        (0..groups * self.group)
            .map(|t| {
                (0..self.chains)
                    .map(|c| {
                        let s = f32::from_bits(seed(input, t.wrapping_mul(self.chains) + c));
                        (0..steps).fold(s, |x, _| x * HALF + s).to_bits()
                    })
                    .fold(0, |h, x| h ^ x)
            })
            .collect()
    }

    fn rules(&self) -> Vec<Rule> {
        common_rules(self.wave)
    }

    fn observe(&self) -> Vec<&'static str> {
        let mut seen = MULTIPLY_ADDS.to_vec();
        seen.extend([
            "v_mul_f32",
            "v_add_f32",
            "v_mul_legacy_f32",
            "v_mac_legacy_f32",
            "v_mad_legacy_f32",
            "v_fmac_legacy_f32",
            "v_fma_legacy_f32",
            "v_cndmask_b32",
            "v_min_f32",
            "v_cmp_*",
            "v_*",
        ]);
        seen
    }

    fn ops(&self) -> u64 {
        u64::from(self.chains * self.unroll)
    }

    fn settings(&self) -> Vec<(&'static str, String)> {
        let switch = translator_form(&self.name).unwrap_or_default();
        vec![
            ("translator", switch.to_owned()),
            ("precise", self.precise.to_string()),
        ]
    }
}
