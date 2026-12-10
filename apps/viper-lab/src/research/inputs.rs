//! What a result depends on: groups of files digested as they are on disk when the session
//! starts, the tools' versions, and the hardware a measurement is for. A result is reused
//! only under the same digests of the groups its kind names (`item.rs`); a comment changed
//! in the translator is a change too, which errs on the side of running again.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const GROUPS: [(&str, &[&str]); 8] = [
    (
        "translator",
        &["crates/larp-shader/src", "crates/larp-shader/Cargo.toml"],
    ),
    ("vir", &["crates/larp-shader/vir"]),
    ("fuzzer", &["crates/larp-shader/difftest"]),
    ("synth", &["crates/viper-synth/src"]),
    (
        "registry",
        &[
            "docs/viper/nuit/synth/rules.jsonl",
            "docs/viper/nuit/synth/selection.txt",
        ],
    ),
    ("verdicts", &["docs/viper/nuit/tv/verdicts.json"]),
    ("register", &["docs/viper/nuit/desaccords"]),
    ("lab", &["apps/viper-lab/src/verify", "apps/viper-lab/data"]),
];

#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub digests: BTreeMap<String, String>,
    /// The tools and hardware as text, for the report.
    pub versions: BTreeMap<String, String>,
}

fn files(at: &Path, out: &mut Vec<PathBuf>) {
    if at.is_file() {
        out.push(at.to_owned());
        return;
    }
    let Ok(entries) = std::fs::read_dir(at) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let hidden = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if !hidden {
            files(&path, out);
        }
    }
}

/// The digest of every file under `paths` (relative to `root`), by relative path and
/// contents; a path that is missing counts as such.
pub fn digest(root: &Path, paths: &[&str]) -> String {
    let mut h = blake3::Hasher::new();
    for p in paths {
        let mut found = Vec::new();
        files(&root.join(p), &mut found);
        if found.is_empty() {
            h.update(format!("missing:{p}\0").as_bytes());
        }
        found.sort();
        for f in found {
            let name = f.strip_prefix(root).unwrap_or(&f).to_string_lossy();
            h.update(name.replace('\\', "/").as_bytes());
            h.update(b"\0");
            h.update(&std::fs::read(&f).unwrap_or_default());
            h.update(b"\0");
        }
    }
    h.finalize().to_hex()[..16].to_owned()
}

fn text_digest(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..16].to_owned()
}

fn rustc() -> String {
    Command::new("rustc")
        .arg("-V")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map_or("unknown".to_owned(), |o| {
            String::from_utf8_lossy(&o.stdout).trim().to_owned()
        })
}

fn z3() -> String {
    viper_synth::smt::Solver::find().map_or("none".to_owned(), |s| s.version.clone())
}

/// The digests of the groups under `root`, the census weighting the catalogue, the tools
/// and the hardware a measurement is made on.
pub fn gather(root: &Path, usage: Option<&Path>, hardware: &str) -> Inputs {
    let mut digests: BTreeMap<String, String> = GROUPS
        .iter()
        .map(|(name, paths)| ((*name).to_owned(), digest(root, paths)))
        .collect();
    let usage = usage.map_or("none".to_owned(), |u| {
        let rel = u
            .strip_prefix(root)
            .unwrap_or(u)
            .to_string_lossy()
            .into_owned();
        digest(root, &[&rel])
    });
    digests.insert("usage".to_owned(), usage);
    let versions = BTreeMap::from([
        ("z3".to_owned(), z3()),
        ("rustc".to_owned(), rustc()),
        ("viper-lab".to_owned(), env!("CARGO_PKG_VERSION").to_owned()),
        ("hardware".to_owned(), hardware.to_owned()),
    ]);
    let tools = format!(
        "{}|{}|{}",
        versions["z3"], versions["rustc"], versions["viper-lab"]
    );
    digests.insert("tools".to_owned(), text_digest(&tools));
    digests.insert("hardware".to_owned(), text_digest(hardware));
    Inputs { digests, versions }
}

/// The groups whose digest differs between two sets, in name order.
pub fn changed(before: &BTreeMap<String, String>, now: &BTreeMap<String, String>) -> Vec<String> {
    now.iter()
        .filter(|(group, digest)| before.get(*group).is_some_and(|b| b != *digest))
        .map(|(group, _)| group.clone())
        .collect()
}
