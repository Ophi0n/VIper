//! Statistics of a machine-code listing as text: what `larp shader-info
//! --disasm` prints for a console program, and what Radeon GPU Analyzer
//! writes for a host one (`--isa`, and its statistics file beside it).
//!
//! The reading of RGA's files follows its public sources and the samples
//! AMD published (the `shader main` listing up to 2.14, the `llvm-objdump`
//! listing from 2.15 on, the statistics as `name = value` lines or as CSV).
//! NOT TESTED AGAINST REAL RGA OUTPUT: no RGA runs where this was written,
//! and no sample for an RDNA 2 target was found. The tests feed it text
//! written after those sources.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::classify::{self, Counts};
use crate::json::Json;

/// What one program's listing holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listing {
    pub counts: Counts,
    /// The registers the operands reach ([`classify::registers`]).
    pub vgprs_seen: u32,
    pub sgprs_seen: u32,
    /// Four bytes for each instruction word the listing shows.
    pub code_bytes: u64,
    /// What the text states of the program, by [`STATED`]'s names.
    pub stated: BTreeMap<&'static str, u64>,
}

/// The names a tool gives a quantity (lower case), and the lab's name.
const STATED: [(&[&str], &str); 9] = [
    (
        &["vgpr_count", "numusedvgprs", "used_vgprs", "numvgprs"],
        "vgprs",
    ),
    (
        &["sgpr_count", "numusedsgprs", "used_sgprs", "numsgprs"],
        "sgprs",
    ),
    (&["wave_size", "wavefront_size"], "wave"),
    (&["scratchmemusageinbytes", "scratch_mem"], "scratch_bytes"),
    (&["numavailablevgprs", "available_vgprs"], "vgprs_available"),
    (&["numavailablesgprs", "available_sgprs"], "sgprs_available"),
    (&["vgpr_spills"], "vgpr_spills"),
    (&["sgpr_spills"], "sgpr_spills"),
    (&["isa_size", "codeleninbyte"], "isa_bytes"),
];

fn stated_name(key: &str) -> Option<&'static str> {
    let key = key.trim().to_ascii_lowercase();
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

/// The instruction on a line: its mnemonic, its operands and how many
/// instruction words the line shows (before the mnemonic in the console
/// listing, in the comment after it in RGA's).
fn instruction(line: &str) -> Option<(&str, &str, u64)> {
    if line.trim_start().starts_with(';') {
        return None;
    }
    let (code, comment) = line.split_once("//").unwrap_or((line, ""));
    let word = |w: &&str| w.len() == 8 && is_hex(w);
    let mut rest = code.trim();
    let mut words = 0;
    let (mnemonic, operands) = loop {
        let (first, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        // An offset (`000010:`) or a word of the instruction.
        if !is_hex(first.trim_end_matches(':')) {
            break (first, after.trim());
        }
        words += u64::from(word(&first));
        rest = after.trim_start();
    };
    if !classify::is_mnemonic(mnemonic) {
        return None;
    }
    let shown = comment.rsplit(':').next().unwrap_or("");
    words += shown.split_whitespace().filter(word).count() as u64;
    Some((mnemonic, operands, words))
}

/// A quantity a line states: `vgpr_count(8)`, `NumVgprs = 8`,
/// `- resourceUsage.numUsedVgprs = 8`.
fn statement(line: &str) -> Option<(&'static str, u64)> {
    let line = line.trim().trim_start_matches('-');
    let (key, value) = match line.split_once('=') {
        Some(pair) => pair,
        None => {
            let (key, value) = line.split_once('(')?;
            (key, value.trim().strip_suffix(')')?)
        }
    };
    let key = key.trim().rsplit('.').next()?;
    stated_name(key).zip(number(value))
}

impl Listing {
    pub fn add(&mut self, mnemonic: &str, operands: &str) {
        self.counts.add(mnemonic);
        let (vgprs, sgprs) = classify::registers(operands);
        self.vgprs_seen = self.vgprs_seen.max(vgprs);
        self.sgprs_seen = self.sgprs_seen.max(sgprs);
    }

    /// The listing in `text`: every line with an instruction, every
    /// quantity stated, and the rest passed over.
    pub fn parse(text: &str) -> Listing {
        let mut listing = Listing::default();
        // The columns of a statistics table whose values are on the next line.
        let mut columns: Option<Vec<&str>> = None;
        for line in text.lines() {
            if let Some(columns) = columns.take() {
                let values = line.split(separator(line));
                for (column, value) in columns.into_iter().zip(values) {
                    if let Some(named) = stated_name(column).zip(number(value)) {
                        listing.stated.insert(named.0, named.1);
                    }
                }
                continue;
            }
            if let Some((mnemonic, operands, words)) = instruction(line) {
                listing.add(mnemonic, operands);
                listing.code_bytes += 4 * words;
                continue;
            }
            if line.to_ascii_lowercase().contains("used_vgprs") {
                columns = Some(line.split(separator(line)).collect());
                continue;
            }
            if let Some((name, value)) = statement(line) {
                listing.stated.insert(name, value);
            }
        }
        listing
    }

    /// The program's VGPRs: as stated, else as its operands reach.
    pub fn vgprs(&self) -> u64 {
        self.stated
            .get("vgprs")
            .copied()
            .unwrap_or(self.vgprs_seen.into())
    }

    pub fn sgprs(&self) -> u64 {
        self.stated
            .get("sgprs")
            .copied()
            .unwrap_or(self.sgprs_seen.into())
    }

    pub fn json(&self) -> Json {
        let mut fields: BTreeMap<String, Json> = self
            .stated
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Json::from(*v)))
            .collect();
        fields.extend([
            (
                "instructions".to_owned(),
                Json::from(self.counts.instructions),
            ),
            ("classes".to_owned(), self.counts.classes_json()),
            ("vgprs".to_owned(), Json::from(self.vgprs())),
            ("sgprs".to_owned(), Json::from(self.sgprs())),
            ("vgprs_seen".to_owned(), Json::from(self.vgprs_seen)),
            ("sgprs_seen".to_owned(), Json::from(self.sgprs_seen)),
            ("code_bytes".to_owned(), Json::from(self.code_bytes)),
        ]);
        Json::Obj(fields)
    }
}

/// What separates the columns of a statistics table (RGA's
/// `--csv-separator`; a comma unless told otherwise).
fn separator(line: &str) -> char {
    [',', ';', '\t']
        .into_iter()
        .find(|&c| line.contains(c))
        .unwrap_or(',')
}

/// The program a file is of: `<hash>.<stage>` where its name or its folder's
/// starts so (the dumps' names), else its name without the extension.
pub fn program_key(path: &Path) -> String {
    let stem = |p: &Path| {
        p.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let dump = |name: String| {
        let mut parts = name.split('.');
        let (hash, stage) = (parts.next()?, parts.next()?);
        (hash.len() == 16 && is_hex(hash)).then(|| format!("{hash}.{stage}"))
    };
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    name(path)
        .and_then(dump)
        .or_else(|| path.parent().and_then(name).and_then(dump))
        .unwrap_or_else(|| stem(path))
}

/// `viper-lab isa`: the statistics of each file, and `isa.json` in `out`.
pub fn run(files: &[PathBuf], out: Option<&Path>) -> Result<()> {
    let mut programs = BTreeMap::new();
    println!(
        "{:<28} {:>8} {:>8} {:>8} {:>6} {:>6} {:>8}",
        "program", "instr", "vector", "scalar", "VGPR", "SGPR", "scratch"
    );
    for file in files {
        let text =
            std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        let listing = Listing::parse(&text);
        let class = |name: &str| listing.counts.classes_json().get(name).num().unwrap_or(0.0);
        println!(
            "{:<28} {:>8} {:>8} {:>8} {:>6} {:>6} {:>8}",
            program_key(file),
            listing.counts.instructions,
            class("vector"),
            class("scalar"),
            listing.vgprs(),
            listing.sgprs(),
            listing
                .stated
                .get("scratch_bytes")
                .map_or("-".to_owned(), u64::to_string),
        );
        programs.insert(program_key(file), listing.json());
    }
    let Some(out) = out else { return Ok(()) };
    write(out, programs, None)
}

/// Writes `isa.json` in `dir`: the host listings by program, and the
/// compiler that made them where the lab ran it (`rga.rs`).
pub fn write(dir: &Path, programs: BTreeMap<String, Json>, compiler: Option<Json>) -> Result<()> {
    let doc = Json::obj(
        [
            ("kind", Json::from("isa")),
            ("programs", Json::Obj(programs)),
        ]
        .into_iter()
        .chain(compiler.map(|c| ("compiler", c))),
    );
    std::fs::create_dir_all(dir)?;
    let path = dir.join("isa.json");
    std::fs::write(&path, doc.write()).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `larp shader-info --disasm` prints a console program
    /// (`apps/larp/src/shader.rs`, `format_instruction`).
    const CONSOLE: &str = "\
dump/0123456789abcdef.compute.cdxil@0x0: Compute sm6.6 bitcode 16 B, xdat true, xbop true, native Cs 40 B
    code 40 B, FNV-1a 0x0123456789abcdef
    RootParam { root: Constants, table_offset_dwords: 0, sgprs: 4, base_register: 0, user_data: 0, slot: 0 }
    000000: BE950305                                     s_mov_b32 s21, s5
    000004: F4080202 FA000000                            s_load_dwordx4 s[8:11], s[4:5], 0x0
    00000c: 7E020280                                     v_mov_b32 v1, 0
    000010: 36040083                                     v_and_b32 v2, 3, v0
    000014: 7C840480                                     v_cmp_eq_u32 vcc_lo, 0, v2
    000018: BF880001                                     s_cbranch_execz label_000020
    00001c: E0701000 80020405                            buffer_store_dword v4, v5, s[8:11], 0 offen
    000024: BF810000                                     s_endpgm
containers found       1 (in 1 files)
";

    /// After the listing AMD published for RGA 2.9.1 in DX12 mode
    /// (gpuopen.com, \"RGA 2.9.1: single D3D12 shader compilation\"), with a
    /// branch and a label as RGA's own parser expects them.
    const RGA_SC: &str = "\
; D3D12 Shader Hash 0x30d77570b6e44f6c49553fb9ca32e72d
; -------- Disassembly --------------------
shader main
  asic(GFX10_3)
  type(CS)
  sgpr_count(14)
  vgpr_count(8)
  wave_size(64)
                                                            // s_ps_state in s0
  s_version     UC_VERSION_GFX10 | UC_VERSION_W64_BIT   // 000000000000: B0802004
  s_mov_b32     m0, s4                                  // 000000000008: BEFD0004
  s_load_dwordx8  s[4:11], s[4:5], null                 // 000000000030: F40C0102 F8000000
  v_readfirstlane_b32  s0, v3                           // 000000000038: 7E000503
  s_cbranch_scc0  label_0040                            // 00000000003C: BF840001
label_0040:
  image_sample  v[0:3], [v2,v0], s[4:11], s[0:3] dmask:0xf dim:SQ_RSRC_IMG_2D // 00000000006C: F06C0F05 00010002 00000000
  v_min_u32     v9, v1, v2                              // 000000000078: 26120501
  s_endpgm                                              // 000000000090: BFB00000
end
";

    #[test]
    fn the_console_listing_is_read() {
        let l = Listing::parse(CONSOLE);
        assert_eq!(l.counts.instructions, 8);
        assert_eq!(l.code_bytes, 40);
        assert_eq!((l.vgprs_seen, l.sgprs_seen), (6, 22));
        let classes = l.counts.classes_json();
        let class = |name: &str| classes.get(name).num().unwrap();
        assert_eq!(class("scalar"), 4.0);
        assert_eq!(class("vector"), 3.0);
        assert_eq!(class("scalar_load"), 1.0);
        assert_eq!(class("store"), 1.0);
        assert_eq!(class("compare"), 1.0);
        assert_eq!(class("branch"), 1.0);
        assert!(l.stated.is_empty());
    }

    #[test]
    fn a_listing_in_rgas_shader_main_form_is_read() {
        let l = Listing::parse(RGA_SC);
        assert_eq!(l.counts.instructions, 8);
        assert_eq!(l.code_bytes, 4 * 11);
        assert_eq!(l.stated.get("vgprs"), Some(&8));
        assert_eq!(l.stated.get("sgprs"), Some(&14));
        assert_eq!(l.stated.get("wave"), Some(&64));
        assert_eq!((l.vgprs_seen, l.sgprs_seen), (10, 12));
        assert_eq!((l.vgprs(), l.sgprs()), (8, 14));
        let classes = l.counts.classes_json();
        assert_eq!(classes.get("lane_read").num(), Some(1.0));
        assert_eq!(classes.get("unsigned_min").num(), Some(1.0));
        assert_eq!(classes.get("image").num(), Some(1.0));
    }

    /// After the line shape RGA's sources give for 2.15 on
    /// (`llvm-objdump --symbolize-operands`, labels rewritten).
    #[test]
    fn a_listing_in_llvm_objdump_form_is_read() {
        let text = "AMD Kernel Code for \"main\"\n\nDisassembly for \"main\":\n\n@kernel main:\n\
                    \ts_mov_b32 s0, s3                      // 000000001100: BE800303\n\
                    L0:\n\
                    \tv_cndmask_b32 v4, v1, v2, vcc_lo       // 000000001104: 02080501\n\
                    \ts_cbranch_scc1 BB0_3                   // 000000001110: BF85001C\n";
        let l = Listing::parse(text);
        assert_eq!(l.counts.instructions, 3);
        assert_eq!(l.code_bytes, 12);
        assert_eq!((l.vgprs_seen, l.sgprs_seen), (5, 4));
        assert_eq!(l.counts.classes_json().get("select").num(), Some(1.0));
    }

    /// The statistics as RGA's DX12 backend writes them up to 2.14
    /// (`rg_dx12_frontend.cpp`), after the listing they are of.
    #[test]
    fn statistics_as_named_values_are_read() {
        let text = format!(
            "{RGA_SC}Statistics:\n    - shaderStageMask                           = 32\n    \
             - resourceUsage.numUsedVgprs                = 256\n    \
             - resourceUsage.numUsedSgprs                = 104\n    \
             - resourceUsage.scratchMemUsageInBytes      = 2784\n    \
             - numAvailableVgprs                         = 256\n    \
             - numAvailableSgprs                         = 106\n"
        );
        let l = Listing::parse(&text);
        assert_eq!((l.vgprs(), l.sgprs()), (256, 104));
        assert_eq!(l.stated.get("scratch_bytes"), Some(&2784));
        assert_eq!(l.stated.get("vgprs_available"), Some(&256));
        assert_eq!(l.stated.get("sgprs_available"), Some(&106));
        assert_eq!(l.counts.instructions, 8);
    }

    /// The statistics as a table (`kc_utils.cpp`), `N/A` where RGA has no value.
    #[test]
    fn statistics_as_a_table_are_read() {
        let text = "DEVICE,SCRATCH_MEM,THREADS_PER_WORKGROUP,WAVEFRONT_SIZE,AVAILABLE_LDS_BYTES,USED_LDS_BYTES,\
                    AVAILABLE_SGPRs,USED_SGPRs,SGPR_SPILLS,AVAILABLE_VGPRs,USED_VGPRs,VGPR_SPILLS,\
                    CL_WORKGROUP_X_DIMENSION,CL_WORKGROUP_Y_DIMENSION,CL_WORKGROUP_Z_DIMENSION,ISA_SIZE\n\
                    gfx1031,3600,64,64,65536,0,106,104,N/A,256,256,12,8,8,1,45056\n";
        let l = Listing::parse(text);
        assert_eq!(l.stated.get("scratch_bytes"), Some(&3600));
        assert_eq!(l.stated.get("wave"), Some(&64));
        assert_eq!((l.vgprs(), l.sgprs()), (256, 104));
        assert_eq!(l.stated.get("vgpr_spills"), Some(&12));
        assert_eq!(l.stated.get("sgpr_spills"), None);
        assert_eq!(l.stated.get("isa_bytes"), Some(&45056));
        let semicolons = text.replace(',', ";");
        assert_eq!(Listing::parse(&semicolons).stated, l.stated);
    }

    #[test]
    fn text_without_code_gives_nothing() {
        assert_eq!(
            Listing::parse("Error: no root signature detected\nend\n"),
            Listing::default()
        );
    }

    #[test]
    fn a_file_is_named_by_its_program() {
        for (path, key) in [
            (
                "dump/0123456789abcdef.compute.cdxil",
                "0123456789abcdef.compute",
            ),
            (
                "out/0123456789abcdef.pixel/gfx1031_isa_pixel.txt",
                "0123456789abcdef.pixel",
            ),
            ("out/listing.txt", "listing"),
        ] {
            assert_eq!(program_key(Path::new(path)), key);
        }
    }
}
