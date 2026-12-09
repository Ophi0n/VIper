//! The HLSL compiler, found as `apps/larp/build.rs` and the CI workflow find it: the one
//! `DXC` names, else on Windows the newest of the Windows Kits, else `dxc` on the path.
//! Nothing is fetched.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone)]
pub struct Dxc {
    pub path: PathBuf,
    /// What it says of itself (`--version`), for the result files.
    pub version: String,
}

/// The `dxc.exe` of the newest SDK under `kits` (`<kits>\<version>\x64\dxc.exe`), by
/// version number.
pub fn newest(kits: &Path) -> Option<PathBuf> {
    let number = |dir: &Path| -> Vec<u32> {
        dir.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .split('.')
            .map(|n| n.parse().unwrap_or(0))
            .collect()
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .map(|version| version.path())
        .filter(|dir| dir.join("x64").join("dxc.exe").is_file())
        .collect();
    found.sort_by_key(|dir| number(dir));
    found.pop().map(|dir| dir.join("x64").join("dxc.exe"))
}

fn locate() -> PathBuf {
    if let Some(named) = std::env::var_os("DXC").filter(|d| !d.is_empty()) {
        return named.into();
    }
    #[cfg(windows)]
    if let Some(newest) = newest(Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin")) {
        return newest;
    }
    "dxc".into()
}

/// D3D12 loads a container only with its hash, and dxc leaves the hash zero where no
/// `dxil.dll` sits beside it: such a container gets the hash the translator gives its
/// own (`larp_shader::emit::container_digest`). Whether it did.
fn hash(container: &mut [u8]) -> bool {
    if container.len() < 20 || container[4..20] != [0; 16] {
        return false;
    }
    let digest = larp_shader::emit::container_digest(container);
    container[4..20].copy_from_slice(&digest);
    true
}

impl Dxc {
    pub fn find() -> Result<Dxc, String> {
        Self::at(locate())
    }

    /// The compiler at `path`, asked for its version: an error where it does not start.
    pub fn at(path: PathBuf) -> Result<Dxc, String> {
        let asked = Command::new(&path).arg("--version").output().map_err(|e| {
            format!(
                "dxc ({}) did not start: {e}; name the compiler in DXC",
                path.display()
            )
        })?;
        let said = [asked.stdout, asked.stderr].concat();
        let version = String::from_utf8_lossy(&said)
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("unknown version")
            .to_owned();
        Ok(Dxc { path, version })
    }

    /// `dxc -T <profile> -E <entry> [-D name=value].. <source> -Fo <to>`, as the probes'
    /// headers build them; the container, which is also left at `to`.
    pub fn compile(
        &self,
        source: &Path,
        entry: &str,
        profile: &str,
        defines: &[(String, String)],
        to: &Path,
    ) -> Result<Vec<u8>, String> {
        self.compile_with(source, entry, profile, defines, &[], to)
    }

    /// [`Dxc::compile`] with `args` before the source (`-enable-16bit-types`).
    pub fn compile_with(
        &self,
        source: &Path,
        entry: &str,
        profile: &str,
        defines: &[(String, String)],
        args: &[String],
        to: &Path,
    ) -> Result<Vec<u8>, String> {
        let mut command = Command::new(&self.path);
        command.args(["-nologo", "-T", profile, "-E", entry]);
        for (name, value) in defines {
            command.arg("-D").arg(format!("{name}={value}"));
        }
        command.args(args);
        let run = command
            .arg(source)
            .arg("-Fo")
            .arg(to)
            .output()
            .map_err(|e| format!("dxc ({}) did not start: {e}", self.path.display()))?;
        if !run.status.success() {
            let said = [run.stdout, run.stderr].concat();
            return Err(format!(
                "dxc refused {} ({profile}, {defines:?}):\n{}",
                source.display(),
                String::from_utf8_lossy(&said).trim()
            ));
        }
        let mut container = std::fs::read(to).map_err(|e| format!("{}: {e}", to.display()))?;
        if hash(&mut container) {
            std::fs::write(to, &container).map_err(|e| format!("{}: {e}", to.display()))?;
        }
        Ok(container)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_kit_is_newest_by_number() {
        let kits = std::env::temp_dir().join(format!("viper-probe-kits-{}", std::process::id()));
        for (version, with_dxc) in [
            ("10.0.9000.0", true),
            ("10.0.22621.0", true),
            ("10.0.26100.0", false),
            ("x86", false),
        ] {
            let bin = kits.join(version).join("x64");
            std::fs::create_dir_all(&bin).expect("a folder");
            if with_dxc {
                std::fs::write(bin.join("dxc.exe"), b"").expect("a file");
            }
        }
        assert_eq!(
            newest(&kits),
            Some(kits.join("10.0.22621.0").join("x64").join("dxc.exe"))
        );
        assert_eq!(newest(&kits.join("none")), None);
        let _ = std::fs::remove_dir_all(&kits);
    }

    #[test]
    fn an_unhashed_container_gets_the_translators_hash() {
        let mut container = [b"DXBC".as_slice(), &[0; 28], b"some parts"].concat();
        assert!(hash(&mut container));
        assert_eq!(
            container[4..20],
            larp_shader::emit::container_digest(&container)
        );
        let hashed = container.clone();
        assert!(!hash(&mut container));
        assert_eq!(container, hashed);
    }

    #[test]
    fn a_compiler_that_does_not_start_is_named() {
        let missing = Dxc::at("/nonexistent/dxc".into()).err().expect("an error");
        assert!(
            missing.contains("/nonexistent/dxc") && missing.contains("DXC"),
            "{missing}"
        );
    }

    /// A stand-in that answers `--version`, refuses `bad.hlsl`, and otherwise leaves its
    /// arguments beside an unhashed container at the `-Fo` path.
    #[cfg(unix)]
    const STAND_IN: &str = r#"#!/bin/sh
[ "$1" = "--version" ] && { echo; echo "dxcompiler.dll: 1.8 - stand-in"; exit 0; }
out=""; prev=""
for a in "$@"; do
  [ "$prev" = "-Fo" ] && out="$a"
  case "$a" in *bad.hlsl) echo "bad.hlsl:1: error: no" >&2; exit 1;; esac
  prev="$a"
done
printf '%s\n' "$@" > "$out.args"
printf 'DXBC\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0parts' > "$out"
"#;

    #[cfg(unix)]
    #[test]
    fn a_probe_is_built_as_its_header_says() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("viper-probe-dxc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let exe = dir.join("dxc");
        std::fs::write(&exe, STAND_IN).expect("a script");
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).expect("executable");
        let dxc = Dxc::at(exe).expect("it starts");
        assert_eq!(dxc.version, "dxcompiler.dll: 1.8 - stand-in");
        let to = dir.join("probe.dxil");
        let defines = [
            ("WAVE".to_owned(), "64".to_owned()),
            ("DIVERGE".to_owned(), "1".to_owned()),
        ];
        let container = dxc
            .compile(
                Path::new("wave_layout.hlsl"),
                "main",
                "cs_6_6",
                &defines,
                &to,
            )
            .expect("compiled");
        let args = std::fs::read_to_string(dir.join("probe.dxil.args")).expect("the arguments");
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            [
                "-nologo",
                "-T",
                "cs_6_6",
                "-E",
                "main",
                "-D",
                "WAVE=64",
                "-D",
                "DIVERGE=1",
                "wave_layout.hlsl",
                "-Fo",
                to.to_str().expect("a path")
            ]
        );
        assert_eq!(
            container[4..20],
            larp_shader::emit::container_digest(&container)
        );
        assert_eq!(std::fs::read(&to).expect("the blob"), container);
        let refused = dxc
            .compile(Path::new("bad.hlsl"), "main", "cs_6_6", &[], &to)
            .expect_err("refused");
        assert!(refused.contains("bad.hlsl:1: error: no"), "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
