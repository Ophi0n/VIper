//! `viper-lab console --mode-bits`: the float MODE each console program of a dump starts
//! with, counted by stage. FLOAT_MODE as its record gives it (+0x44); IEEE_MODE and
//! DX10_CLAMP where a record field VIper knows gives them (none does yet: the translator
//! then assumes IEEE clear and DX10_CLAMP set). To find them: where in the record and the
//! stage data after it a whole `*_PGM_RSRC1` may sit (RDNA 2: FLOAT_MODE in bits 19:12,
//! DX10_CLAMP 21, IEEE_MODE 23, VGPR blocks 5:0), and which programs write MODE in their
//! code. Aggregated counts only.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use larp_shader::gfx10::{self, Fields};
use larp_shader::native::raw_records;
use larp_shader::{Container, FourCC, NativeProgram, native_programs};

use crate::dump;
use crate::json::Json;

/// Bytes of stage data searched after each record.
const STAGE_HEAD: usize = 0x200;
const RECORD_SIZE: usize = 0x54;
const FLOAT_MODE_AT: usize = 0x44;
/// The fields of MODE (`HW_REG_MODE`, register 1) a write may cover, by their bits.
const MODE_FIELDS: [(&str, u32, u32); 4] = [("rounding", 0, 4), ("denormals", 4, 8), ("DX10_CLAMP", 8, 9), ("IEEE", 9, 10)];

/// A dword offset of the record and stage data where RSRC1 may sit: the programs whose
/// dword there holds their FLOAT_MODE in bits 19:12, those whose VGPR blocks match in
/// bits 5:0 too, and of the first, those with bit 21 (DX10_CLAMP) and bit 23 (IEEE) set.
#[derive(Default)]
struct Candidate {
    float_mode: u64,
    vgprs: u64,
    dx10_clamp: u64,
    ieee: u64,
}

#[derive(Default)]
struct Stage {
    programs: u64,
    /// By (FLOAT_MODE, IEEE_MODE, DX10_CLAMP) as the decoder reads them.
    modes: BTreeMap<(u8, Option<bool>, Option<bool>), u64>,
    /// The record's dword +0x44 as stored.
    words: BTreeMap<u32, u64>,
    /// Programs searched for RSRC1: those whose FLOAT_MODE is not 0, which any small
    /// dword would match.
    searched: u64,
    candidates: BTreeMap<usize, Candidate>,
    /// Programs whose code writes each of [`MODE_FIELDS`].
    writes: [u64; 4],
    undecoded: u64,
}

fn dword(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// RSRC1's VGPR field for the program: blocks of 4 (wave64) or 8 (wave32), less one.
fn vgpr_blocks(p: &NativeProgram) -> u32 {
    (u32::from(p.vgprs).max(1) - 1) / if p.wave64 { 4 } else { 8 }
}

/// Which of [`MODE_FIELDS`] the program's code writes; `None` where it does not decode.
fn mode_writes(p: &NativeProgram) -> Option<[bool; 4]> {
    let mut wrote = [false; 4];
    for inst in gfx10::decode(&p.code).ok()? {
        let bits = match (inst.name(), inst.fields(p.wave64)) {
            (Some("s_round_mode"), _) => 0..4,
            (Some("s_denorm_mode"), _) => 4..8,
            (Some("s_setreg_b32" | "s_setreg_imm32_b32"), Fields::Sop { imm: Some(h), .. }) if h & 0x3F == 1 => {
                let at = u32::from(h >> 6 & 0x1F);
                at..at + u32::from(h >> 11 & 0x1F) + 1
            }
            _ => continue,
        };
        for (k, (_, lo, hi)) in MODE_FIELDS.iter().enumerate() {
            wrote[k] |= bits.start < *hi && bits.end > *lo;
        }
    }
    Some(wrote)
}

impl Stage {
    fn add(&mut self, p: &NativeProgram, raw: &[u8]) {
        self.programs += 1;
        *self.modes.entry((p.mode.float, p.mode.ieee, p.mode.dx10_clamp)).or_default() += 1;
        *self.words.entry(dword(raw, FLOAT_MODE_AT).unwrap_or(0)).or_default() += 1;
        match mode_writes(p) {
            Some(wrote) => wrote.iter().zip(&mut self.writes).for_each(|(w, n)| *n += u64::from(*w)),
            None => self.undecoded += 1,
        }
        if p.mode.float == 0 {
            return;
        }
        self.searched += 1;
        for at in (0..raw.len() / 4 * 4).step_by(4) {
            let word = dword(raw, at).unwrap_or(0);
            if (word >> 12 & 0xFF) as u8 != p.mode.float {
                continue;
            }
            let c = self.candidates.entry(at).or_default();
            c.float_mode += 1;
            c.vgprs += u64::from(word & 0x3F == vgpr_blocks(p));
            c.dx10_clamp += u64::from(word >> 21 & 1);
            c.ieee += u64::from(word >> 23 & 1);
        }
    }
}

/// Where a dword of [`raw_records`]'s bytes is: in the record, or in the stage data after it.
fn place(at: usize) -> String {
    if at < RECORD_SIZE { format!("record+{at:#04x}") } else { format!("stage+{:#05x}", at - RECORD_SIZE) }
}

fn bit(b: Option<bool>) -> &'static str {
    match b {
        Some(true) => "1",
        Some(false) => "0",
        None => "-",
    }
}

/// The stages of every program under `paths`, and how many containers held them.
fn census(paths: &[PathBuf]) -> Result<(BTreeMap<String, Stage>, u64)> {
    let mut stages: BTreeMap<String, Stage> = BTreeMap::new();
    let mut containers = 0;
    for p in dump::programs(paths)? {
        let container = Container::parse(&p.container).with_context(|| p.key.clone())?;
        let Some(part) = container.part(FourCC::DXIL) else { continue };
        let natives = native_programs(part.data).with_context(|| p.key.clone())?;
        let raws = raw_records(part.data, STAGE_HEAD).with_context(|| p.key.clone())?;
        containers += 1;
        for (native, (stage, raw)) in natives.iter().zip(&raws) {
            debug_assert_eq!(native.stage, *stage);
            stages.entry(format!("{stage:?}").to_lowercase()).or_default().add(native, raw);
        }
    }
    Ok((stages, containers))
}

/// The five places most programs of a stage hold their FLOAT_MODE at, most first.
fn likeliest(s: &Stage) -> Vec<(&usize, &Candidate)> {
    let mut all: Vec<_> = s.candidates.iter().collect();
    all.sort_by_key(|(at, c)| (std::cmp::Reverse(c.float_mode), **at));
    all.truncate(5);
    all
}

fn print(stages: &BTreeMap<String, Stage>, containers: u64) {
    let programs: u64 = stages.values().map(|s| s.programs).sum();
    println!("{programs} programs in {containers} containers");
    println!("\nMODE bits as the decoder reads them ('-': no record field VIper knows gives the bit; the translator assumes IEEE clear, DX10_CLAMP set)");
    println!("{:<6} {:>10} {:>9} {:>10} {:>9}", "stage", "FLOAT_MODE", "IEEE_MODE", "DX10_CLAMP", "programs");
    for (name, s) in stages {
        for ((float, ieee, dx10), n) in &s.modes {
            println!("{name:<6} {:>10} {:>9} {:>10} {n:>9}", format!("{float:#04x}"), bit(*ieee), bit(*dx10));
        }
    }
    println!("\nthe record's dword +0x44 as stored");
    println!("{:<6} {:>10} {:>9}", "stage", "value", "programs");
    for (name, s) in stages {
        for (word, n) in &s.words {
            println!("{name:<6} {word:#010x} {n:>9}");
        }
    }
    println!("\nwhere *_PGM_RSRC1 may sit: dwords holding the program's FLOAT_MODE in bits 19:12 (and its VGPR blocks in 5:0), of the programs searched (FLOAT_MODE not 0)");
    println!("{:<6} {:<13} {:>8} {:>10} {:>11} {:>10} {:>8}", "stage", "where", "searched", "FLOAT_MODE", "VGPRs too", "bit 21 set", "bit 23 set");
    for (name, s) in stages {
        for (at, c) in likeliest(s) {
            println!("{name:<6} {:<13} {:>8} {:>10} {:>11} {:>10} {:>8}", place(*at), s.searched, c.float_mode, c.vgprs, c.dx10_clamp, c.ieee);
        }
    }
    println!("\nprograms whose code writes MODE (s_setreg of HW_REG_MODE, s_round_mode, s_denorm_mode), by field");
    println!("{:<6} {:>9} {:>9} {:>10} {:>5} {:>10} {:>9}", "stage", "rounding", "denormals", "DX10_CLAMP", "IEEE", "undecoded", "programs");
    for (name, s) in stages {
        let [r, d, c, i] = s.writes;
        println!("{name:<6} {r:>9} {d:>9} {c:>10} {i:>5} {:>10} {:>9}", s.undecoded, s.programs);
    }
}

fn json(stages: &BTreeMap<String, Stage>, containers: u64) -> Json {
    let opt = |b: Option<bool>| b.map_or(Json::Null, Json::Bool);
    let stage = |s: &Stage| {
        let modes = s.modes.iter().map(|((float, ieee, dx10), n)| {
            Json::obj([("float_mode", Json::from(u32::from(*float))), ("ieee_mode", opt(*ieee)), ("dx10_clamp", opt(*dx10)), ("programs", Json::from(*n))])
        });
        let words = s.words.iter().map(|(w, n)| (format!("{w:#010x}"), Json::from(*n)));
        let candidates = s.candidates.iter().map(|(at, c)| {
            let counts = [("float_mode", c.float_mode), ("vgpr_blocks_too", c.vgprs), ("bit21_set", c.dx10_clamp), ("bit23_set", c.ieee)];
            (place(*at), Json::obj(counts.map(|(k, n)| (k, Json::from(n)))))
        });
        let writes = MODE_FIELDS.iter().zip(s.writes).map(|((name, _, _), n)| (*name, Json::from(n)));
        Json::obj([
            ("programs", Json::from(s.programs)),
            ("modes", Json::Arr(modes.collect())),
            ("record_0x44", Json::obj(words)),
            ("rsrc1_searched", Json::from(s.searched)),
            ("rsrc1_candidates", Json::obj(candidates)),
            ("code_writes_mode", Json::obj(writes)),
            ("code_not_decoded", Json::from(s.undecoded)),
        ])
    };
    Json::obj([
        ("kind", Json::from("mode_bits")),
        ("containers", Json::from(containers)),
        ("stages", Json::obj(stages.iter().map(|(name, s)| (name.clone(), stage(s))))),
    ])
}

/// `viper-lab console --mode-bits`: the census of the programs under `paths`, printed, and
/// with `out` written as `mode_bits.json` there.
pub fn mode_bits(paths: &[PathBuf], out: Option<&Path>) -> Result<()> {
    let (stages, containers) = census(paths)?;
    print(&stages, containers);
    let Some(out) = out else { return Ok(()) };
    std::fs::create_dir_all(out)?;
    let path = out.join("mode_bits.json");
    std::fs::write(&path, json(&stages, containers).write()).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::container::container_with_words;

    const S_ENDPGM: u32 = 0xBF81_0000;
    /// `s_setreg_imm32_b32 hwreg(HW_REG_MODE, 8, 2), 0`: DX10_CLAMP and IEEE.
    const SET_DX10_AND_IEEE: [u32; 2] = [0xBA80_0A01, 0];

    /// Two programs: one with the title's FLOAT_MODE and an RSRC1 (DX10_CLAMP set, IEEE
    /// clear, FLOAT_MODE 0xC0, one VGPR block) at stage+0x20; one with FLOAT_MODE 0xF0 whose
    /// code writes DX10_CLAMP and IEEE.
    #[test]
    fn the_census_counts_the_mode_bits_by_stage() {
        let dir = std::env::temp_dir().join(format!("viper-lab-mode-bits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let title = container_with_words(&[S_ENDPGM], 0, &[(FLOAT_MODE_AT, 0xC0), (RECORD_SIZE + 0x20, 0x402C_0000)]);
        let kept = container_with_words(&[SET_DX10_AND_IEEE[0], SET_DX10_AND_IEEE[1], S_ENDPGM], 0, &[(FLOAT_MODE_AT, 0xF0)]);
        std::fs::write(dir.join("title.cdxil"), title).unwrap();
        std::fs::write(dir.join("kept.cdxil"), kept).unwrap();
        let (stages, containers) = census(std::slice::from_ref(&dir)).unwrap();
        assert_eq!((stages.len(), containers), (1, 2));
        let cs = &stages["cs"];
        assert_eq!(cs.modes.iter().map(|(k, n)| (*k, *n)).collect::<Vec<_>>(), [((0xC0, None, None), 1), ((0xF0, None, None), 1)]);
        assert_eq!(cs.words.iter().map(|(w, n)| (*w, *n)).collect::<Vec<_>>(), [(0xC0, 1), (0xF0, 1)]);
        let at = &cs.candidates[&(RECORD_SIZE + 0x20)];
        assert_eq!((cs.searched, at.float_mode, at.vgprs, at.dx10_clamp, at.ieee), (2, 1, 1, 1, 0));
        assert_eq!(cs.writes, [0, 0, 1, 1]);
        mode_bits(std::slice::from_ref(&dir), Some(&dir)).unwrap();
        let doc = Json::parse(&std::fs::read_to_string(dir.join("mode_bits.json")).unwrap()).unwrap();
        assert_eq!(doc.at("stages/cs/rsrc1_candidates/stage+0x020/bit21_set").num(), Some(1.0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
