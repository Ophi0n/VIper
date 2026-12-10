//! `LARP_SHADER_SOURCES`: the translator's identity as the shader cache
//! keys on it (`src_hash.rs`, `larp_shader::SOURCES`): the digest of every
//! `.rs` file under `src`, without comments, doc comments and test-only
//! items, but the data files of the rules by hash (`emit/by_hash/*.rs` and
//! `emit/sites/table.rs`), which each program's key takes what applies to
//! it of (`emit::rules_for`), and the files of modules only a test build
//! compiles (`src_hash::keyed_files`); with the package's and the
//! workspace's manifests, what `Cargo.lock` holds of the packages the
//! translator is built from and the compiler's version (Darner's
//! `build.rs`, `locked`). It runs again when one of them changes, and not
//! for the test-only files of the package (`difftest`, `vir`). The cache
//! folder's manifest (`emit::key`) stands for this digest alone.

#[path = "src_hash.rs"]
mod src_hash;

use std::path::PathBuf;

fn main() {
    for watched in ["build.rs", "src_hash.rs", "src", "Cargo.toml", "../../Cargo.toml", "../../Cargo.lock"] {
        println!("cargo:rerun-if-changed={watched}");
    }
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let files = src_hash::keyed_files(&root).expect("larp-shader sources");
    let sources = src_hash::digest(&root, &files).expect("larp-shader sources read");
    let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    let rustc = rustc_version();
    let digest = src_hash::translator(&[
        ("sources", &sources),
        ("Cargo.toml", &src_hash::manifest_lines(&read("Cargo.toml"))),
        ("workspace Cargo.toml", &src_hash::manifest_lines(&read("../../Cargo.toml"))),
        ("Cargo.lock", &src_hash::locked(&read("../../Cargo.lock"), "larp-shader")),
        ("rustc", &rustc),
    ]);
    println!("cargo:rustc-env=LARP_SHADER_SOURCES={digest}");
    println!("cargo:rustc-env=LARP_SHADER_SOURCE_FILES={}", files.len());
    println!("cargo:rustc-env=LARP_SHADER_RUSTC={rustc}");
}

/// `rustc -V` of the compiler cargo builds with: its release and commit.
fn rustc_version() -> String {
    let rustc = std::env::var("RUSTC").expect("RUSTC");
    let out = std::process::Command::new(&rustc).arg("-V").output().unwrap_or_else(|e| panic!("{rustc} -V: {e}"));
    assert!(out.status.success(), "{rustc} -V: {}", out.status);
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}
