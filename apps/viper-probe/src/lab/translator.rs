//! L4 from the translator itself: a small console compute program, a chain of legacy
//! products and sums (`v_mul_legacy_f32`, `v_add_f32`) or of fused multiply-adds
//! (`v_fmac_f32`), packed as the console's compiler packs it and translated in this
//! process under LarpCity's active defaults for an RX 6700 XT. The other HLSL
//! forms remain independent microbenchmarks.
//!
//! The encoder and the packing follow the original VIper `corpus` frame:
//! `s0..s3` root constants, `s4` a table whose first view is the output,
//! `v0` the thread.

use larp_shader::emit::{self, HostModel, HostShader, Options};

const S_ENDPGM: u32 = 0xBF81_0000;
/// A VGPR as a source operand.
const V: u32 = 256;
const V_MOV_B32: u32 = 0x01;
const V_CVT_F32_U32: u32 = 0x06;
const V_ADD_F32: u32 = 0x03;
const V_MUL_LEGACY_F32: u32 = 0x07;
const V_LSHLREV_B32: u32 = 0x1A;
const V_FMAC_F32: u32 = 0x2B;

const fn k(n: u32) -> u32 {
    128 + n
}

const fn s_mov(sdst: u32, src0: u32) -> u32 {
    0xBE80_0000 | sdst << 16 | 0x03 << 8 | src0
}

const fn vop1(op: u32, vdst: u32, src0: u32) -> u32 {
    0x7E00_0000 | vdst << 17 | op << 9 | src0
}

const fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
    op << 25 | vdst << 17 | vsrc1 << 9 | src0
}

/// `s_load_dwordx4 s[8:11], s[4:5], 0`: the table's first view.
const LOAD_VIEW: [u32; 2] = [0xF400_0000 | 2 << 18 | 8 << 6 | 4 >> 1, 125 << 25];

/// Steps of the chain in the translated program.
pub const STEPS: u32 = 8;

/// The program: `x` the thread as a float, `m` and `s` the first two root constants as
/// floats, `STEPS` steps of the form's chain, `x` stored at the thread's dword.
pub fn program(legacy: bool) -> Vec<u32> {
    let mut code = vec![s_mov(21, 5), s_mov(5, k(0)), LOAD_VIEW[0], LOAD_VIEW[1]];
    code.extend([
        vop1(V_CVT_F32_U32, 2, V),
        vop1(V_CVT_F32_U32, 3, 0),
        vop1(V_CVT_F32_U32, 6, 1),
    ]);
    for _ in 0..STEPS {
        if legacy {
            code.push(vop2(V_MUL_LEGACY_F32, 4, V + 2, 3));
            code.push(vop2(V_ADD_F32, 2, V + 4, 6));
        } else {
            code.push(vop2(V_FMAC_F32, 2, V + 3, 6));
        }
    }
    code.extend([
        vop1(V_MOV_B32, 4, V + 2),
        vop2(V_LSHLREV_B32, 5, k(2), 0),
        0xE000_0000 | 0x1C << 18 | 1 << 12,
        0x80 << 24 | 2 << 16 | 4 << 8 | 5,
        S_ENDPGM,
    ]);
    code
}

/// A synthetic compute container with the translator probe's three table views.
pub fn container(code: &[u32]) -> Vec<u8> {
    viper_capture::synthetic::console_compute(code, 0, &[(3, 0), (3, 8), (2, 16)], &[])
}

/// What `viper-lab` takes an RX 6700 XT for.
pub fn rdna2() -> HostModel {
    HostModel {
        amd: true,
        rdna2: true,
        max_wave: 64,
        view_heap_limit: 999_999,
        view_title_limit: 606_782,
        ..HostModel::default()
    }
}

pub struct Translated {
    pub shader: HostShader,
    /// The options' canonical text and its digest (`Options::canonical`, `digest`).
    pub settings: String,
    pub digest: String,
    /// What the module holds, by kind of instruction and by callee, for the record.
    pub counts: Vec<(String, f64)>,
}

/// Translate the native legacy product or fused multiply-add baseline.
pub fn translate(name: &str) -> Result<Translated, String> {
    let legacy = match name {
        "or" => true,
        "fmad" => false,
        _ => return Err(format!("`{name}` is an HLSL-only experiment on this translator")),
    };
    let options = Options::from_vars(|_| None, rdna2());
    let console = container(&program(legacy));
    let (shader, stats) = emit::with_options(&options, || {
        emit::stats::translate(&console, emit::stats::Assumptions::default())
    })
    .map_err(|e| format!("the translator refused form {name}: {e}"))?;
    let mut counts = vec![("translator.steps".to_owned(), f64::from(STEPS))];
    if let Some(stats) = stats {
        counts.extend(
            stats
                .kinds
                .iter()
                .map(|(k, n)| (format!("translator.{k}"), f64::from(*n))),
        );
        counts.extend(
            stats
                .calls
                .iter()
                .map(|(k, n)| (format!("translator.{k}"), f64::from(*n))),
        );
    }
    Ok(Translated {
        shader,
        settings: options.canonical(),
        digest: options.digest(),
        counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_native_baselines_produce_translator_modules() {
        let legacy = translate("or").expect("legacy native translation");
        let fused = translate("fmad").expect("fused native translation");
        assert_eq!(&legacy.shader.dxil[..4], b"DXBC");
        assert_eq!(&fused.shader.dxil[..4], b"DXBC");
        assert_ne!(legacy.shader.dxil, fused.shader.dxil);
        assert_eq!(legacy.digest, fused.digest);
        assert!(translate("fast").is_err());
        assert!(translate("mul-add-split").is_err());
    }

    #[test]
    fn the_program_is_what_the_frame_and_the_form_say() {
        let legacy = program(true);
        let fused = program(false);
        assert_eq!(legacy.len(), fused.len() + STEPS as usize);
        assert_eq!(legacy.last(), Some(&S_ENDPGM));
        assert_eq!(fused[7] >> 25, V_FMAC_F32);
        assert_eq!(legacy[7] >> 25, V_MUL_LEGACY_F32);
        let c = container(&legacy);
        assert_eq!(&c[..4], b"DXBC");
        assert!(larp_shader::Container::parse(&c).is_ok());
    }
}
