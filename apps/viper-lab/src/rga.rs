//! `viper-lab backend rga`: each `<hash>.<stage>.dxil` of a folder through
//! Radeon GPU Analyzer, as the earlier measurements ran it by hand:
//!
//! ```text
//! rga -s dx12 -c gfx1031 --cs-blob <file> --rs-bin <root signature> --isa <out>
//! ```
//!
//! EXPERIMENTAL and NOT TESTED AGAINST A REAL RGA: none runs where this was
//! written. The options are those of RGA's public sources; `-a` (the
//! statistics: registers used, scratch memory) is added to the line above.
//! RGA names its files itself (`<asic>_<name>_<stage>.<ext>`), so each
//! program gets a folder of its own and every file RGA leaves there is read
//! (`isa.rs`). A program RGA refuses is recorded with its error and the
//! others go on.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::isa::{self, Listing};
use crate::json::Json;

const LOG: &str = "rga.log";

/// RGA's executable: as given, else `RGA` of the environment, else `rga`
/// in a folder of `PATH`.
fn find(given: Option<&Path>) -> Option<PathBuf> {
    if let Some(given) = given {
        return Some(given.to_owned());
    }
    if let Some(named) = std::env::var_os("RGA") {
        return Some(named.into());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| ["rga.exe", "rga"].map(|n| dir.join(n)))
        .find(|p| p.is_file())
}

/// RGA's option for a blob of `stage`.
fn blob_option(stage: &str) -> Option<&'static str> {
    match stage {
        "compute" => Some("--cs-blob"),
        "pixel" => Some("--ps-blob"),
        "vertex" => Some("--vs-blob"),
        _ => None,
    }
}

/// One program through RGA: what it left in `out`, read as a listing.
fn compile(
    rga: &Path,
    asic: &str,
    blob: &Path,
    root: Option<&Path>,
    out: &Path,
) -> Result<Listing, String> {
    let key = isa::program_key(blob);
    let stage = key.rsplit('.').next().unwrap_or_default();
    let option = blob_option(stage).ok_or(format!("no RGA option for a {stage} blob"))?;
    // (what an earlier run left there is not this run's)
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut command = Command::new(rga);
    command.args(["-s", "dx12", "-c", asic, option]).arg(blob);
    if let Some(root) = root {
        command.arg("--rs-bin").arg(root);
    }
    command
        .arg("--isa")
        .arg(out.join("isa.txt"))
        .arg("-a")
        .arg(out.join("stats.csv"));
    let output = command
        .output()
        .map_err(|e| format!("{}: {e}", rga.display()))?;
    let mut text = String::new();
    let mut left: Vec<PathBuf> = std::fs::read_dir(out)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .collect();
    left.sort();
    for file in left {
        text += &std::fs::read_to_string(file).unwrap_or_default();
        text.push('\n');
    }
    let log = [output.stdout, output.stderr].concat();
    let _ = std::fs::write(out.join(LOG), &log);
    let listing = Listing::parse(&text);
    if listing.counts.instructions == 0 {
        let said = String::from_utf8_lossy(&log);
        let said = said
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_owned();
        return Err(format!("no listing ({}): {said}", output.status));
    }
    Ok(listing)
}

/// Every `.dxil` of `dir` through RGA, on `jobs` threads; `isa.json` in
/// `dir`, RGA's own files under `out` (`<dir>/isa` unless given). A
/// program's root signature is `<hash>.<stage>.rootsig` beside its blob
/// where there is one, else `root`, else none is passed.
pub fn run(
    dir: &Path,
    rga: Option<&Path>,
    asic: &str,
    root: Option<&Path>,
    out: Option<&Path>,
    jobs: usize,
) -> Result<()> {
    let rga = find(rga).context(
        "Radeon GPU Analyzer not found: pass --rga <rga.exe>, set RGA, or put it on PATH",
    )?;
    let entries = std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
    let mut blobs: Vec<PathBuf> = entries
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "dxil"))
        .collect();
    blobs.sort();
    anyhow::ensure!(!blobs.is_empty(), "no .dxil file in {}", dir.display());
    let out = out.map_or(dir.join("isa"), Path::to_owned);
    let made = crate::each(&blobs, jobs, |blob| {
        let key = isa::program_key(blob);
        let own = blob.with_extension("rootsig");
        let root = if own.is_file() {
            Some(own.as_path())
        } else {
            root
        };
        match compile(&rga, asic, blob, root, &out.join(&key)) {
            Ok(listing) => (key, listing.json()),
            Err(e) => {
                eprintln!("{key}: {e}");
                (key, Json::obj([("error", Json::Str(e))]))
            }
        }
    });
    let failed = made
        .iter()
        .filter(|(_, p)| !p.get("error").is_null())
        .count();
    println!(
        "{} programs through {}, {failed} without a listing",
        made.len(),
        rga.display()
    );
    isa::write(dir, made.into_iter().collect::<BTreeMap<_, _>>())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for RGA, NOT RGA: it checks the options it is given and
    /// writes a listing and statistics under the names RGA's sources give
    /// (`<asic>_<name>_<stage>.<ext>`), or fails for a pixel blob.
    const STAND_IN: &str = r#"#!/bin/sh
[ "$1 $2 $3 $4" = "-s dx12 -c gfx1031" ] || exit 9
case "$5" in
  --cs-blob) ;;
  *) echo "Error: failed to compile"; exit 1 ;;
esac
shift 6
root=none
while [ $# -gt 0 ]; do
  case "$1" in
    --rs-bin) root=$(basename "$2") ;;
    --isa) isa=$(dirname "$2") ;;
    -a) stats=$(dirname "$2") ;;
  esac
  shift 2
done
printf 'shader main\n  vgpr_count(24)\n  sgpr_count(30)\n  v_min_u32  v9, v1, v2  // 000000000000: 26120501\n  s_endpgm  // 000000000004: BFB00000\nend\n' > "$isa/gfx1031_isa_comp.txt"
printf 'Statistics:\n    - resourceUsage.scratchMemUsageInBytes = 64\n' > "$stats/gfx1031_stats_comp.csv"
echo "root $root"
"#;

    #[test]
    fn programs_go_through_the_tool_and_one_refused_stops_nothing() {
        let dir = std::env::temp_dir().join(format!("viper-lab-rga-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("stand-in.sh");
        std::fs::write(&tool, STAND_IN).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        for name in [
            "aaaaaaaaaaaaaaaa.compute",
            "bbbbbbbbbbbbbbbb.pixel",
            "cccccccccccccccc.mesh",
            "dddddddddddddddd.compute",
        ] {
            std::fs::write(dir.join(format!("{name}.dxil")), b"DXBC").unwrap();
        }
        std::fs::write(dir.join("aaaaaaaaaaaaaaaa.compute.rootsig"), b"root").unwrap();
        std::fs::write(dir.join("shared.bin"), b"root").unwrap();
        run(
            &dir,
            Some(&tool),
            "gfx1031",
            Some(&dir.join("shared.bin")),
            None,
            2,
        )
        .unwrap();
        let doc = Json::parse(&std::fs::read_to_string(dir.join("isa.json")).unwrap()).unwrap();
        let program = |key: &str| doc.get("programs").get(key).clone();
        let made = program("aaaaaaaaaaaaaaaa.compute");
        assert_eq!(made.get("instructions").num(), Some(2.0));
        assert_eq!(
            (made.get("vgprs").num(), made.get("sgprs").num()),
            (Some(24.0), Some(30.0))
        );
        assert_eq!(made.get("scratch_bytes").num(), Some(64.0));
        assert!(
            program("bbbbbbbbbbbbbbbb.pixel")
                .get("error")
                .str()
                .unwrap()
                .contains("failed to compile")
        );
        assert!(
            program("cccccccccccccccc.mesh")
                .get("error")
                .str()
                .unwrap()
                .contains("no RGA option")
        );
        let log = |key: &str| std::fs::read_to_string(dir.join("isa").join(key).join(LOG)).unwrap();
        assert_eq!(
            log("aaaaaaaaaaaaaaaa.compute").trim(),
            "root aaaaaaaaaaaaaaaa.compute.rootsig"
        );
        assert_eq!(log("dddddddddddddddd.compute").trim(), "root shared.bin");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tool_that_is_not_there_is_said() {
        let dir = std::env::temp_dir();
        let e = run(
            &dir,
            Some(Path::new("/nonexistent/rga")),
            "gfx1031",
            None,
            None,
            1,
        );
        assert!(e.is_err());
    }
}
