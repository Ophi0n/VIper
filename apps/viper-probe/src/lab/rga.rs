//! Radeon GPU Analyzer on the very blob the session times:
//!
//! ```text
//! rga -s dx12 -c gfx1031 --cs-blob <v>.dxil --rs-bin <v>.rootsig --isa <d>\isa.txt -a <d>\stats.csv
//! ```
//!
//! with `--offline --amdxc <amdxc64.dll>` to compile with a given driver compiler. RGA
//! returns 0 whatever happens (`kc_main.cpp`), names its files itself, and says what
//! failed on standard output: a compilation is judged by the files it left and by what
//! it said, never by its exit code.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::lab::isa::Listing;

#[derive(Debug, Clone)]
pub struct Rga {
    pub exe: PathBuf,
    pub asic: String,
    pub amdxc: Option<PathBuf>,
    pub version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compiled {
    Yes,
    /// RGA said it failed: its words.
    Refused(String),
    /// It said nothing wrong but left no listing or no statistics.
    NoOutput(String),
}

#[derive(Debug, Clone)]
pub struct Outcome {
    pub compiled: Compiled,
    pub listing: Listing,
}

/// The first line of what RGA said that tells a failure.
fn failure(said: &str) -> Option<&str> {
    said.lines()
        .map(str::trim)
        .find(|l| l.contains("Error:") || l.starts_with("Failed") || l.contains(" failed to "))
}

/// What RGA's run amounts to, from what it said and the files it left.
pub fn judge(said: &str, isa: &str, statistics: &str) -> Compiled {
    if let Some(line) = failure(said) {
        return Compiled::Refused(line.to_owned());
    }
    if isa.trim().is_empty() {
        return Compiled::NoOutput("no listing".to_owned());
    }
    if !Listing::parse(isa).ends() {
        return Compiled::NoOutput("a listing without s_endpgm".to_owned());
    }
    if !Listing::has_statistics(statistics) {
        return Compiled::NoOutput("no statistics".to_owned());
    }
    Compiled::Yes
}

/// The text of the files in `dir` whose (lower-case) name passes `keep`, in name order.
fn files(dir: &Path, keep: impl Fn(&str) -> bool) -> String {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            keep(
                &p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase(),
            )
        })
        .collect();
    found.sort();
    found
        .iter()
        .map(|p| std::fs::read_to_string(p).unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n")
}

const LOG: &str = "rga.log";

impl Rga {
    /// RGA at `exe`, asked for its version (`unknown` where it does not say).
    pub fn new(exe: PathBuf, asic: &str, amdxc: Option<PathBuf>) -> Rga {
        let version = Command::new(&exe)
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| {
                let said = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
                said.lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "unknown".to_owned());
        Rga {
            exe,
            asic: asic.to_owned(),
            amdxc,
            version,
        }
    }

    pub fn args(&self, dxil: &Path, rootsig: &Path, dir: &Path) -> Vec<OsString> {
        let mut args: Vec<OsString> = ["-s", "dx12", "-c", &self.asic, "--cs-blob"]
            .iter()
            .map(OsString::from)
            .collect();
        args.push(dxil.into());
        args.push("--rs-bin".into());
        args.push(rootsig.into());
        args.push("--isa".into());
        args.push(dir.join("isa.txt").into());
        args.push("-a".into());
        args.push(dir.join("stats.csv").into());
        if let Some(amdxc) = &self.amdxc {
            args.extend(["--offline".into(), "--amdxc".into(), amdxc.into()]);
        }
        args
    }

    /// `dxil` and its root signature through RGA into `dir` (emptied first); what RGA
    /// said is kept there as `rga.log`.
    pub fn compile(&self, dxil: &Path, rootsig: &Path, dir: &Path) -> Result<Outcome, String> {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let output = Command::new(&self.exe)
            .args(self.args(dxil, rootsig, dir))
            .output()
            .map_err(|e| format!("RGA ({}) did not start: {e}", self.exe.display()))?;
        let said = String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned();
        let _ = std::fs::write(dir.join(LOG), &said);
        let isa = files(dir, |n| {
            n.contains("isa") && !n.contains("livereg") && n != LOG
        });
        let statistics = files(dir, |n| n.ends_with(".csv"));
        let mut listing = Listing::parse(&isa);
        listing.add_statistics(&statistics);
        Ok(Outcome {
            compiled: judge(&said, &isa, &statistics),
            listing,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::isa::fixtures::{SHADER_MAIN, STATS};

    #[test]
    fn a_compilation_is_judged_by_its_files_and_words_not_its_exit_code() {
        assert_eq!(judge("", SHADER_MAIN, STATS), Compiled::Yes);
        assert_eq!(
            judge(
                "Error: failed to generate ISA disassembly for main\n",
                SHADER_MAIN,
                STATS
            ),
            Compiled::Refused("Error: failed to generate ISA disassembly for main".to_owned())
        );
        assert!(matches!(judge("Failed\n", "", ""), Compiled::Refused(_)));
        assert_eq!(
            judge("", "", STATS),
            Compiled::NoOutput("no listing".to_owned())
        );
        assert_eq!(
            judge("", "  v_add_f32 v0, v1, v2\n", STATS),
            Compiled::NoOutput("a listing without s_endpgm".to_owned())
        );
        assert_eq!(
            judge("", SHADER_MAIN, "DEVICE\n"),
            Compiled::NoOutput("no statistics".to_owned())
        );
    }

    #[test]
    fn the_command_line_names_the_blob_its_root_signature_and_the_outputs() {
        let rga = Rga {
            exe: "rga".into(),
            asic: "gfx1031".to_owned(),
            amdxc: Some("amdxc64.dll".into()),
            version: "2.15".to_owned(),
        };
        let args: Vec<String> = rga
            .args(Path::new("v.dxil"), Path::new("v.rootsig"), Path::new("d"))
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let d = |f: &str| Path::new("d").join(f).to_string_lossy().into_owned();
        assert_eq!(
            args,
            [
                "-s",
                "dx12",
                "-c",
                "gfx1031",
                "--cs-blob",
                "v.dxil",
                "--rs-bin",
                "v.rootsig",
                "--isa",
                &d("isa.txt"),
                "-a",
                &d("stats.csv"),
                "--offline",
                "--amdxc",
                "amdxc64.dll"
            ]
        );
    }

    /// A stand-in that writes files named as RGA names its own, or says it failed, and
    /// exits with 0 either way.
    #[cfg(unix)]
    const STAND_IN: &str = r#"#!/bin/sh
[ "$1" = "--version" ] && { echo "Radeon GPU Analyzer Version: 2.15 (stand-in)"; exit 0; }
isa=""; prev=""; blob=""
for a in "$@"; do
  [ "$prev" = "--isa" ] && isa="$a"
  [ "$prev" = "--cs-blob" ] && blob="$a"
  prev="$a"
done
dir=$(dirname "$isa")
case "$blob" in *bad.dxil) echo "Error: failed to generate ISA disassembly for main"; exit 0;; esac
cp "ISA_FIXTURE" "$dir/gfx1031_isa_compute.txt"
cp "STATS_FIXTURE" "$dir/gfx1031_stats_compute.csv"
exit 0
"#;

    #[cfg(unix)]
    #[test]
    fn a_stand_in_rga_is_run_and_read() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("viper-probe-rga-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let (isa, stats) = (dir.join("isa.fixture"), dir.join("stats.fixture"));
        std::fs::write(&isa, SHADER_MAIN).expect("the listing");
        std::fs::write(&stats, STATS).expect("the statistics");
        let script = STAND_IN
            .replace("ISA_FIXTURE", &isa.to_string_lossy())
            .replace("STATS_FIXTURE", &stats.to_string_lossy());
        let exe = dir.join("rga");
        std::fs::write(&exe, script).expect("a script");
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).expect("executable");
        let rga = Rga::new(exe, "gfx1031", None);
        assert_eq!(rga.version, "Radeon GPU Analyzer Version: 2.15 (stand-in)");
        let good = rga
            .compile(
                Path::new("good.dxil"),
                Path::new("good.rootsig"),
                &dir.join("good"),
            )
            .expect("it ran");
        assert_eq!(good.compiled, Compiled::Yes);
        assert_eq!(good.listing.stated.get("vgprs"), Some(&12));
        assert_eq!(good.listing.instructions.len(), 15);
        let bad = rga
            .compile(
                Path::new("bad.dxil"),
                Path::new("bad.rootsig"),
                &dir.join("bad"),
            )
            .expect("it ran");
        assert!(matches!(bad.compiled, Compiled::Refused(_)));
        assert!(
            std::fs::read_to_string(dir.join("bad").join("rga.log"))
                .is_ok_and(|l| l.contains("Error:"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
