//! `viper-lab console`: the statistics of each console program as the
//! title's compiler made it, from larp-shader's decoder.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use larp_shader::{NativeProgram, ShaderError, gfx10};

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
