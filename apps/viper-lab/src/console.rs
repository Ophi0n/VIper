//! `viper-lab console`: the statistics of each console program as the
//! title's compiler made it, from larp-shader's decoder; with `--opcodes`,
//! how often each opcode occurs over all of them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use larp_shader::gfx10::{self, Encoding, Instruction, Operand};
use larp_shader::{NativeProgram, ShaderError};

use crate::dump;
use crate::isa::Listing;
use crate::json::Json;

/// The listing of a console program's code: every instruction the decoder
/// reaches, by the text it prints for it. The wave size and the VGPR count
/// are stated as the program's header has them.
pub fn listing(native: &NativeProgram) -> Result<Listing, ShaderError> {
    let mut listing = Listing::default();
    for inst in gfx10::decode(&native.code)? {
        let text = if inst.name().is_some() {
            inst.text(native.wave64)
        } else {
            "?".to_owned()
        };
        let (mnemonic, operands) = text.split_once(' ').unwrap_or((&text, ""));
        listing.add(mnemonic, operands);
    }
    listing.code_bytes = native.code.len() as u64;
    listing
        .stated
        .insert("wave", if native.wave64 { 64 } else { 32 });
    listing.stated.insert("vgprs", native.vgprs.into());
    Ok(listing)
}

pub fn run(paths: &[PathBuf], out: Option<&Path>) -> Result<()> {
    let mut programs = BTreeMap::new();
    let mut total = Listing::default();
    println!(
        "{:<28} {:>8} {:>8} {:>8} {:>5} {:>5} {:>5} {:>8}",
        "program", "instr", "vector", "scalar", "VGPR", "SGPR", "wave", "bytes"
    );
    let row = |name: &str, l: &Listing, registers: [String; 3]| {
        let [vgprs, sgprs, wave] = registers;
        let class = |name: &str| l.counts.classes_json().get(name).num().unwrap_or(0.0);
        println!(
            "{name:<28} {:>8} {:>8} {:>8} {vgprs:>5} {sgprs:>5} {wave:>5} {:>8}",
            l.counts.instructions,
            class("vector"),
            class("scalar"),
            l.code_bytes
        );
    };
    for p in dump::programs(paths)? {
        let l = match listing(&p.native) {
            Ok(l) => l,
            Err(e) => {
                println!("{:<28} {e}", p.key);
                programs.insert(
                    p.key,
                    Json::obj([("error", Json::from(e.to_string().as_str()))]),
                );
                continue;
            }
        };
        row(
            &p.key,
            &l,
            [
                l.vgprs().to_string(),
                l.sgprs().to_string(),
                l.stated["wave"].to_string(),
            ],
        );
        total.counts.instructions += l.counts.instructions;
        total.code_bytes += l.code_bytes;
        for (sum, n) in total.counts.by_class.iter_mut().zip(l.counts.by_class) {
            *sum += n;
        }
        programs.insert(p.key, l.json());
    }
    row(
        &format!("total of {}", programs.len()),
        &total,
        ["".into(), "".into(), "".into()],
    );
    let Some(out) = out else { return Ok(()) };
    let doc = Json::obj([
        ("kind", Json::from("console")),
        ("programs", Json::Obj(programs)),
    ]);
    std::fs::create_dir_all(out)?;
    let path = out.join("console.json");
    std::fs::write(&path, doc.write()).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

/// The decoder's encodings, to ask it which opcodes it gives a name.
const ENCODINGS: [Encoding; 20] = [
    Encoding::Sop2,
    Encoding::Sopk,
    Encoding::Sop1,
    Encoding::Sopc,
    Encoding::Sopp,
    Encoding::Smem,
    Encoding::Vop2,
    Encoding::Vop1,
    Encoding::Vopc,
    Encoding::Vop3,
    Encoding::Vop3p,
    Encoding::Vintrp,
    Encoding::Ds,
    Encoding::Mubuf,
    Encoding::Mtbuf,
    Encoding::Mimg,
    Encoding::Exp,
    Encoding::Flat,
    Encoding::Global,
    Encoding::Scratch,
];

/// An opcode as the code has it, whatever the decoder calls it: its
/// encoding class (`VOP2`) and its number there.
type Opcode = (String, u16);

fn opcode(encoding: Encoding, number: u16) -> Opcode {
    (format!("{encoding:?}").to_uppercase(), number)
}

fn name(encoding: Encoding, opcode: u16) -> Option<&'static str> {
    let instruction = Instruction {
        offset: 0,
        encoding,
        opcode,
        words: Vec::new(),
    };
    instruction.name()
}

/// Every opcode the decoder names `mnemonic`: a VOP2 one is a VOP3 one too.
fn named(mnemonic: &str) -> Vec<Opcode> {
    // The widest opcode field is VOP3's ten bits; EXP has none (the decoder says 0).
    let numbers = |encoding| 0..if encoding == Encoding::Exp { 1 } else { 0x400 };
    ENCODINGS
        .iter()
        .flat_map(|&encoding| numbers(encoding).map(move |number| (encoding, number)))
        .filter(|&(encoding, number)| name(encoding, number) == Some(mnemonic))
        .map(|(encoding, number)| opcode(encoding, number))
        .collect()
}

/// How often each opcode occurs in the code counted, and the decoder's
/// name for it (`?` where it has none); of VOP1, VOP2 and VOPC opcodes, how
/// often in an SDWA, DPP16 and DPP8 word.
#[derive(Default)]
pub struct Opcodes {
    counts: BTreeMap<Opcode, (&'static str, u64)>,
    extensions: BTreeMap<Opcode, [u64; 3]>,
    instructions: u64,
}

/// The extension a VOP1, VOP2 or VOPC word announces in its source 0: SDWA,
/// DPP16, DPP8.
fn extension(inst: &Instruction) -> Option<usize> {
    if !matches!(
        inst.encoding,
        Encoding::Vop1 | Encoding::Vop2 | Encoding::Vopc
    ) {
        return None;
    }
    match inst.words[0] & 0x1FF {
        0xF9 => Some(0),
        0xFA => Some(1),
        0xE9 | 0xEA => Some(2),
        _ => None,
    }
}

const EXTENSIONS: [&str; 3] = ["sdwa", "dpp16", "dpp8"];

impl Opcodes {
    pub fn add(&mut self, code: &[Instruction]) {
        self.instructions += code.len() as u64;
        for inst in code {
            let entry = (inst.name().unwrap_or("?"), 0);
            let key = opcode(inst.encoding, inst.opcode);
            if let Some(k) = extension(inst) {
                self.extensions.entry(key.clone()).or_default()[k] += 1;
            }
            self.counts.entry(key).or_insert(entry).1 += 1;
        }
    }

    /// The JSON of a program's counts: its instructions and `[class, opcode, count]`.
    fn program_json(&self) -> Json {
        let row = |((class, number), (_, n)): (&Opcode, &(&str, u64))| {
            Json::Arr(vec![
                Json::from(class.as_str()),
                Json::from(u32::from(*number)),
                Json::from(*n),
            ])
        };
        Json::obj([
            ("instructions", Json::from(self.instructions)),
            ("opcodes", Json::Arr(self.counts.iter().map(row).collect())),
        ])
    }

    /// A row for each opcode counted: mnemonic, class, number, count, the
    /// most frequent first. With `only`, a row for each opcode the decoder
    /// gives one of those names, counted or not.
    pub fn rows<'a>(&self, only: &'a [String]) -> Result<Vec<(&'a str, Opcode, u64)>> {
        let mut rows = Vec::new();
        for mnemonic in only {
            let opcodes = named(mnemonic);
            anyhow::ensure!(
                !opcodes.is_empty(),
                "the decoder names no opcode `{mnemonic}`"
            );
            for opcode in opcodes {
                let count = self.counts.get(&opcode).map_or(0, |entry| entry.1);
                rows.push((mnemonic.as_str(), opcode, count));
            }
        }
        if only.is_empty() {
            let counted = self.counts.iter();
            rows.extend(counted.map(|(opcode, (mnemonic, n))| (*mnemonic, opcode.clone(), *n)));
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.2));
        Ok(rows)
    }
}

/// `viper-lab console --opcodes`: the opcodes of the console code under
/// `paths`, each program counted once however often the title runs it;
/// with `out`, also as `opcodes.json` there, with each program's counts too
/// with `per_program` (what `viper-lab verify catalog --cost` shares card
/// time by).
pub fn opcodes(
    paths: &[PathBuf],
    only: &[String],
    out: Option<&Path>,
    per_program: bool,
) -> Result<()> {
    let mut counted = Opcodes::default();
    let mut each = BTreeMap::new();
    let (mut programs, mut undecoded) = (0u64, 0u64);
    for p in dump::programs(paths)? {
        match gfx10::decode(&p.native.code) {
            Ok(code) => {
                counted.add(&code);
                if per_program {
                    let mut own = Opcodes::default();
                    own.add(&code);
                    each.insert(p.key.clone(), own.program_json());
                }
            }
            Err(_) => undecoded += 1,
        }
        programs += 1;
    }
    let share = |n: u64| 100.0 * n as f64 / counted.instructions.max(1) as f64;
    println!(
        "{programs} programs, {undecoded} of them not decoded, {} instructions",
        counted.instructions
    );
    println!(
        "{:<28} {:<7} {:>6} {:>10} {:>8}",
        "mnemonic", "class", "opcode", "count", "share %"
    );
    let rows = counted.rows(only)?;
    for (mnemonic, (class, number), n) in &rows {
        println!(
            "{mnemonic:<28} {class:<7} {number:>#6x} {n:>10} {:>8.3}",
            share(*n)
        );
    }
    let Some(out) = out else { return Ok(()) };
    let row = |(mnemonic, key, n): &(&str, Opcode, u64)| {
        let mut fields = vec![
            ("mnemonic", Json::from(*mnemonic)),
            ("class", Json::from(key.0.as_str())),
            ("opcode", Json::from(u32::from(key.1))),
            ("count", Json::from(*n)),
            ("share_pct", Json::from(share(*n))),
        ];
        let extended = counted.extensions.get(key).copied().unwrap_or_default();
        fields.extend(
            EXTENSIONS
                .iter()
                .zip(extended)
                .filter(|(_, n)| *n > 0)
                .map(|(k, n)| (*k, Json::from(n))),
        );
        Json::obj(fields)
    };
    let mut doc = vec![
        ("kind", Json::from("opcodes")),
        ("programs", Json::from(programs)),
        ("not_decoded", Json::from(undecoded)),
        ("instructions", Json::from(counted.instructions)),
        ("opcodes", Json::Arr(rows.iter().map(row).collect())),
    ];
    if per_program {
        doc.push(("per_program", Json::Obj(each)));
    }
    let doc = Json::obj(doc);
    std::fs::create_dir_all(out)?;
    let path = out.join("opcodes.json");
    std::fs::write(&path, doc.write()).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

/// How the console's legacy products (`v_mul_legacy_f32`, `v_mac_legacy_f32`,
/// `v_mad_legacy_f32`) write their constant factors. Inline integers 1-64 and
/// denormal literals are denormal floats, which the title's MODE flushes: the
/// open question of docs/viper/lab/preuves-smt.md.
#[derive(Default)]
pub struct LegacyConstants {
    products: u64,
    kinds: BTreeMap<&'static str, u64>,
    programs_with_denormals: u64,
}

const DENORMAL_KINDS: [&str; 2] = ["inline integer 1 to 64", "literal denormal"];

fn constant_kind(operand: &Operand) -> Option<&'static str> {
    match *operand {
        Operand::Const(128) => Some("inline zero"),
        Operand::Const(129..=192) => Some(DENORMAL_KINDS[0]),
        Operand::Const(193..=208) => Some("inline integer -1 to -16"),
        Operand::Const(240..=248) => Some("inline float"),
        Operand::Literal(bits) => Some(literal_kind(bits)),
        _ => None,
    }
}

fn literal_kind(bits: u32) -> &'static str {
    match ((bits >> 23) & 0xff, bits & 0x7f_ffff) {
        (0, 0) => "literal zero",
        (0, _) => DENORMAL_KINDS[1],
        (0xff, _) => "literal infinity or NaN",
        _ => "literal normal",
    }
}

impl LegacyConstants {
    pub fn add(&mut self, code: &[Instruction]) {
        let mut denormal = false;
        for inst in code {
            if !inst.name().is_some_and(|name| name.contains("_legacy_")) {
                continue;
            }
            let gfx10::Fields::Valu(valu) = inst.fields(false) else { continue };
            self.products += 1;
            for kind in valu.src.iter().filter_map(constant_kind) {
                *self.kinds.entry(kind).or_default() += 1;
                denormal |= DENORMAL_KINDS.contains(&kind);
            }
        }
        self.programs_with_denormals += u64::from(denormal);
    }
}

/// `viper-lab console --legacy-constants`: the constant factors of the legacy
/// products under `paths`, each program counted once; with `out`, also as
/// `legacy_constants.json` there.
pub fn legacy_constants(paths: &[PathBuf], out: Option<&Path>) -> Result<()> {
    let mut counted = LegacyConstants::default();
    let (mut programs, mut undecoded) = (0u64, 0u64);
    for p in dump::programs(paths)? {
        match gfx10::decode(&p.native.code) {
            Ok(code) => counted.add(&code),
            Err(_) => undecoded += 1,
        }
        programs += 1;
    }
    println!(
        "{programs} programs, {undecoded} of them not decoded, {} legacy products, {} programs with a denormal constant factor",
        counted.products, counted.programs_with_denormals
    );
    for (kind, n) in &counted.kinds {
        println!("{kind:<28} {n:>10}");
    }
    let Some(out) = out else { return Ok(()) };
    let kinds = counted.kinds.iter().map(|(kind, n)| (*kind, Json::from(*n)));
    let doc = Json::obj([
        ("kind", Json::from("legacy_constants")),
        ("programs", Json::from(programs)),
        ("not_decoded", Json::from(undecoded)),
        ("legacy_products", Json::from(counted.products)),
        ("programs_with_denormal_constants", Json::from(counted.programs_with_denormals)),
        ("constant_factors", Json::obj(kinds)),
    ]);
    std::fs::create_dir_all(out)?;
    let path = out.join("legacy_constants.json");
    std::fs::write(&path, doc.write()).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}
