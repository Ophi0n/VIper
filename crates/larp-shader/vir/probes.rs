//! Hardware probes of the table, for an RX 6700 XT: designed here, **not yet run**. No
//! entry's provenance may say "hardware" until one is.
//!
//! `probes/semantic_probe.hlsl` holds one variant per table operation HLSL reaches
//! ([`PROBES`]); [`expected`] is what the table says each must store. What HLSL cannot
//! reach is listed with the reason ([`UNREACHABLE`]). `probes/wave_layout.hlsl` asks the
//! structural question: whether a host wave of a compute program is a console wave.

use super::enc::{self, v};
use super::interp::Wave;
use super::spec::bind;

pub const SEMANTIC: &str = include_str!("probes/semantic_probe.hlsl");
pub const WAVE_LAYOUT: &str = include_str!("probes/wave_layout.hlsl");

/// Variant `index` of the semantic probe must compile to `opcode` and computes it on a
/// thread's dwords (`uniform`: on the constant buffer's).
pub struct Probe {
    pub index: u32,
    pub opcode: &'static str,
    pub uniform: bool,
}

const fn lane(index: u32, opcode: &'static str) -> Probe {
    Probe { index, opcode, uniform: false }
}

const fn uniform(index: u32, opcode: &'static str) -> Probe {
    Probe { index, opcode, uniform: true }
}

pub const PROBES: &[Probe] = &[
    lane(0, "v_add_f32"),
    lane(1, "v_sub_f32"),
    lane(2, "v_mul_f32"),
    lane(3, "v_fma_f32"),
    lane(4, "v_min_f32"),
    lane(5, "v_max_f32"),
    lane(6, "v_add_nc_u32"),
    lane(7, "v_sub_nc_u32"),
    lane(8, "v_mul_lo_u32"),
    lane(9, "v_and_b32"),
    lane(10, "v_or_b32"),
    lane(11, "v_xor_b32"),
    lane(12, "v_lshlrev_b32"),
    lane(13, "v_lshrrev_b32"),
    lane(14, "v_ashrrev_i32"),
    lane(15, "v_min_i32"),
    lane(16, "v_max_i32"),
    lane(17, "v_min_u32"),
    lane(18, "v_max_u32"),
    lane(19, "v_bfe_u32"),
    lane(20, "v_bfe_i32"),
    lane(21, "v_cndmask_b32"),
    lane(22, "v_cmp_lt_f32"),
    lane(23, "v_cmp_neq_f32"),
    lane(24, "v_cmp_nge_f32"),
    lane(25, "v_cmp_lt_u32"),
    lane(26, "v_cmp_gt_i32"),
    lane(27, "v_cvt_f32_i32"),
    lane(28, "v_cvt_f32_u32"),
    lane(29, "v_cvt_u32_f32"),
    lane(30, "v_cvt_i32_f32"),
    lane(31, "v_cvt_f16_f32"),
    lane(32, "v_cvt_f32_f16"),
    lane(33, "v_readfirstlane_b32"),
    lane(34, "v_fmac_f32"),
    lane(35, "v_add_co_ci_u32"),
    lane(36, "v_div_fmas_f32"),
    uniform(40, "s_add_u32"),
    uniform(41, "s_and_b32"),
    uniform(42, "s_or_b32"),
    uniform(43, "s_lshl_b32"),
    uniform(44, "s_lshr_b32"),
    uniform(45, "s_ashr_i32"),
    uniform(46, "s_bfe_u32"),
    uniform(47, "s_cselect_b32"),
    lane(50, "v_mul_legacy_f32"),
    lane(51, "v_mul_legacy_f32"),
    lane(52, "v_mul_legacy_f32"),
];

/// The entries added for translation validation, by the prefix of their name: the
/// semantic probe has no variant for them yet (`docs/viper/nuit/validation-traductions.md`
/// proposes the probes their counterexamples call for).
pub const NOT_YET_PROBED: &[&str] = &[
    "s_abs_i32",
    "s_absdiff_i32",
    "s_addc_u32",
    "s_bcnt0_i32_b32",
    "s_bcnt1_i32_b32",
    "s_bfe_i32",
    "s_bfm_b32",
    "s_bitcmp0_b32",
    "s_bitcmp1_b32",
    "s_bitset0_b32",
    "s_bitset1_b32",
    "s_brev_b32",
    "s_cmp_",
    "s_ff1_i32_b32",
    "s_flbit_i32",
    "s_max_i32",
    "s_max_u32",
    "s_min_i32",
    "s_min_u32",
    "s_mul_hi_i32",
    "s_mul_hi_u32",
    "s_mul_i32",
    "s_nand_b32",
    "s_nor_b32",
    "s_not_b32",
    "s_orn2_b32",
    "s_sext_i32_i8",
    "s_sub_i32",
    "s_sub_u32",
    "s_subb_u32",
    "s_xnor_b32",
    "v_add3_u32",
    "v_add_co_u32",
    "v_add_lshl_u32",
    "v_alignbit_b32",
    "v_and_or_b32",
    "v_bcnt_u32_b32",
    "v_bfi_b32",
    "v_bfm_b32",
    "v_bfrev_b32",
    "v_ceil_f32",
    "v_cvt_f32_ubyte",
    "v_cvt_flr_i32_f32",
    "v_cvt_pkrtz_f16_f32",
    "v_cvt_rpi_i32_f32",
    "v_ffbh_i32",
    "v_ffbh_u32",
    "v_ffbl_b32",
    "v_floor_f32",
    "v_fma_mix_f32",
    "v_fract_f32",
    "v_lshl_add_u32",
    "v_lshl_or_b32",
    "v_mad_i32_i24",
    "v_mad_legacy_f32",
    "v_mad_u32_u24",
    "v_max3_",
    "v_med3_",
    "v_min3_",
    "v_mul_hi_",
    "v_mul_i32_i24",
    "v_mul_u32_u24",
    "v_not_b32",
    "v_or3_b32",
    "v_perm_b32",
    "v_rcp_f32",
    "v_rndne_f32",
    "v_sub_co_ci_u32",
    "v_sub_co_u32",
    "v_subrev_co_ci_u32",
    "v_subrev_co_u32",
    "v_subrev_f32",
    "v_subrev_nc_u32",
    "v_trunc_f32",
    "v_xad_u32",
    "v_xnor_b32",
    "v_xor3_b32",
];

/// Table entries no HLSL reaches by itself, by the prefix of their name, and why.
pub const UNREACHABLE: &[(&str, &str)] = &[
    ("v_mac_f32", "removed from RDNA 2 (AMD's guide): no driver for this card emits it"),
    ("v_mac_legacy_f32", "on GFX10.3 the opcode is v_fmac_legacy_f32, which a driver emits only if it folds a legacy idiom followed by an add (probes 50 to 52 ask for the product)"),
    ("v_mov_b32", "a copy: present in every listing, nothing to compare"),
    ("v_cmpx_", "the driver's choice for control flow, not an HLSL operation: read from listings of branching shaders"),
    ("v_cmp_", "the conditions beside probes 22 to 26 are the same instruction family with another condition code; add variants as needed"),
    ("s_mov_b32", "a copy"),
    ("s_add_i32", "its SCC (signed overflow) has no HLSL expression; the sum is s_add_u32's"),
    ("s_xor_b32", "as s_and_b32 and s_or_b32, on demand"),
    ("s_andn2_b32", "emitted for masks, by the driver's choice"),
    ("s_and_saveexec_", "control flow of the driver's choice: read from listings"),
    ("s_load_dword", "descriptor and constant loads of the driver's choice: the address rule (two low bits ignored) is not reachable from HLSL"),
    ("s_buffer_load_dword", "a constant buffer load, in range only: what an out-of-range scalar load gives is not reachable (D3D12 bounds the view)"),
];

/// What the table says variant `p` stores for a thread with dwords `a`, `b`, `c` (a
/// uniform probe: the constant buffer's); `None` where the table has no single answer.
/// A compare stores its lane's bit.
pub fn expected(p: &Probe, [a, b, c]: [u32; 3]) -> Option<u32> {
    // (inside a sequence of the driver's own: the listing is compared by hand)
    if matches!(p.opcode, "v_add_co_ci_u32" | "v_div_fmas_f32") {
        return None;
    }
    let memory = |_| 0;
    let mut w = Wave::new(false, 1, &memory);
    (w.v[1][0], w.v[2][0], w.v[3][0], w.v[8][0]) = (a, b, c, c);
    (w.s[0], w.s[1], w.s[2]) = (a, b, c);
    let (x, y, z) = if p.uniform { (0, 1, 2) } else { (v(1), v(2), v(3)) };
    // Each probe as the instruction it must compile to, on the registers set above.
    let words = match p.opcode {
        "v_cndmask_b32" => [enc::words("v_cmp_lt_f32", 0, &[x, y], 0), enc::words(p.opcode, 8, &[x, y], 0)].concat(),
        "s_cselect_b32" => [enc::words("s_sub_u32", 16, &[x, y], 0), enc::words(p.opcode, 16, &[z, x], 0)].concat(),
        "s_bfe_u32" => {
            w.s[1] = b & 31 | (c & 31) << 16;
            enc::words(p.opcode, 16, &[x, y], 0)
        }
        "v_fmac_f32" => enc::words(p.opcode, 8, &[x, y], 0),
        _ => {
            let entry = super::table::entry(p.opcode).expect("a probe names a table entry");
            enc::words(p.opcode, if p.uniform { 16 } else { 8 }, &[x, y, z][..entry.roles.len()], 0)
        }
    };
    for inst in crate::gfx10::decode(&enc::bytes(&[words, vec![enc::sopp("s_endpgm", 0)]].concat())).expect("the probe's code") {
        // (`s_sub_u32`, which sets the probe's SCC, has no entry: its borrow is set here)
        match bind(&inst, false) {
            Ok(_) => w.step(&inst).expect("a table instruction"),
            Err(_) if inst.name() == Some("s_sub_u32") => w.scc = a < b,
            Err(_) => {}
        }
    }
    Some(match p.opcode {
        name if name.starts_with("v_cmp") => w.s[106] & 1,
        "v_readfirstlane_b32" => w.s[8],
        _ if p.uniform => w.s[16],
        _ => w.v[8][0],
    })
}
