//! `LARP_SHADER_SOURCES`: the digest of the translator's sources as the
//! shader cache keys on them (`src_hash.rs`, `larp_shader::SOURCES`):
//! every `.rs` file under `src`, without comments, doc comments and
//! test-only items, but the data files of the rules by hash
//! (`emit/by_hash/*.rs` and `emit/sites/table.rs`), which each program's
//! key takes what applies to it of (`emit::rules_for`), and the files of
//! modules only a test build compiles (`src_hash::keyed_files`). It runs
//! again when `src`, `src_hash.rs` or the manifest changes, and not for the
//! test-only files of the package (`difftest`, `vir`).

#[path = "src_hash.rs"]
mod src_hash;

use std::path::PathBuf;

fn main() {
    for watched in ["build.rs", "src_hash.rs", "src", "translation-manifest.txt"] {
        println!("cargo:rerun-if-changed={watched}");
    }
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let files = src_hash::keyed_files(&root).expect("larp-shader sources");
    let digest = src_hash::digest(&root, &files).expect("larp-shader sources read");
    println!("cargo:rustc-env=LARP_SHADER_SOURCES={digest}");
    println!("cargo:rustc-env=LARP_SHADER_SOURCE_FILES={}", files.len());
    // The manifest verifies other sources (or none): the shader cache keys
    // on the sources then (`emit::key`), and every change to the code
    // translates every shader again until the check tool is run.
    let manifest = std::fs::read_to_string(root.join("translation-manifest.txt")).unwrap_or_default();
    let verified = manifest.lines().find_map(|l| l.strip_prefix("sources ")).map(str::trim);
    if verified != Some(digest.as_str()) {
        println!(
            "cargo:warning=larp-shader: translation-manifest.txt is not for these sources; the shader cache keys on the \
             sources (run the check tool, larp-gpu shader_manifest, before a release)"
        );
    }
}
