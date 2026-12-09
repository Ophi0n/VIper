//! What the driver's compiler made of a workload: an RGA listing (`--isa`, in its
//! `shader main` form up to 2.14 and its `llvm-objdump` form from 2.15) and statistics
//! (`-a`, a CSV read by column name), checked against the workload's expectations.
//! Written after RGA's public sources and AMD's published samples; the fixtures are hand
//! written for RDNA 2, no listing of a real RGA run is among them.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instruction {
    /// Lower case, without the encoding suffix (`_e32`, `_e64`, `_sdwa`, `_dpp`).
    pub mnemonic: String,
    pub operands: String,
    pub address: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub instructions: Vec<Instruction>,
    /// A label and the instruction it stands before.
    labels: Vec<(String, usize)>,
    /// What the listing or the statistics state, by the lab's names: `vgprs`, `sgprs`,
    /// `wave`, `scratch`, `vgpr_spills`, `sgpr_spills`, `lds`, `isa_bytes`.
    pub stated: BTreeMap<&'static str, u64>,
}

const STATED: [(&[&str], &str); 8] = [
    (
        &["vgpr_count", "numusedvgprs", "used_vgprs", "numvgprs"],
        "vgprs",
    ),
    (
        &["sgpr_count", "numusedsgprs", "used_sgprs", "numsgprs"],
        "sgprs",
    ),
    (&["wave_size", "wavefront_size"], "wave"),
    (
        &[
            "scratch_mem",
            "scratchmemusageinbytes",
            "private_segment_fixed_size",
        ],
        "scratch",
    ),
    (&["vgpr_spills", "vgpr_spill_count"], "vgpr_spills"),
    (&["sgpr_spills", "sgpr_spill_count"], "sgpr_spills"),
    (
        &[
            "used_lds_bytes",
            "ldsusagesizeinbytes",
            "group_segment_fixed_size",
        ],
        "lds",
    ),
    (&["isa_size", "codeleninbyte"], "isa_bytes"),
];

fn stated_name(key: &str) -> Option<&'static str> {
    let key = key
        .trim()
        .trim_start_matches(['-', '.'])
        .rsplit('.')
        .next()?
        .to_ascii_lowercase();
    STATED
        .iter()
        .find(|(names, _)| names.contains(&key.as_str()))
        .map(|(_, name)| *name)
}

fn number(text: &str) -> Option<u64> {
    let text = text.trim();
    match text.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn is_hex(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_hexdigit())
}

const FAMILIES: [&str; 11] = [
    "s_", "v_", "buffer_", "tbuffer_", "global_", "scratch_", "flat_", "ds_", "image_", "exp",
    "smem_",
];

fn is_mnemonic(word: &str) -> bool {
    FAMILIES.iter().any(|f| word.starts_with(f))
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `v_add_f32_e32` is `v_add_f32`.
pub fn normalize(mnemonic: &str) -> String {
    let mut m = mnemonic.to_ascii_lowercase();
    while let Some(base) = ["_e32", "_e64", "_sdwa", "_dpp"]
        .iter()
        .find_map(|s| m.strip_suffix(s))
    {
        m = base.to_owned();
    }
    m
}

/// The instruction on a line, if one is: offsets and instruction words before it (the
/// console listing's form) are passed over, the address in the comment after it (RGA's)
/// is kept.
fn instruction(line: &str) -> Option<Instruction> {
    let (code, comment) = line.split_once("//").unwrap_or((line, ""));
    if code.trim_start().starts_with(';') {
        return None;
    }
    let mut rest = code.trim();
    let mut address = None;
    let (mnemonic, operands) = loop {
        let (first, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let bare = first.trim_end_matches(':');
        if !is_hex(bare) || first.is_empty() {
            break (first, after.trim());
        }
        if first.ends_with(':') {
            address = u64::from_str_radix(bare, 16).ok();
        }
        rest = after.trim_start();
    };
    if !is_mnemonic(mnemonic) {
        return None;
    }
    let commented = comment.split_once(':').map(|(a, _)| a.trim());
    let address = address.or_else(|| {
        commented
            .filter(|a| is_hex(a))
            .and_then(|a| u64::from_str_radix(a, 16).ok())
    });
    Some(Instruction {
        mnemonic: normalize(mnemonic),
        operands: operands.to_owned(),
        address,
    })
}

/// `label_0040:`, `BB0_3:`, `_L1:`: a word alone that ends with a colon.
fn label(line: &str) -> Option<&str> {
    let word = line.split("//").next()?.trim().strip_suffix(':')?;
    let ok = !word.is_empty()
        && !is_hex(word)
        && word
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$');
    ok.then_some(word)
}

/// A quantity a line states: `vgpr_count(8)`, `NumVgprs = 8`,
/// `- resourceUsage.numUsedVgprs = 8`, `.vgpr_count: 8`.
fn statement(line: &str) -> Option<(&'static str, u64)> {
    let line = line.trim();
    let (key, value) = if let Some(pair) = line.split_once('=') {
        pair
    } else if let Some((key, value)) = line.split_once('(') {
        (key, value.trim().strip_suffix(')')?)
    } else {
        line.split_once(':')?
    };
    stated_name(key).zip(number(value))
}

fn separator(line: &str) -> char {
    [',', ';', '\t']
        .into_iter()
        .find(|&c| line.contains(c))
        .unwrap_or(',')
}

impl Listing {
    pub fn parse(text: &str) -> Listing {
        let mut listing = Listing::default();
        for line in text.lines() {
            if let Some(instruction) = instruction(line) {
                listing.instructions.push(instruction);
                continue;
            }
            if let Some(name) = label(line) {
                listing
                    .labels
                    .push((name.to_owned(), listing.instructions.len()));
                continue;
            }
            if let Some((name, value)) = statement(line) {
                listing.stated.insert(name, value);
            }
        }
        listing
    }

    /// The statistics RGA writes with `-a`: a header row naming the columns, a row of
    /// values; `N/A` where it has none.
    pub fn add_statistics(&mut self, csv: &str) {
        let mut lines = csv.lines().filter(|l| !l.trim().is_empty());
        while let Some(header) = lines.next() {
            if !header.to_ascii_lowercase().contains("used_vgprs") {
                continue;
            }
            let Some(values) = lines.next() else { return };
            let columns = header.split(separator(header));
            for (column, value) in columns.zip(values.split(separator(values))) {
                if let Some(named) = stated_name(column).zip(number(value)) {
                    self.stated.insert(named.0, named.1);
                }
            }
        }
    }

    pub fn has_statistics(csv: &str) -> bool {
        csv.to_ascii_lowercase().contains("used_vgprs")
    }

    fn target(&self, at: usize) -> Option<usize> {
        let operand = self.instructions[at]
            .operands
            .split([',', ' '])
            .next()?
            .trim();
        let operand = operand.trim_start_matches('<').trim_end_matches('>');
        if let Some(&(_, index)) = self.labels.iter().find(|(name, _)| name == operand) {
            return Some(index);
        }
        let offset = number(operand)?;
        let offset = if offset > 0x7fff {
            offset as i64 - 0x1_0000
        } else {
            offset as i64
        };
        let target = (self.instructions[at].address? as i64 + 4 + 4 * offset) as u64;
        self.instructions
            .iter()
            .position(|i| i.address == Some(target))
    }

    /// Every loop: a branch back to an instruction before it, and what lies between.
    pub fn loops(&self) -> Vec<RangeInclusive<usize>> {
        (0..self.instructions.len())
            .filter(|&at| {
                let m = &self.instructions[at].mnemonic;
                m == "s_branch" || m.starts_with("s_cbranch_")
            })
            .filter_map(|at| self.target(at).filter(|&t| t <= at).map(|t| t..=at))
            .collect()
    }

    /// The loop with the most vector ALU instructions; the shortest of equals.
    pub fn hot_loop(&self) -> Option<RangeInclusive<usize>> {
        let valu = |r: &RangeInclusive<usize>| {
            self.instructions[r.clone()]
                .iter()
                .filter(|i| i.mnemonic.starts_with("v_"))
                .count()
        };
        self.loops().into_iter().max_by(|a, b| {
            valu(a)
                .cmp(&valu(b))
                .then((b.end() - b.start()).cmp(&(a.end() - a.start())))
        })
    }

    pub fn count(&self, opcodes: &[String], range: Option<RangeInclusive<usize>>) -> u32 {
        let range = range.unwrap_or(0..=self.instructions.len().saturating_sub(1));
        let Some(instructions) = self.instructions.get(range) else {
            return 0;
        };
        instructions
            .iter()
            .filter(|i| opcodes.iter().any(|o| matches(o, &i.mnemonic)))
            .count() as u32
    }

    pub fn ends(&self) -> bool {
        self.instructions.iter().any(|i| i.mnemonic == "s_endpgm")
    }
}

/// An opcode pattern: a mnemonic, or a prefix ending in `*`.
fn matches(pattern: &str, mnemonic: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => mnemonic.starts_with(prefix),
        None => pattern == mnemonic,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Eq,
    AtLeast,
}

impl Cmp {
    fn holds(self, got: u64, value: u64) -> bool {
        match self {
            Cmp::Eq => got == value,
            Cmp::AtLeast => got >= value,
        }
    }

    fn sign(self) -> &'static str {
        match self {
            Cmp::Eq => "==",
            Cmp::AtLeast => ">=",
        }
    }
}

/// What a workload expects of its machine code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rule {
    /// The number of instructions with any of these opcodes, in the hot loop or anywhere.
    Count {
        opcodes: Vec<String>,
        in_loop: bool,
        cmp: Cmp,
        value: u64,
    },
    /// A quantity the listing or the statistics state.
    Stat {
        name: &'static str,
        cmp: Cmp,
        value: u64,
    },
}

impl Rule {
    pub fn in_loop(opcodes: &[&str], at_least: u64) -> Rule {
        Rule::Count {
            opcodes: opcodes.iter().map(|o| (*o).to_owned()).collect(),
            in_loop: true,
            cmp: Cmp::AtLeast,
            value: at_least,
        }
    }

    pub fn anywhere(opcodes: &[&str], cmp: Cmp, value: u64) -> Rule {
        Rule::Count {
            opcodes: opcodes.iter().map(|o| (*o).to_owned()).collect(),
            in_loop: false,
            cmp,
            value,
        }
    }

    pub fn stat(name: &'static str, cmp: Cmp, value: u64) -> Rule {
        Rule::Stat { name, cmp, value }
    }

    pub fn describe(&self) -> String {
        match self {
            Rule::Count {
                opcodes,
                in_loop,
                cmp,
                value,
            } => format!(
                "{}count({}) {} {value}",
                if *in_loop { "loop " } else { "" },
                opcodes.join("|"),
                cmp.sign()
            ),
            Rule::Stat { name, cmp, value } => format!("{name} {} {value}", cmp.sign()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail(String),
    /// The rule could not be judged: no loop found, a quantity not stated.
    Unknown(String),
}

pub fn check(listing: &Listing, rule: &Rule) -> Verdict {
    match rule {
        Rule::Count {
            opcodes,
            in_loop,
            cmp,
            value,
        } => {
            let range = match (in_loop, listing.hot_loop()) {
                (false, _) => None,
                (true, Some(range)) => Some(range),
                (true, None) => {
                    return Verdict::Unknown(format!("{}: no loop found", rule.describe()));
                }
            };
            let got = u64::from(listing.count(opcodes, range));
            if cmp.holds(got, *value) {
                return Verdict::Pass;
            }
            Verdict::Fail(format!("{}: {got} found", rule.describe()))
        }
        Rule::Stat { name, cmp, value } => match listing.stated.get(name) {
            None => Verdict::Unknown(format!("{}: not stated", rule.describe())),
            Some(&got) if cmp.holds(got, *value) => Verdict::Pass,
            Some(&got) => Verdict::Fail(format!("{}: {got} stated", rule.describe())),
        },
    }
}

/// The verdict of every rule together: the first failure, else the first rule that
/// could not be judged, else a pass.
pub fn judge(listing: &Listing, rules: &[Rule]) -> Verdict {
    let verdicts: Vec<Verdict> = rules.iter().map(|r| check(listing, r)).collect();
    let first = |unknown: bool| {
        verdicts.iter().find(|v| match v {
            Verdict::Fail(_) => !unknown,
            Verdict::Unknown(_) => unknown,
            Verdict::Pass => false,
        })
    };
    first(false)
        .or_else(|| first(true))
        .cloned()
        .unwrap_or(Verdict::Pass)
}

/// Waves a SIMD32 of RDNA 2 holds at `vgprs` VGPRs a lane: 1,024 VGPRs a SIMD in blocks
/// of 16 for wave32 (a wave64 takes twice as many, in blocks of 8), at most 16 waves
/// (`recherche-gpu.md` 10.6).
pub fn waves_per_simd(vgprs: u64, wave: u64) -> u64 {
    let vgprs = vgprs.max(1);
    let waves = if wave == 64 {
        512 / vgprs.next_multiple_of(8)
    } else {
        1024 / vgprs.next_multiple_of(16)
    };
    waves.min(16)
}

/// What a listing says of a kernel, as a record's numbers: every stated quantity, the
/// occupancy its VGPRs allow, its length, and in its hot loop the instructions, the
/// vector ALU ones and each of `observe`.
pub fn counters(listing: &Listing, observe: &[&str]) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = listing
        .stated
        .iter()
        .map(|(k, v)| (format!("isa.{k}"), *v as f64))
        .collect();
    if let Some(&vgprs) = listing.stated.get("vgprs") {
        let wave = listing.stated.get("wave").copied().unwrap_or(32);
        out.push((
            "isa.waves_per_simd".to_owned(),
            waves_per_simd(vgprs, wave) as f64,
        ));
    }
    out.push((
        "isa.instructions".to_owned(),
        listing.instructions.len() as f64,
    ));
    let Some(range) = listing.hot_loop() else {
        return out;
    };
    let count = |ops: &[&str]| {
        let ops: Vec<String> = ops.iter().map(|o| (*o).to_owned()).collect();
        f64::from(listing.count(&ops, Some(range.clone())))
    };
    out.push((
        "isa.loop.instructions".to_owned(),
        (range.end() - range.start() + 1) as f64,
    ));
    out.push(("isa.loop.valu".to_owned(), count(&["v_*"])));
    out.extend(
        observe
            .iter()
            .map(|o| (format!("isa.loop.{o}"), count(&[o]))),
    );
    out
}

/// How many of each of `observe` the whole listing holds, as a record's numbers.
pub fn totals(listing: &Listing, observe: &[&str]) -> Vec<(String, f64)> {
    let count = |o: &str| f64::from(listing.count(&[o.to_owned()], None));
    observe
        .iter()
        .map(|o| (format!("isa.all.{o}"), count(o)))
        .collect()
}

#[cfg(test)]
pub mod fixtures {
    /// A hand-written listing in RGA's `shader main` form (up to 2.14), of a loop of
    /// two independent fused multiply-add chains unrolled twice, as L2 asks for.
    pub const SHADER_MAIN: &str = "\
; -------- Disassembly --------------------
shader main
  asic(GFX10_3)
  type(CS)
  sgpr_count(16)
  vgpr_count(12)
  wave_size(32)
  s_load_dwordx2  s[0:1], s[2:3], 0x0                    // 000000000000: F4040001 FA000000
  s_buffer_load_dword  s4, s[0:3], 0x0                   // 000000000008: F4200100 FA000000
  buffer_load_dword  v1, v0, s[8:11], 0 offen            // 000000000010: E0301000 80020100
  s_waitcnt     vmcnt(0) lgkmcnt(0)                      // 000000000018: BF8C0070
  s_cmp_eq_u32  s4, 0                                     // 00000000001C: BF068004
  s_cbranch_scc1  label_0040                              // 000000000020: BF850007
label_0024:
  v_fmac_f32    v2, s5, v1                                // 000000000024: 56040205
  v_fmac_f32    v3, s5, v1                                // 000000000028: 56060205
  v_fma_f32     v2, v2, s5, v4                            // 00000000002C: D54B0002 04100B02
  v_fmac_f32    v3, s5, v4                                // 000000000034: 56060805
  s_add_i32     s4, s4, -1                                // 000000000038: 8104C104
  s_cbranch_scc0  label_0024                              // 00000000003C: BF84FFF9
label_0040:
  v_xor_b32_e32 v1, v2, v3                                // 000000000040: 3A020702
  buffer_store_dword  v1, v0, s[12:15], 0 offen           // 000000000044: E0701000 80030100
  s_endpgm                                                // 00000000004C: BF810000
end
";

    /// The same kind of program in the `llvm-objdump` form of RGA 2.15, branches by
    /// numeric offset, with a scalar pointer chase in its loop.
    pub const OBJDUMP: &str = "\
AMD Kernel Code for \"main\"

Disassembly for \"main\":

@kernel main:
\ts_mov_b32 s4, 0                                      // 000000001100: BE840380
\ts_buffer_load_dword s5, s[0:3], 0x0                  // 000000001104: F4200140 FA000000
\ts_buffer_load_dword s6, s[8:11], s5                  // 00000000110C: F4200184 0A000000
\ts_waitcnt lgkmcnt(0)                                 // 000000001114: BF8CC07F
\ts_buffer_load_dword s6, s[8:11], s6                  // 000000001118: F4200184 0C000000
\ts_waitcnt lgkmcnt(0)                                 // 000000001120: BF8CC07F
\ts_add_u32 s4, s4, 1                                   // 000000001124: 80048104
\ts_cmp_lt_u32 s4, s7                                   // 000000001128: BF0A0704
\ts_cbranch_scc1 65527                                  // 00000000112C: BF85FFF7
\tv_mov_b32_e32 v0, s6                                  // 000000001130: 7E000206
\tglobal_store_dword v1, v0, s[12:13]                   // 000000001134: DC708000 000C0001
\ts_endpgm                                              // 00000000113C: BF810000

.vgpr_count:     2
.sgpr_count:     14
.private_segment_fixed_size: 0
.wavefront_size: 64
";

    /// RGA's statistics CSV (`kc_utils.cpp`'s columns, in order).
    pub const STATS: &str = "\
DEVICE,SCRATCH_MEM,THREADS_PER_WORKGROUP,WAVEFRONT_SIZE,AVAILABLE_LDS_BYTES,USED_LDS_BYTES,AVAILABLE_SGPRs,USED_SGPRs,SGPR_SPILLS,AVAILABLE_VGPRs,USED_VGPRs,VGPR_SPILLS,CL_WORKGROUP_X_DIMENSION,CL_WORKGROUP_Y_DIMENSION,CL_WORKGROUP_Z_DIMENSION,ISA_SIZE
gfx1031,0,256,32,65536,0,106,16,N/A,256,12,0,256,1,1,80
";
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;

    #[test]
    fn a_shader_main_listing_is_read_with_its_loop() {
        let l = Listing::parse(SHADER_MAIN);
        assert_eq!(l.instructions.len(), 15);
        assert_eq!(l.instructions[12].mnemonic, "v_xor_b32");
        assert_eq!(l.instructions[1].address, Some(8));
        assert_eq!(
            (
                l.stated.get("vgprs"),
                l.stated.get("sgprs"),
                l.stated.get("wave")
            ),
            (Some(&12), Some(&16), Some(&32))
        );
        assert_eq!(l.loops(), vec![6..=11]);
        assert_eq!(l.hot_loop(), Some(6..=11));
        let fma = ["v_fma_f32".to_owned(), "v_fmac_f32".to_owned()];
        assert_eq!(l.count(&fma, l.hot_loop()), 4);
        assert_eq!(l.count(&["v_*".to_owned()], None), 5);
        assert!(l.ends());
    }

    #[test]
    fn an_objdump_listing_is_read_with_numeric_branches() {
        let l = Listing::parse(OBJDUMP);
        assert_eq!(l.instructions.len(), 12);
        assert_eq!(l.instructions[9].mnemonic, "v_mov_b32");
        assert_eq!(l.loops(), vec![2..=8]);
        let loads = ["s_buffer_load_dword".to_owned()];
        assert_eq!(l.count(&loads, l.hot_loop()), 2);
        assert_eq!(l.count(&["s_waitcnt".to_owned()], l.hot_loop()), 2);
        assert_eq!(
            (
                l.stated.get("vgprs"),
                l.stated.get("scratch"),
                l.stated.get("wave")
            ),
            (Some(&2), Some(&0), Some(&64))
        );
    }

    #[test]
    fn statistics_are_read_by_column_name() {
        let mut l = Listing::parse(SHADER_MAIN);
        l.stated.clear();
        l.add_statistics(STATS);
        assert_eq!(l.stated.get("vgprs"), Some(&12));
        assert_eq!(l.stated.get("scratch"), Some(&0));
        assert_eq!(l.stated.get("wave"), Some(&32));
        assert_eq!(l.stated.get("sgpr_spills"), None);
        assert_eq!(l.stated.get("isa_bytes"), Some(&80));
        let mut reordered = Listing::default();
        reordered.add_statistics("USED_VGPRs;DEVICE;SCRATCH_MEM\n40;gfx1031;512\n");
        assert_eq!(
            (
                reordered.stated.get("vgprs"),
                reordered.stated.get("scratch")
            ),
            (Some(&40), Some(&512))
        );
        assert!(Listing::has_statistics(STATS) && !Listing::has_statistics("Error: no"));
    }

    #[test]
    fn expectations_pass_fail_or_cannot_be_judged() {
        let mut l = Listing::parse(SHADER_MAIN);
        l.add_statistics(STATS);
        let fma = ["v_fma_f32", "v_fmac_f32"];
        assert_eq!(check(&l, &Rule::in_loop(&fma, 4)), Verdict::Pass);
        assert_eq!(
            check(&l, &Rule::in_loop(&fma, 5)),
            Verdict::Fail("loop count(v_fma_f32|v_fmac_f32) >= 5: 4 found".to_owned())
        );
        assert_eq!(check(&l, &Rule::stat("scratch", Cmp::Eq, 0)), Verdict::Pass);
        assert_eq!(
            check(&l, &Rule::stat("wave", Cmp::Eq, 64)),
            Verdict::Fail("wave == 64: 32 stated".to_owned())
        );
        assert!(matches!(
            check(&l, &Rule::stat("lds", Cmp::Eq, 0)),
            Verdict::Pass
        ));
        assert!(matches!(
            check(&l, &Rule::stat("sgpr_spills", Cmp::Eq, 0)),
            Verdict::Unknown(_)
        ));
        assert_eq!(
            check(&l, &Rule::anywhere(&["scratch_*"], Cmp::Eq, 0)),
            Verdict::Pass
        );
        let straight = Listing::parse("  v_add_f32 v0, v1, v2\n  s_endpgm\n");
        assert!(matches!(
            check(&straight, &Rule::in_loop(&["v_add_f32"], 1)),
            Verdict::Unknown(_)
        ));
        let rules = [
            Rule::in_loop(&fma, 4),
            Rule::stat("sgpr_spills", Cmp::Eq, 0),
            Rule::in_loop(&["v_rcp_f32"], 1),
        ];
        assert!(matches!(judge(&l, &rules), Verdict::Fail(why) if why.contains("v_rcp_f32")));
        assert!(matches!(judge(&l, &rules[..2]), Verdict::Unknown(_)));
        assert_eq!(judge(&l, &rules[..1]), Verdict::Pass);
    }

    #[test]
    fn text_without_code_is_no_listing() {
        let l = Listing::parse("Error: failed to generate ISA disassembly for main\nend\n");
        assert!(l.instructions.is_empty() && !l.ends());
        assert_eq!(normalize("V_ADD_F32_E64"), "v_add_f32");
        assert_eq!(normalize("v_mov_b32_dpp"), "v_mov_b32");
    }

    #[test]
    fn a_listing_becomes_counters() {
        let mut l = Listing::parse(SHADER_MAIN);
        l.add_statistics(STATS);
        let c: BTreeMap<String, f64> = counters(&l, &["v_fmac_f32", "v_rcp_f32"])
            .into_iter()
            .collect();
        assert_eq!(c.get("isa.vgprs"), Some(&12.0));
        assert_eq!(c.get("isa.waves_per_simd"), Some(&16.0));
        assert_eq!(c.get("isa.instructions"), Some(&15.0));
        assert_eq!(c.get("isa.loop.instructions"), Some(&6.0));
        assert_eq!(c.get("isa.loop.valu"), Some(&4.0));
        assert_eq!(c.get("isa.loop.v_fmac_f32"), Some(&3.0));
        assert_eq!(c.get("isa.loop.v_rcp_f32"), Some(&0.0));
        let all: BTreeMap<String, f64> = totals(&l, &["v_fmac_f32", "v_xor_b32"])
            .into_iter()
            .collect();
        assert_eq!(
            (all.get("isa.all.v_fmac_f32"), all.get("isa.all.v_xor_b32")),
            (Some(&3.0), Some(&1.0))
        );
        let straight = counters(&Listing::parse("  s_endpgm\n"), &["v_add_f32"]);
        assert_eq!(straight, vec![("isa.instructions".to_owned(), 1.0)]);
    }

    #[test]
    fn occupancy_follows_the_vgprs() {
        for (vgprs, wave32, wave64) in [
            (24, 16, 16),
            (32, 16, 16),
            (64, 16, 8),
            (96, 10, 5),
            (128, 8, 4),
            (256, 4, 2),
        ] {
            assert_eq!(waves_per_simd(vgprs, 32), wave32, "{vgprs}");
            assert_eq!(waves_per_simd(vgprs, 64), wave64, "{vgprs}");
        }
    }
}
