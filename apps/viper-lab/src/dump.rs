//! The console programs in the user's shader dumps: the containers a run
//! with `LARP_SHADER_SAVE=<dir>` wrote as `<hash>.<stage>.cdxil`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use larp_shader::{Container, FourCC, HwStage, NativeProgram, native_programs};

/// A console container and the program of it the layer translates.
pub struct Program {
    /// `<hash>.<stage>`, as the run names it: the first sixteen hex digits
    /// of the container's BLAKE3 and `vertex`, `pixel`, `compute` or `mesh`.
    pub key: String,
    pub path: PathBuf,
    pub container: Vec<u8>,
    pub native: NativeProgram,
}

fn stage_name(stage: HwStage) -> Option<&'static str> {
    match stage {
        HwStage::Vs => Some("vertex"),
        HwStage::Ps => Some("pixel"),
        HwStage::Cs => Some("compute"),
        HwStage::Ms => Some("mesh"),
        _ => None,
    }
}

/// The program of a container's bytes; `None` for anything else, a host
/// DXIL container (the dumps' `.dxil`) among them.
pub fn program(path: &Path, data: &[u8]) -> Option<Program> {
    let container = Container::parse(data).ok()?;
    let dxil = container.part(FourCC::DXIL)?;
    let native = native_programs(dxil.data)
        .ok()?
        .into_iter()
        .find(|p| stage_name(p.stage).is_some())?;
    let bytes = &data[..container.size];
    let hash = blake3::hash(bytes).to_hex();
    Some(Program {
        key: format!("{}.{}", &hash[..16], stage_name(native.stage)?),
        path: path.to_owned(),
        container: bytes.to_vec(),
        native,
    })
}

fn files(path: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if !path.is_dir() {
        out.push(path.to_owned());
        return Ok(());
    }
    let entries = std::fs::read_dir(path).with_context(|| format!("reading {}", path.display()))?;
    let mut inside: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
    inside.sort();
    inside.iter().try_for_each(|p| files(p, out))
}

/// The console programs in the files and folders `paths`, by key.
pub fn programs(paths: &[PathBuf]) -> Result<Vec<Program>> {
    let mut found = Vec::new();
    for path in paths {
        anyhow::ensure!(path.exists(), "{} does not exist", path.display());
        files(path, &mut found)?;
    }
    let mut programs = BTreeMap::new();
    for path in found {
        let Ok(data) = std::fs::read(&path) else {
            continue;
        };
        if let Some(p) = program(&path, &data) {
            programs.entry(p.key.clone()).or_insert(p);
        }
    }
    anyhow::ensure!(
        !programs.is_empty(),
        "no console shader container (.cdxil) under the given paths"
    );
    Ok(programs.into_values().collect())
}
