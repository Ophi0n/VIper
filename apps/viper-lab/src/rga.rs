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
//!
//! Which compiler: RGA's own choice, unless `--amdxc <amdxc64.dll>` names
//! the installed driver's, passed as `--offline --amdxc <file>` (RGA's
//! `kc_parse_cmd_line.cpp`: "an alternative amdxc64.dll to be loaded in
//! offline mode (must be used together with --offline)", "instead of the
//! driver that is bundled with the tool"). `isa.json` records which.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};

use crate::isa::{self, Listing};
use crate::json::Json;

const LOG: &str = "rga.log";

/// How RGA is run for every program.
pub struct Tool<'a> {
    /// RGA's executable ([`find`]).
    pub rga: Option<&'a Path>,
    pub asic: &'a str,
    /// The `amdxc64.dll` to compile with instead of the one RGA picks.
    pub amdxc: Option<&'a Path>,
    /// Arguments passed to RGA as they are, after the lab's own.
    pub extra: &'a [String],
}

impl Tool<'_> {
    /// What `isa.json` records of the compiler: the mode, the given
    /// `amdxc64.dll` by its size and the first sixteen hex digits of its
    /// BLAKE3 (not by its path), and the arguments passed through.
    fn compiler(&self) -> Result<Json> {
        let extra = self.extra.iter().map(|a| Json::from(a.as_str())).collect();
        let mut fields = vec![
            ("mode", Json::from("rga-default")),
            ("rga_args", Json::Arr(extra)),
        ];
        let Some(amdxc) = self.amdxc else {
            return Ok(Json::obj(fields));
        };
        let dll = std::fs::read(amdxc).with_context(|| format!("reading {}", amdxc.display()))?;
        fields[0].1 = Json::from("amdxc");
        fields.push(("amdxc_bytes", Json::from(dll.len() as u64)));
        let hash = blake3::hash(&dll).to_hex();
        fields.push(("amdxc_blake3", Json::from(&hash[..16])));
        Ok(Json::obj(fields))
    }
}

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
    tool: &Tool,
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
    command
        .args(["-s", "dx12", "-c", tool.asic, option])
        .arg(blob);
    if let Some(root) = root {
        command.arg("--rs-bin").arg(root);
    }
    command
        .arg("--isa")
        .arg(out.join("isa.txt"))
        .arg("-a")
        .arg(out.join("stats.csv"));
    if let Some(amdxc) = tool.amdxc {
        command.arg("--offline").arg("--amdxc").arg(amdxc);
    }
    command.args(tool.extra);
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
    let names: Vec<String> = left.iter().map(|f| f.file_name().unwrap_or_default().to_string_lossy().to_lowercase()).collect();
    let own = of_stage(&names, stage);
    for (file, _) in left.iter().zip(&own).filter(|(_, own)| **own) {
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

/// Which of RGA's output files (lower-case names) are of the blob's own
/// stage: RGA compiles a pixel blob with a vertex stage of its own making and
/// names each file by its stage, and that stage's listing and statistics are
/// not the program's (an RX 6700 XT run: a pixel program reported with its
/// auxiliary vertex stage's 46 VGPRs for its own 20). Files that name the
/// stage, where any does; else those that name no other stage.
fn of_stage(names: &[String], stage: &str) -> Vec<bool> {
    const STAGES: [(&str, &[&str]); 6] = [
        ("vertex", &["vert", "_vs"]),
        ("pixel", &["pixel", "_pix", "_ps"]),
        ("compute", &["comp", "_cs"]),
        ("mesh", &["mesh", "_ms"]),
        ("geometry", &["geom", "_gs"]),
        ("hull", &["hull", "_hs"]),
    ];
    let names_stage = |name: &str, s: &str| STAGES.iter().any(|(st, tokens)| *st == s && tokens.iter().any(|t| name.contains(t)));
    let named: Vec<bool> = names.iter().map(|n| names_stage(n, stage)).collect();
    if named.iter().any(|&n| n) {
        return named;
    }
    names.iter().map(|n| !STAGES.iter().any(|(st, _)| *st != stage && names_stage(n, st))).collect()
}

/// Every `.dxil` of `dir` through RGA, on `jobs` threads; `isa.json` in
/// `dir`, RGA's own files under `out` (`<dir>/isa` unless given). A
/// program's root signature is `<hash>.<stage>.rootsig` beside its blob
/// where there is one, else `root`, else none is passed.
pub fn run(
    dir: &Path,
    tool: &Tool,
    root: Option<&Path>,
    out: Option<&Path>,
    jobs: usize,
) -> Result<()> {
    let rga = find(tool.rga).context(
        "Radeon GPU Analyzer not found: pass --rga <rga.exe>, set RGA, or put it on PATH",
    )?;
    let compiler = tool.compiler()?;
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
        match compile(&rga, tool, blob, root, &out.join(&key)) {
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
    let programs = made.into_iter().collect::<BTreeMap<_, _>>();
    isa::write(dir, programs, Some(compiler))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A stand-in for RGA, NOT RGA: it checks the options it is given and
    /// writes a listing and statistics under the names RGA's sources give
    /// (`<asic>_<name>_<stage>.<ext>`), or fails for a pixel blob. It says
    /// the root signature it was given and every argument it does not read.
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
    --rs-bin) root=$(basename "$2"); shift ;;
    --isa) isa=$(dirname "$2"); shift ;;
    -a) stats=$(dirname "$2"); shift ;;
    --amdxc) root="$root --amdxc $(basename "$2")"; shift ;;
    *) root="$root $1" ;;
  esac
  shift
done
printf 'shader main\n  vgpr_count(24)\n  sgpr_count(30)\n  v_min_u32  v9, v1, v2  // 000000000000: 26120501\n  s_endpgm  // 000000000004: BFB00000\nend\n' > "$isa/gfx1031_isa_comp.txt"
printf 'Statistics:\n    - resourceUsage.scratchMemUsageInBytes = 64\n' > "$stats/gfx1031_stats_comp.csv"
echo "root $root"
"#;

    /// A folder of `test`'s own with the stand-in in it.
    fn stand_in(test: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("viper-lab-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("stand-in.sh");
        std::fs::write(&tool, STAND_IN).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        (dir, tool)
    }

    fn tool<'a>(rga: &'a Path, amdxc: Option<&'a Path>, extra: &'a [String]) -> Tool<'a> {
        Tool {
            rga: Some(rga),
            asic: "gfx1031",
            amdxc,
            extra,
        }
    }

    #[test]
    fn only_the_blobs_own_stage_is_read() {
        let names = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let pixel = names(&["gfx1031_isa_pixel.txt", "gfx1031_isa_vert.txt", "gfx1031_stats_pixel.csv", "gfx1031_stats_vert.csv"]);
        assert_eq!(of_stage(&pixel, "pixel"), [true, false, true, false]);
        let unnamed = names(&["isa.txt", "stats.csv", "isa_vert.txt"]);
        assert_eq!(of_stage(&unnamed, "pixel"), [true, true, false], "no file names the stage: all but another stage's");
        let compute = names(&["gfx1031_isa_comp.txt", "gfx1031_stats_comp.csv"]);
        assert_eq!(of_stage(&compute, "compute"), [true, true]);
        assert_eq!(of_stage(&names(&["isa.txt"]), "compute"), [true]);
    }

    #[test]
    fn programs_go_through_the_tool_and_one_refused_stops_nothing() {
        let (dir, tool_path) = stand_in("rga");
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
        let shared = dir.join("shared.bin");
        run(&dir, &tool(&tool_path, None, &[]), Some(&shared), None, 2).unwrap();
        let doc = Json::parse(&std::fs::read_to_string(dir.join("isa.json")).unwrap()).unwrap();
        assert_eq!(doc.at("compiler/mode").str(), Some("rga-default"));
        assert_eq!(doc.at("compiler/rga_args"), &Json::Arr(vec![]));
        assert!(doc.at("compiler/amdxc_blake3").is_null());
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
    fn the_drivers_compiler_and_other_arguments_reach_the_tool_and_the_record() {
        let (dir, tool_path) = stand_in("rga-amdxc");
        std::fs::write(dir.join("aaaaaaaaaaaaaaaa.compute.dxil"), b"DXBC").unwrap();
        let dll = dir.join("amdxc64.dll");
        std::fs::write(&dll, b"not a compiler").unwrap();
        let extra = ["--debug-layer".to_owned(), "--dxc=a folder".to_owned()];
        run(&dir, &tool(&tool_path, Some(&dll), &extra), None, None, 1).unwrap();
        let said = std::fs::read_to_string(dir.join("isa/aaaaaaaaaaaaaaaa.compute").join(LOG));
        assert_eq!(
            said.unwrap().trim(),
            "root none --offline --amdxc amdxc64.dll --debug-layer --dxc=a folder"
        );
        let text = std::fs::read_to_string(dir.join("isa.json")).unwrap();
        let compiler = Json::parse(&text).unwrap().get("compiler").clone();
        assert_eq!(compiler.get("mode").str(), Some("amdxc"));
        assert_eq!(compiler.get("amdxc_bytes").num(), Some(14.0));
        let hash = blake3::hash(b"not a compiler").to_hex();
        assert_eq!(compiler.get("amdxc_blake3").str(), Some(&hash[..16]));
        let passed = Json::Arr(extra.iter().map(|a| Json::from(a.as_str())).collect());
        assert_eq!(compiler.get("rga_args"), &passed);
        assert!(!text.contains(dir.to_str().unwrap()), "{text}");

        let missing = dir.join("no-such.dll");
        assert!(run(&dir, &tool(&tool_path, Some(&missing), &[]), None, None, 1).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_tool_that_is_not_there_is_said() {
        let dir = std::env::temp_dir();
        let rga = Path::new("/nonexistent/rga");
        assert!(run(&dir, &tool(rga, None, &[]), None, None, 1).is_err());
    }
}
