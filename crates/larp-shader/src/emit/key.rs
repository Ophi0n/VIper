//! What the shader cache keys a translation on in place of the translator's
//! sources ([`crate::SOURCES`]): the output this very build makes of the
//! program on this host, as a manifest in the cache folder names it
//! ([`Manifest`], [`FILE`]).
//!
//! The manifest tool (larp-gpu's `shader_manifest`, `larp shader-manifest`)
//! translates every program of the title's corpus with the settings the game
//! last ran with ([`HostRecord`], [`HOST_FILE`]) and writes the digest of
//! each entry the cache keeps ([`output_digest`]). Where the manifest stands
//! for the build and the host's settings ([`Manifest::check`]), the cache
//! keys a listed program's entry on that digest ([`by_output`]) and checks
//! what it reads against it; every other program keys on the sources as
//! before. A change to the translator that leaves a program's output as it
//! was keeps its entry; one that changes it changes its key: the next start
//! translates again only the programs whose output changed.

use std::collections::BTreeMap;

use super::HostModel;

/// The manifest's name in the cache folder.
pub const FILE: &str = "translation-manifest.txt";

/// The name, in the cache folder, of what the game told the translator of
/// its host ([`HostRecord`]).
pub const HOST_FILE: &str = "translation-host.txt";

/// Whether this build of the translator has its diagnostics, which change
/// some programs' output (`emit::differs_by_diagnostics`).
pub const DIAGNOSTICS: bool = cfg!(feature = "diagnostics");

/// The entries the cache keeps of a program: its translation and its quad
/// mask variant's (larp-gpu `shader_cache::ENTRIES`).
pub const ENTRIES: usize = 2;

/// An entry's output as a manifest names it ([`output_digest`]).
pub type Digest = [u8; 16];

/// What a manifest says: the build and the host's settings it was made
/// with, and each program's outputs there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    /// [`crate::SOURCES`] of the build that made it.
    pub sources: String,
    /// larp-gpu's `shader_cache.rs` digest (the entries' encoding).
    pub cache_source: String,
    /// [`DIAGNOSTICS`] of that build.
    pub diagnostics: Option<bool>,
    /// The digest of the settings the translation read (larp-gpu
    /// `shader_cache::host_signature`).
    pub signature: String,
    /// By program hash (`emit::program_hash`).
    pub programs: BTreeMap<u64, Verified>,
}

/// A program's outputs as the tool made them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verified {
    /// The settings of the program's own the tool translated it with
    /// (larp-gpu `shader_cache::per_program`).
    pub per_program: u8,
    /// Each entry's output; none where it did not translate.
    pub outputs: [Option<Digest>; ENTRIES],
}

impl Manifest {
    /// Reads a manifest's text; a line it does not read is passed over, so a
    /// damaged manifest verifies nothing more.
    pub fn parse(text: &str) -> Manifest {
        let mut m = Manifest::default();
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            match line.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["sources", v] => m.sources = (*v).to_owned(),
                ["cache_source", v] => m.cache_source = (*v).to_owned(),
                ["diagnostics", "0"] => m.diagnostics = Some(false),
                ["diagnostics", "1"] => m.diagnostics = Some(true),
                ["signature", v] => m.signature = (*v).to_owned(),
                ["p", program, per_program, outputs @ ..] if outputs.len() == ENTRIES => {
                    let (Some(program), Ok(per_program)) = (program_of(program), per_program.parse()) else { continue };
                    let Some(outputs) = outputs_of(outputs) else { continue };
                    m.programs.insert(program, Verified { per_program, outputs });
                }
                _ => {}
            }
        }
        m
    }

    /// The manifest's text ([`Manifest::parse`] reads it back).
    pub fn render(&self) -> String {
        let mut out = String::from(
            "# The shader cache's translation manifest (larp-shader emit::key), written by `larp shader-manifest`\n\
             # from this folder's corpus and translation-host.txt; never by hand.\n",
        );
        out.push_str(&format!("sources {}\ncache_source {}\n", self.sources, self.cache_source));
        if let Some(on) = self.diagnostics {
            out.push_str(&format!("diagnostics {}\n", u8::from(on)));
        }
        out.push_str(&format!("signature {}\n", self.signature));
        for (program, v) in &self.programs {
            let outputs: Vec<String> = v.outputs.iter().map(|o| o.map_or("-".to_owned(), |d| hex(&d))).collect();
            out.push_str(&format!("p {program:016x} {} {}\n", v.per_program, outputs.join(" ")));
        }
        out
    }

    /// Why the manifest does not stand for this build and these settings,
    /// if it does not.
    pub fn check(&self, sources: &str, cache_source: &str, diagnostics: bool, signature: &str) -> Result<(), &'static str> {
        if self.sources != sources {
            return Err("the manifest is for another build of the translator");
        }
        if self.cache_source != cache_source {
            return Err("the manifest is for another shader_cache.rs (the entries' encoding)");
        }
        if self.diagnostics != Some(diagnostics) {
            return Err("the manifest is for a build with other diagnostics");
        }
        if self.signature != signature {
            return Err("the manifest is for other translation settings (switches or host)");
        }
        if self.programs.is_empty() {
            return Err("the manifest names no program");
        }
        Ok(())
    }

    /// The output the manifest names for `entry` of `program`, translated
    /// with the settings of its own `per_program`.
    pub fn expected(&self, program: u64, per_program: u8, entry: usize) -> Option<Digest> {
        let verified = self.programs.get(&program)?;
        if verified.per_program != per_program {
            return None;
        }
        *verified.outputs.get(entry)?
    }
}

/// The digest of an entry's bytes, as a manifest names it: the first 16
/// bytes of their BLAKE3.
pub fn output_digest(bytes: &[u8]) -> Digest {
    let mut digest = [0; 16];
    digest.copy_from_slice(&blake3::hash(bytes).as_bytes()[..16]);
    digest
}

/// The translator part of the key of an entry a manifest names the output
/// of: the host's settings (`signature`) and that output.
pub fn by_output(signature: &str, output: &Digest) -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(b"translator by the output a manifest names\0");
    hash.update(&(signature.len() as u64).to_le_bytes());
    hash.update(signature.as_bytes());
    hash.update(output);
    *hash.finalize().as_bytes()
}

fn hex(digest: &Digest) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn program_of(hex: &str) -> Option<u64> {
    let digits = hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    digits.then(|| u64::from_str_radix(hex, 16).ok()).flatten()
}

fn digest_of(hex: &str) -> Option<Digest> {
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut digest = [0; 16];
    for (at, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).ok()?;
    }
    Some(digest)
}

fn outputs_of(words: &[&str]) -> Option<[Option<Digest>; ENTRIES]> {
    let mut outputs = [None; ENTRIES];
    for (output, word) in outputs.iter_mut().zip(words) {
        *output = match *word {
            "-" => None,
            hex => Some(digest_of(hex)?),
        };
    }
    Some(outputs)
}

/// What the game told the translator of its host at its first translation
/// ([`HOST_FILE`]), for the manifest tool to translate as the game does:
/// the host model's values but the learned list (the tool reads it from the
/// cache folder, as the game does), the switches set, where the corpus is,
/// and the settings' digest with the encoding of the build that wrote it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostRecord {
    pub cache_source: String,
    pub signature: String,
    /// The title's `created-shaders.bin`.
    pub corpus: String,
    pub host: HostModel,
    /// Each of [`crate::SWITCHES`] set, with its value.
    pub switches: Vec<(String, String)>,
}

impl HostRecord {
    /// Reads a record; `None` if a line does not read or a value is missing.
    pub fn parse(text: &str) -> Option<HostRecord> {
        let mut fields = BTreeMap::new();
        let mut switches = Vec::new();
        for line in text.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let (key, value) = line.split_once(' ')?;
            if key == "switch" {
                let (name, value) = value.split_once('=')?;
                switches.push((name.to_owned(), value.to_owned()));
            } else {
                fields.insert(key, value);
            }
        }
        let field = |name: &str| fields.get(name).map(|v| (*v).to_owned());
        let flag = |name: &str| match fields.get(name) {
            Some(&"0") => Some(false),
            Some(&"1") => Some(true),
            _ => None,
        };
        let number = |name: &str| fields.get(name)?.parse().ok();
        let host = HostModel {
            amd: flag("host.amd")?,
            rdna2: flag("host.rdna2")?,
            rdna4: flag("host.rdna4")?,
            max_wave: number("host.max_wave")?,
            view_heap_limit: number("host.view_heap_limit")?,
            view_title_limit: number("host.view_title_limit")?,
            native_half: flag("host.native_half")?,
            native_half_ops: flag("host.native_half_ops")?,
            native_min_max: flag("host.native_min_max")?,
            learned_no_live_quads: Vec::new(),
        };
        Some(HostRecord {
            cache_source: field("cache_source")?,
            signature: field("signature")?,
            corpus: field("corpus")?,
            host,
            switches,
        })
    }

    /// The record's text ([`HostRecord::parse`] reads it back).
    pub fn render(&self) -> String {
        let h = &self.host;
        let flag = |on: bool| u8::from(on).to_string();
        let lines = [
            ("cache_source", self.cache_source.clone()),
            ("signature", self.signature.clone()),
            ("corpus", self.corpus.clone()),
            ("host.amd", flag(h.amd)),
            ("host.rdna2", flag(h.rdna2)),
            ("host.rdna4", flag(h.rdna4)),
            ("host.max_wave", h.max_wave.to_string()),
            ("host.view_heap_limit", h.view_heap_limit.to_string()),
            ("host.view_title_limit", h.view_title_limit.to_string()),
            ("host.native_half", flag(h.native_half)),
            ("host.native_half_ops", flag(h.native_half_ops)),
            ("host.native_min_max", flag(h.native_min_max)),
        ];
        let mut out = String::from("# What the game told the translator of this PC, for `larp shader-manifest`; never by hand.\n");
        for (key, value) in lines {
            out.push_str(&format!("{key} {value}\n"));
        }
        for (name, value) in &self.switches {
            out.push_str(&format!("switch {name}={value}\n"));
        }
        out
    }
}

/// The switches of [`crate::SWITCHES`] that `var` gives a value, as the
/// shader cache's key takes them (larp-gpu `shader_cache::host_values`):
/// `NAME=VALUE` and a zero byte for each switch set, in the list's order,
/// then a zero byte. A switch unset adds nothing, so one added to the list
/// changes no key while it is unset; set to the empty value it is there.
/// Not `LARP_AMD_WIDEN`: each program's key takes whether it widens.
pub fn hash_switches(hash: &mut blake3::Hasher, var: impl Fn(&str) -> Option<std::ffi::OsString>) {
    hash_set(hash, crate::SWITCHES, var);
}

fn hash_set(hash: &mut blake3::Hasher, names: &[&str], var: impl Fn(&str) -> Option<std::ffi::OsString>) {
    for &name in names.iter().filter(|&&name| name != "LARP_AMD_WIDEN") {
        let Some(value) = var(name) else { continue };
        hash.update(name.as_bytes());
        hash.update(b"=");
        hash.update(value.as_encoded_bytes());
        hash.update(&[0]);
    }
    hash.update(&[0]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const D1: Digest = [1; 16];
    const D2: Digest = [2; 16];

    fn manifest() -> Manifest {
        let mut programs = BTreeMap::new();
        programs.insert(0x39f0_e9ae_b156_a61c, Verified { per_program: 0, outputs: [Some(D1), Some(D2)] });
        programs.insert(0x0000_0000_0000_00ff, Verified { per_program: 2, outputs: [Some(D2), None] });
        Manifest {
            sources: "src".into(),
            cache_source: "cache".into(),
            diagnostics: Some(false),
            signature: "sig".into(),
            programs,
        }
    }

    #[test]
    fn a_manifest_reads_back_what_it_wrote() {
        let m = manifest();
        assert_eq!(Manifest::parse(&m.render()), m);
        let with = Manifest { diagnostics: Some(true), ..manifest() };
        assert_eq!(Manifest::parse(&with.render()), with);
        assert!(m.render().contains(&format!("p 00000000000000ff 2 {} -\n", "02".repeat(16))));
    }

    #[test]
    fn a_line_that_does_not_read_verifies_nothing() {
        let good = format!("p 39f0e9aeb156a61c 0 {} -", "01".repeat(16));
        assert_eq!(Manifest::parse(&good).programs.len(), 1);
        for bad in [
            format!("p 39f0e9aeb156a61 0 {} -", "01".repeat(16)),
            format!("p +9f0e9aeb156a61c 0 {} -", "01".repeat(16)),
            format!("p 39f0e9aeb156a61c x {} -", "01".repeat(16)),
            format!("p 39f0e9aeb156a61c 0 {}", "01".repeat(16)),
            format!("p 39f0e9aeb156a61c 0 {} - -", "01".repeat(16)),
            format!("p 39f0e9aeb156a61c 0 {} -", "01".repeat(15)),
            format!("p 39f0e9aeb156a61c 0 +{} -", "1".repeat(31)),
            format!("p 39f0e9aeb156a61c 256 {} -", "01".repeat(16)),
        ] {
            assert!(Manifest::parse(&bad).programs.is_empty(), "{bad}");
        }
        assert_eq!(Manifest::parse("diagnostics 2").diagnostics, None);
    }

    #[test]
    fn a_manifest_stands_only_for_its_build_and_settings() {
        let m = manifest();
        assert_eq!(m.check("src", "cache", false, "sig"), Ok(()));
        for (sources, cache, diagnostics, signature) in [
            ("other", "cache", false, "sig"),
            ("src", "other", false, "sig"),
            ("src", "cache", true, "sig"),
            ("src", "cache", false, "other"),
        ] {
            assert!(m.check(sources, cache, diagnostics, signature).is_err(), "{sources} {cache} {diagnostics} {signature}");
        }
        assert!(Manifest { diagnostics: None, ..manifest() }.check("src", "cache", false, "sig").is_err());
        assert!(Manifest { programs: BTreeMap::new(), ..manifest() }.check("src", "cache", false, "sig").is_err());
        assert!(Manifest::default().check("", "", false, "").is_err());
    }

    #[test]
    fn an_entry_is_named_only_for_the_settings_of_its_own_it_was_made_with() {
        let m = manifest();
        assert_eq!(m.expected(0x39f0_e9ae_b156_a61c, 0, 0), Some(D1));
        assert_eq!(m.expected(0x39f0_e9ae_b156_a61c, 0, 1), Some(D2));
        assert_eq!(m.expected(0x39f0_e9ae_b156_a61c, 1, 0), None, "learned since");
        assert_eq!(m.expected(0x39f0_e9ae_b156_a61c, 2, 0), None, "widened since");
        assert_eq!(m.expected(0x39f0_e9ae_b156_a61c, 0, ENTRIES), None);
        assert_eq!(m.expected(0xff, 2, 0), Some(D2));
        assert_eq!(m.expected(0xff, 2, 1), None, "did not translate");
        assert_eq!(m.expected(0x3e28_ebd6_128b_d351, 0, 0), None, "not in the corpus");
    }

    #[test]
    fn the_key_by_output_changes_with_the_output_and_the_settings_alone() {
        let key = by_output("sig", &D1);
        assert_eq!(by_output("sig", &D1), key);
        assert_ne!(by_output("sig", &D2), key);
        assert_ne!(by_output("other", &D1), key);
        assert_eq!(output_digest(b"entry")[..], blake3::hash(b"entry").as_bytes()[..16]);
        assert_ne!(output_digest(b"entry"), output_digest(b"entry "));
    }

    fn record() -> HostRecord {
        let host = HostModel {
            amd: true,
            rdna2: true,
            rdna4: false,
            max_wave: 64,
            view_heap_limit: 999_999,
            view_title_limit: 606_782,
            native_half: false,
            native_half_ops: true,
            native_min_max: false,
            learned_no_live_quads: Vec::new(),
        };
        HostRecord {
            cache_source: "cache".into(),
            signature: "sig".into(),
            corpus: "C:\\Larp A\\cache\\pipelines\\created-shaders.bin".into(),
            host,
            switches: vec![("LARP_AMD_WIDEN".into(), "all".into()), ("LARP_SHADER_OPT".into(), "a=b c".into())],
        }
    }

    #[test]
    fn a_host_record_reads_back_what_it_wrote() {
        let r = record();
        assert_eq!(HostRecord::parse(&r.render()), Some(r.clone()));
        assert_eq!(HostRecord::parse(&r.render().replace('\n', "\r\n")), Some(r.clone()));
        let none = HostRecord { switches: Vec::new(), ..record() };
        assert_eq!(HostRecord::parse(&none.render()), Some(none));
        for missing in ["cache_source", "signature", "corpus", "host.amd", "host.max_wave", "host.native_min_max"] {
            let text: String = r.render().lines().filter(|l| !l.starts_with(missing)).map(|l| format!("{l}\n")).collect();
            assert_eq!(HostRecord::parse(&text), None, "{missing}");
        }
        assert_eq!(HostRecord::parse(&r.render().replace("host.amd 1", "host.amd yes")), None);
        assert_eq!(HostRecord::parse(&r.render().replace("switch LARP_AMD_WIDEN=all", "switch LARP_AMD_WIDEN")), None);
    }

    fn switches(names: &[&str], set: &[(&str, &str)]) -> blake3::Hash {
        let mut hash = blake3::Hasher::new();
        let var = |name: &str| set.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).into());
        hash_set(&mut hash, names, var);
        hash.finalize()
    }

    #[test]
    fn a_switch_is_keyed_only_when_set() {
        let none = switches(crate::SWITCHES, &[]);
        let mut seen = vec![none];
        for &name in crate::SWITCHES.iter().filter(|&&n| n != "LARP_AMD_WIDEN") {
            for value in ["1", "0", ""] {
                let one = switches(crate::SWITCHES, &[(name, value)]);
                assert!(!seen.contains(&one), "{name}={value}");
                seen.push(one);
            }
        }
        assert_eq!(switches(crate::SWITCHES, &[("LARP_AMD_WIDEN", "all")]), none);
        let added = [crate::SWITCHES, &["NEW_SWITCH"]].concat();
        assert_eq!(switches(&added, &[]), none, "a switch added unset changes no key");
        assert_eq!(switches(&added, &[("LARP_SHADER_OPT", "0")]), switches(crate::SWITCHES, &[("LARP_SHADER_OPT", "0")]));
        assert_ne!(switches(&added, &[("NEW_SWITCH", "1")]), none);
        let two = switches(crate::SWITCHES, &[("LARP_FMA_FORM", "fast"), ("LARP_SHADER_OPT", "0")]);
        assert_ne!(two, switches(crate::SWITCHES, &[("LARP_FMA_FORM", "fast")]));
        assert_ne!(two, switches(crate::SWITCHES, &[("LARP_FMA_FORM", "fastLARP_SHADER_OPT=0")]));
    }
}
