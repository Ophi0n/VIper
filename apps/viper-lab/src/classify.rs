//! The one reading of RDNA machine code the lab has: an instruction's
//! classes by its mnemonic, and the registers its operands name. The console
//! side (larp-shader's decoder) and the host side (a compiler's listing) go
//! through it alike, so their counts compare.

use crate::json::Json;

/// The classes, by their bit in [`classes`]. One instruction can be of
/// several: `v_min_u32` is `vector`, `min_max` and `unsigned_min`.
pub const CLASSES: [&str; 18] = [
    "scalar",
    "vector",
    "compare",
    "select",
    "min_max",
    "unsigned_min",
    "lane_read",
    "scalar_load",
    "buffer_load",
    "image",
    "lds",
    "scratch",
    "store",
    "branch",
    "waitcnt",
    "legacy",
    "f16",
    "atomic",
];

const fn bit(class: &str) -> u32 {
    let mut i = 0;
    while i < CLASSES.len() {
        if eq(CLASSES[i].as_bytes(), class.as_bytes()) {
            return 1 << i;
        }
        i += 1;
    }
    panic!("no such class");
}

const fn eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const SCALAR: u32 = bit("scalar");
const VECTOR: u32 = bit("vector");
const COMPARE: u32 = bit("compare");
const SELECT: u32 = bit("select");
const MIN_MAX: u32 = bit("min_max");
const UNSIGNED_MIN: u32 = bit("unsigned_min");
const LANE_READ: u32 = bit("lane_read");
const SCALAR_LOAD: u32 = bit("scalar_load");
const BUFFER_LOAD: u32 = bit("buffer_load");
const IMAGE: u32 = bit("image");
const LDS: u32 = bit("lds");
const SCRATCH: u32 = bit("scratch");
const STORE: u32 = bit("store");
const BRANCH: u32 = bit("branch");
const WAITCNT: u32 = bit("waitcnt");
const LEGACY: u32 = bit("legacy");
const F16: u32 = bit("f16");
const ATOMIC: u32 = bit("atomic");

/// What starts a mnemonic of the instruction set (`exp` is one whole).
const FAMILIES: [&str; 9] = [
    "s_", "v_", "ds_", "buffer_", "tbuffer_", "image_", "flat_", "global_", "scratch_",
];

/// Whether `word` reads as a mnemonic: `v_add_f32`, `buffer_load_dword`, `exp`.
pub fn is_mnemonic(word: &str) -> bool {
    let plain = word
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    plain
        && (word == "exp"
            || FAMILIES
                .iter()
                .any(|f| word.len() > f.len() && word.starts_with(f)))
}

/// The classes of a mnemonic, as bits by [`CLASSES`].
pub fn classes(mnemonic: &str) -> u32 {
    let m = mnemonic;
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| m.starts_with(p));
    let memory = starts(&["buffer_", "tbuffer_", "flat_", "global_"]);
    let scratch = starts(&["scratch_", "s_scratch_"]);
    let mut c = 0;
    if m.starts_with("s_") {
        c |= SCALAR;
    }
    if m.starts_with("v_") {
        c |= VECTOR;
    }
    if starts(&["v_cmp", "s_cmp", "s_bitcmp"]) {
        c |= COMPARE;
    }
    if starts(&["v_cndmask_", "s_cselect_"]) {
        c |= SELECT;
    }
    if starts(&[
        "v_min",
        "v_max",
        "s_min_",
        "s_max_",
        "v_pk_min_",
        "v_pk_max_",
    ]) {
        c |= MIN_MAX;
    }
    if starts(&["v_min_u", "v_min3_u", "s_min_u", "v_pk_min_u"]) {
        c |= UNSIGNED_MIN;
    }
    if starts(&["v_readfirstlane_", "v_readlane_"]) {
        c |= LANE_READ;
    }
    if m.contains("atomic") {
        c |= ATOMIC;
    } else if starts(&["s_load_", "s_buffer_load_"]) {
        c |= SCALAR_LOAD;
    } else if memory && m.contains("_load_") {
        c |= BUFFER_LOAD;
    } else if m.contains("_store") && !scratch {
        c |= STORE;
    }
    if m.starts_with("image_") && !m.contains("atomic") && !m.contains("_store") {
        c |= IMAGE;
    }
    if m.starts_with("ds_") {
        c |= LDS;
        if m.starts_with("ds_write") {
            c |= STORE;
        }
    }
    if scratch {
        c |= SCRATCH;
    }
    if starts(&["s_branch", "s_cbranch_", "s_call_", "s_setpc_"]) {
        c |= BRANCH;
    }
    if m.starts_with("s_waitcnt") {
        c |= WAITCNT;
    }
    if m.contains("_legacy_") {
        c |= LEGACY;
    }
    if m.contains("f16") {
        c |= F16;
    }
    c
}

/// Instructions, all and by class.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub instructions: u64,
    pub by_class: [u64; CLASSES.len()],
}

impl Counts {
    pub fn add(&mut self, mnemonic: &str) {
        self.instructions += 1;
        let classes = classes(mnemonic);
        for (i, n) in self.by_class.iter_mut().enumerate() {
            *n += u64::from(classes >> i & 1);
        }
    }

    pub fn classes_json(&self) -> Json {
        Json::obj(
            CLASSES
                .iter()
                .zip(self.by_class)
                .map(|(name, n)| (*name, Json::from(n))),
        )
    }
}

/// The VGPRs and SGPRs `operands` reaches: the highest `v<n>` and `s<n>`
/// it names, alone or as the end of a range (`v[4:7]`), plus one each.
pub fn registers(operands: &str) -> (u32, u32) {
    let bytes = operands.as_bytes();
    let (mut vgprs, mut sgprs) = (0, 0);
    for (at, &b) in bytes.iter().enumerate() {
        let named = at > 0 && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_');
        if named || (b != b'v' && b != b's') {
            continue;
        }
        let rest = &operands[at + 1..];
        let range = rest
            .strip_prefix('[')
            .and_then(|r| r.split_once(']'))
            .map(|(r, _)| r);
        let last = match range {
            Some(range) => range
                .rsplit(':')
                .next()
                .and_then(|n| n.trim().parse::<u32>().ok()),
            None => {
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                rest[..digits].parse().ok()
            }
        };
        let Some(last) = last else { continue };
        let count = if b == b'v' { &mut vgprs } else { &mut sgprs };
        *count = (*count).max(last + 1);
    }
    (vgprs, sgprs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(mnemonic: &str) -> Vec<&'static str> {
        let bits = classes(mnemonic);
        CLASSES
            .iter()
            .enumerate()
            .filter(|(i, _)| bits >> i & 1 != 0)
            .map(|(_, n)| *n)
            .collect()
    }

    #[test]
    fn mnemonics_fall_into_their_classes() {
        for (mnemonic, expected) in [
            ("s_mov_b32", &["scalar"][..]),
            ("v_add_f32", &["vector"]),
            ("v_cmp_lt_f32", &["vector", "compare"]),
            ("v_cmpx_eq_u32", &["vector", "compare"]),
            ("s_cmp_eq_u32", &["scalar", "compare"]),
            ("s_cmpk_lg_u32", &["scalar", "compare"]),
            ("v_cndmask_b32", &["vector", "select"]),
            ("s_cselect_b32", &["scalar", "select"]),
            ("v_min_u32", &["vector", "min_max", "unsigned_min"]),
            ("v_min3_u32", &["vector", "min_max", "unsigned_min"]),
            ("s_min_u32", &["scalar", "min_max", "unsigned_min"]),
            ("v_max_f32", &["vector", "min_max"]),
            ("v_min_f16", &["vector", "min_max", "f16"]),
            ("v_readfirstlane_b32", &["vector", "lane_read"]),
            ("v_readlane_b32", &["vector", "lane_read"]),
            ("s_load_dwordx4", &["scalar", "scalar_load"]),
            ("s_buffer_load_dword", &["scalar", "scalar_load"]),
            ("buffer_load_dword", &["buffer_load"]),
            ("tbuffer_load_format_xyzw", &["buffer_load"]),
            ("global_load_dword", &["buffer_load"]),
            ("image_sample_lz", &["image"]),
            ("image_load", &["image"]),
            ("image_store", &["store"]),
            ("buffer_store_dword", &["store"]),
            ("buffer_atomic_add", &["atomic"]),
            ("ds_read_b32", &["lds"]),
            ("ds_write_b32", &["lds", "store"]),
            ("scratch_load_dword", &["scratch"]),
            ("scratch_store_dword", &["scratch"]),
            ("s_scratch_load_dword", &["scalar", "scratch"]),
            ("s_branch", &["scalar", "branch"]),
            ("s_cbranch_execz", &["scalar", "branch"]),
            ("s_waitcnt", &["scalar", "waitcnt"]),
            ("s_waitcnt_vscnt", &["scalar", "waitcnt"]),
            ("v_mul_legacy_f32", &["vector", "legacy"]),
            ("v_mac_legacy_f32", &["vector", "legacy"]),
            ("v_fma_f16", &["vector", "f16"]),
            ("v_cvt_f32_f16", &["vector", "f16"]),
            ("exp", &[]),
        ] {
            assert_eq!(names(mnemonic), expected, "{mnemonic}");
        }
    }

    #[test]
    fn every_class_is_reached_by_a_mnemonic_of_the_console_decoder() {
        // (the decoder's names for a few opcodes, as its table has them)
        let all = [
            "s_endpgm",
            "v_min_u32",
            "v_cmp_gt_u32",
            "v_cndmask_b32",
            "v_readlane_b32",
            "s_load_dword",
            "buffer_load_dword",
            "image_gather4",
            "ds_read2_b32",
            "scratch_load_dword",
            "flat_store_dword",
            "s_cbranch_scc0",
            "s_waitcnt",
            "v_mad_legacy_f32",
            "v_add_f16",
            "image_atomic_add",
        ];
        let reached = all.iter().fold(0, |bits, m| bits | classes(m));
        assert_eq!(reached, (1 << CLASSES.len()) - 1);
    }

    #[test]
    fn counts_add_up() {
        let mut counts = Counts::default();
        for m in ["v_min_u32", "v_min_u32", "s_mov_b32", "exp"] {
            counts.add(m);
        }
        assert_eq!(counts.instructions, 4);
        assert_eq!(counts.classes_json().get("unsigned_min").num(), Some(2.0));
        assert_eq!(counts.classes_json().get("scalar").num(), Some(1.0));
    }

    #[test]
    fn mnemonics_are_told_from_other_words() {
        for word in [
            "v_mov_b32",
            "s_endpgm",
            "exp",
            "ds_read_b32",
            "image_sample",
            "tbuffer_load_format_x",
        ] {
            assert!(is_mnemonic(word), "{word}");
        }
        for word in [
            "shader",
            "end",
            "s_",
            "label_0040:",
            "v_add_f32,",
            "BB0_3",
            "S_MOV_B32",
            "7E000280",
            "",
        ] {
            assert!(!is_mnemonic(word), "{word}");
        }
    }

    #[test]
    fn registers_are_counted_to_the_highest_named() {
        assert_eq!(registers("v1, 0.5, v8"), (9, 0));
        assert_eq!(registers("v[4:7], v0, s[8:11], 0x0010 offen"), (8, 12));
        assert_eq!(registers("s[4:11], s[4:5], null"), (0, 12));
        assert_eq!(
            registers("v[0:3], [v2,v0], s[4:11], s[0:3] dmask:0xf dim:SQ_RSRC_IMG_2D"),
            (4, 12)
        );
        assert_eq!(
            registers("exec_lo, vcc_lo, ttmp4, attr0.x, mrt0, src_vccz, label_0040"),
            (0, 0)
        );
        assert_eq!(registers("s105, v255"), (256, 106));
        assert_eq!(registers(""), (0, 0));
    }
}
