//! Xbox Series shaders to host shaders.
//!
//! An Xbox Series shader is a standard DXBC container ([`dxbc`]). Its `DXIL`
//! part ([`dxil`]) may carry Xbox additions around the LLVM bitcode: an
//! `XDAT` table before it indexing blobs after it, among them `xbop`
//! (compiler options) and the zlib-compressed GFX10 code. The bitcode may use
//! console-only intrinsics, so the GFX10 code is translated in general.

pub mod bvh;
pub mod dxbc;
pub mod dxil;
pub mod emit;
pub mod gfx10;
pub mod io;
pub mod ir;
pub mod native;
pub mod resource;
pub mod spill;
pub mod structure;

pub use dxbc::{Container, FourCC, Part};
pub use dxil::{DxilProgram, ShaderKind, XboxExtras};
pub use native::{
    HwStage, ModeBits, NativeProgram, ResourceType, RootParam, RootType, UsedResource,
    native_programs,
};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ShaderError {
    #[error("not a DXBC container")]
    NotDxbc,
    #[error("malformed shader: {0}")]
    Malformed(&'static str),
    #[error("GFX10 code at {offset:#x}: {reason}")]
    Isa { offset: usize, reason: &'static str },
    /// Valid code the translator cannot handle yet: an opcode name or a construct.
    #[error("GFX10 code at {offset:#x}: {what} is not supported")]
    Unsupported { offset: usize, what: &'static str },
}

/// The translator's own sources, by which translations kept on disk tell
/// whether this translator made them (`larp-gpu` `shader_cache`): the
/// BLAKE3 (hex) of every source file of the crate but the data files of
/// the rules by hash (`emit/by_hash/*.rs` and `emit/sites/table.rs`, the
/// tables read by the code of `emit::by_hash` and `emit::sites`: each
/// translation is kept by what of them applies to its program instead,
/// [`emit::rules_for`]) and the modules only a test build compiles, each as
/// its tokens without comments, doc comments and test-only items
/// (`build.rs`, `src_hash.rs`); with the crate's and the workspace's
/// manifests, what `Cargo.lock` holds of the packages the crate is built
/// from, and the compiler's version. A rebuild that changed no token of the
/// code keeps them (the fork larp-amd, 4436f8f1); a change to comments,
/// documentation or tests alone does too.
pub const SOURCES: &str = env!("LARP_SHADER_SOURCES");

/// How many files [`SOURCES`] is the digest of.
pub const SOURCE_FILES: &str = env!("LARP_SHADER_SOURCE_FILES");

/// The switches the translation of a shader reads (`LARP_...`), every one
/// ([`emit::Options`] reads these and no other): part of what a kept
/// translation was made with.
pub const SWITCHES: &[&str] = &[
    "LARP_AMD_WIDEN",
    "LARP_BVH_FENCES",
    "LARP_DEFER_DISCARDS",
    "LARP_FAST_LEGACY_MUL",
    "LARP_FMA_FORM",
    "LARP_HALF_ROUND",
    "LARP_HEAP_FIRST_LANE",
    "LARP_HEAP_NONUNIFORM",
    "LARP_JOIN_EDGES",
    "LARP_LANE32",
    "LARP_LEGACY_FMA",
    "LARP_LEGACY_MUL_FORM",
    "LARP_LEGACY_MUL_PROOFS",
    "LARP_LOOP_EXIT",
    "LARP_LOOP_REPORT",
    "LARP_MAD64_CARRY",
    "LARP_MESH_COUNTS",
    "LARP_MESH_EDGE_FLAGS",
    "LARP_NATIVE_HALF_OPS",
    "LARP_NO_LIVE_QUADS",
    "LARP_OMOD",
    "LARP_SCALAR_MEMORY",
    "LARP_SHADER_LOOP_LIMIT",
    "LARP_SHADER_OPT",
    "LARP_SYNTH_RULES",
    "LARP_WAVE_FLOW",
];

#[cfg(test)]
#[path = "../src_hash.rs"]
mod src_hash;

#[cfg(test)]
mod src_hash_tests {
    use std::path::{Path, PathBuf};

    use super::src_hash::{canonical, digest, keyed_files, locked, manifest_lines, translator};

    fn names(files: &[PathBuf]) -> Vec<String> {
        files.iter().map(|f| f.to_string_lossy().replace('\\', "/")).collect()
    }

    fn read(path: &str) -> String {
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
    }

    #[test]
    fn the_key_is_the_digest_of_the_translator_as_it_is() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = keyed_files(root).unwrap();
        let names = names(&files);
        assert!(names.iter().any(|f| f == "src/emit/lower.rs"));
        assert!(names.iter().any(|f| f == "src/emit/host.rs"), "a module of a feature is the translator's");
        assert!(!names.iter().any(|f| f.contains("emit/by_hash/")));
        for test_only in ["src/emit/buffer_tests.rs", "src/emit/scalar_tests.rs", "src/emit/loop_exit_tests.rs"] {
            assert!(!names.iter().any(|f| f == test_only), "{test_only}");
        }
        let lock = locked(&read("../../Cargo.lock"), "larp-shader");
        for dependency in ["larp-shader", "zlib-rs", "blake3", "thiserror", "larp-tracy"] {
            assert!(lock.contains(&format!("name = \"{dependency}\"\n")), "{dependency}");
        }
        assert!(!lock.contains("name = \"iced-x86\""), "the loader's alone");
        let parts = [
            ("sources", digest(root, &files).unwrap()),
            ("Cargo.toml", manifest_lines(&read("Cargo.toml"))),
            ("workspace Cargo.toml", manifest_lines(&read("../../Cargo.toml"))),
            ("Cargo.lock", lock),
            ("rustc", env!("LARP_SHADER_RUSTC").to_owned()),
        ];
        assert!(parts[4].1.starts_with("rustc 1."), "{}", parts[4].1);
        let parts: Vec<(&str, &str)> = parts.iter().map(|(n, t)| (*n, t.as_str())).collect();
        assert_eq!(translator(&parts), super::SOURCES);
        for at in 0..parts.len() {
            let mut changed = parts.clone();
            changed[at].1 = "changed";
            assert_ne!(translator(&changed), super::SOURCES, "{}", parts[at].0);
        }
    }

    const LOCK: &str = "version = 4\n\n\
        [[package]]\nname = \"a\"\nversion = \"1.0.0\"\ndependencies = [\n \"c\",\n]\n\n\
        [[package]]\nname = \"b\"\nversion = \"1.0.0\"\n\n\
        [[package]]\nname = \"b\"\nversion = \"2.0.0\"\n\n\
        [[package]]\nname = \"c\"\nversion = \"1.0.0\"\nsource = \"registry+https://example\"\n\n\
        [[package]]\nname = \"d\"\nversion = \"1.0.0\"\ndependencies = [\n \"a\",\n]\n\n\
        [[package]]\nname = \"root\"\nversion = \"0.1.0\"\ndependencies = [\n \"a\",\n \"b 1.0.0\",\n]\n";

    #[test]
    fn the_lock_keys_the_packages_the_translator_is_built_from() {
        let before = locked(LOCK, "root");
        for name in ["a", "b", "c", "root"] {
            assert!(before.contains(&format!("name = \"{name}\"\n")), "{name}");
        }
        assert!(!before.contains("name = \"d\""));
        assert!(before.contains("version = \"2.0.0\""), "every version of a name locked twice");
        for changed in [
            LOCK.replace("name = \"c\"\nversion = \"1.0.0\"", "name = \"c\"\nversion = \"1.0.1\""),
            LOCK.replace("registry+https://example", "registry+https://other"),
            LOCK.replace("dependencies = [\n \"c\",\n]", "dependencies = [\n \"c\",\n \"d\",\n]"),
            LOCK.replace("name = \"b\"\nversion = \"2.0.0\"", "name = \"b\"\nversion = \"2.0.1\""),
        ] {
            assert_ne!(locked(&changed, "root"), before, "{changed}");
        }
        for unchanged in [
            LOCK.replace("name = \"d\"\nversion = \"1.0.0\"", "name = \"d\"\nversion = \"9.0.0\""),
            format!("{LOCK}\n[[package]]\nname = \"e\"\nversion = \"1.0.0\"\n"),
            LOCK.replace('\n', "\r\n"),
        ] {
            assert_eq!(locked(&unchanged, "root"), before, "{unchanged}");
        }
    }

    #[test]
    fn a_manifest_without_its_comments_and_blank_lines() {
        let plain = manifest_lines("[package]\nname = \"x\"\n");
        assert_eq!(manifest_lines("# about\n[package]\n\n  name = \"x\"  \r\n# end\n"), plain);
        assert_ne!(manifest_lines("[package]\nname = \"y\"\n"), plain);
        assert_ne!(manifest_lines("[package]\nname = \"x\" # here\n"), plain);
    }

    /// A tree of its own under the temporary folder, `files` written in it.
    struct Tree(PathBuf);

    impl Tree {
        fn new(name: &str, files: &[(&str, &str)]) -> Tree {
            let root = std::env::temp_dir().join(format!("larp-src-hash-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let tree = Tree(root);
            for (file, text) in files {
                tree.write(file, text);
            }
            tree
        }

        fn write(&self, file: &str, text: &str) {
            let path = self.0.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }

        fn digest(&self) -> String {
            digest(&self.0, &keyed_files(&self.0).unwrap()).unwrap()
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_modules_a_test_build_alone_compiles_are_left_out() {
        let lib = "pub mod a;\n#[cfg(test)]\nmod t;\n#[cfg(all(test, windows))]\nmod w;\n\
                   #[cfg(any(feature = \"x\", test))]\nmod x;\n#[cfg(not(test))]\nmod n;\n\
                   #[cfg(test)]\nmod both;\n#[cfg(any(test, all(test, unix)))]\n#[path = \"emit/p.rs\"]\nmod p;\n";
        let a = "#[cfg(test)]\nmod inner;\n#[path = \"both.rs\"]\nmod again;\n";
        let files = [
            ("src/lib.rs", lib),
            ("src/a.rs", a),
            ("src/a/inner.rs", "fn i() {}"),
            ("src/t.rs", "fn t() {}"),
            ("src/w.rs", "fn w() {}"),
            ("src/x.rs", "fn x() {}"),
            ("src/n.rs", "fn n() {}"),
            ("src/both.rs", "fn b() {}"),
            ("src/emit/p.rs", "fn p() {}"),
        ];
        let tree = Tree::new("modules", &files);
        let kept = names(&keyed_files(&tree.0).unwrap());
        assert_eq!(kept, ["src/a.rs", "src/both.rs", "src/lib.rs", "src/n.rs", "src/x.rs"]);
        let before = tree.digest();
        for (file, text) in [("src/t.rs", "fn t() { 1; }"), ("src/w.rs", ""), ("src/a/inner.rs", "x"), ("src/emit/p.rs", "")] {
            tree.write(file, text);
            assert_eq!(tree.digest(), before, "{file}");
        }
        for (file, text) in [("src/x.rs", "fn x() { 1; }"), ("src/both.rs", "fn b() { 1; }"), ("src/n.rs", "")] {
            tree.write(file, text);
            assert_ne!(tree.digest(), before, "{file}");
        }
    }

    /// The macros that read a file into the code read only the rules' data
    /// files, which each program's key takes by value: no file left out of the
    /// key (rules' data, test-only modules) reaches the translator another way.
    #[test]
    fn included_files_are_the_rules_data_alone() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        for file in keyed_files(root).unwrap() {
            let text = std::fs::read_to_string(root.join(&file)).unwrap();
            let name = file.to_string_lossy().replace('\\', "/");
            for (at, _) in text.match_indices("include") {
                let rest = &text[at..];
                let Some(arg) = ["include!(\"", "include_str!(\"", "include_bytes!(\""].iter().find_map(|m| rest.strip_prefix(m)) else {
                    continue;
                };
                let target = &arg[..arg.find('"').unwrap()];
                let allowed = (name == "src/emit/by_hash.rs" && target.starts_with("by_hash/"))
                    || (name == "src/emit/sites.rs" && target == "sites/table.rs");
                assert!(allowed, "{name} includes {target}");
            }
        }
    }

    const CODE: &str = "pub fn f(a: u32) -> u32 {\n    a + 1\n}\n";

    #[test]
    fn comments_doc_comments_and_layout_do_not_count() {
        let commented = "//! The module.\n\n/// Adds one.\npub fn f(a: u32) -> u32 { // here\n    /* the sum */ a\n        + 1\n}\n";
        assert_eq!(canonical(commented).unwrap(), canonical(CODE).unwrap());
    }

    #[test]
    fn test_only_items_do_not_count() {
        let tested = format!(
            "{CODE}#[cfg(test)]\nmod tests {{\n    #[test]\n    fn t() {{ assert_eq!(super::f(1), 2); }}\n}}\n\
             #[cfg(test)]\nconst N: usize = 3;\nstruct S;\nimpl S {{\n    #[cfg(test)]\n    fn only_in_tests() {{}}\n}}\n"
        );
        let plain = format!("{CODE}struct S;\nimpl S {{}}\n");
        assert_eq!(canonical(&tested).unwrap(), canonical(&plain).unwrap());
    }

    #[test]
    fn code_counts() {
        let base = canonical(CODE).unwrap();
        assert_ne!(canonical("pub fn f(a: u32) -> u32 {\n    a + 2\n}\n").unwrap(), base);
        assert_ne!(canonical("pub fn f(a: u32) -> u32 {\n    a - 1\n}\n").unwrap(), base);
        assert_ne!(canonical("pub fn g(a: u32) -> u32 {\n    a + 1\n}\n").unwrap(), base);
        assert_ne!(canonical("fn h(a: &mut u32) { *a += 1; }").unwrap(), canonical("fn h(a: &mut u32) { *a -= 1; }").unwrap());
        // A string's contents count, a doc comment's do not.
        assert_ne!(canonical("const S: &str = \"a\";").unwrap(), canonical("const S: &str = \"b\";").unwrap());
        assert_eq!(canonical("/// a\nconst S: u8 = 1;").unwrap(), canonical("/// b\nconst S: u8 = 1;").unwrap());
    }

    #[test]
    fn conditions_that_hold_in_test_builds_alone_do_not_count() {
        let plain = canonical("fn f() {}\n").unwrap();
        for test_only in ["all(test, windows)", "all(windows, all(test))", "any(test, all(test, unix))"] {
            assert_eq!(canonical(&format!("fn f() {{}}\n#[cfg({test_only})]\nfn g() {{}}\n")).unwrap(), plain, "{test_only}");
        }
        for other in ["not(test)", "any(test, windows)", "any()", "all()", "feature = \"test\"", "windows"] {
            assert_ne!(canonical(&format!("fn f() {{}}\n#[cfg({other})]\nfn g() {{}}\n")).unwrap(), plain, "{other}");
        }
        assert_ne!(canonical("fn f() {}\n#[cfg_attr(test, allow(dead_code))]\nfn g() {}\n").unwrap(), plain);
    }

    /// Every file the key is made of parses (one that did not would go in
    /// as its text, `digest`, and a comment in it would count). The rules'
    /// data files are expressions `include!`d where they are read, not files.
    #[test]
    fn every_keyed_file_parses() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = keyed_files(root).unwrap();
        for file in &files {
            let text = std::fs::read_to_string(root.join(file)).unwrap();
            assert!(canonical(&text).is_ok(), "{} does not parse", file.display());
        }
        assert!(files.len() > 30, "{} files", files.len());
        assert_eq!(super::SOURCES.len(), 64);
        assert_eq!(super::SOURCE_FILES.parse::<usize>().unwrap(), files.len());
    }
}

