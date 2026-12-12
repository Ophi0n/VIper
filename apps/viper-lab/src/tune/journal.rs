//! The journal: `journal.jsonl`, records appended one a line as evaluations end and
//! never rewritten. Opening it reads every line back into an index by key, so an
//! interrupted run resumes where it stopped. A translation is reused only when the
//! translator that made it is this one (`viper_capture::shader::sources()`, the `diagnostics`
//! build or not): the others are counted and said, never taken.

use std::collections::{BTreeMap, HashMap};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};

use super::eval::Fidelity;
use super::record::Entry;

pub const FILE: &str = "journal.jsonl";

/// Whether this build of the translator reads `LARP_SHADER_LOOP_LIMIT`: only the
/// `diagnostics` build does, and its translations differ.
pub fn diagnostics() -> bool {
    let vars = |name: &str| (name == "LARP_SHADER_LOOP_LIMIT").then(|| "256".to_owned());
    let options = larp_shader::emit::Options::from_vars(vars, Default::default());
    options
        .settings()
        .contains(&("LARP_SHADER_LOOP_LIMIT", "256".to_owned()))
}

/// What the translations of this process depend on besides the program and the
/// options, as `toolchain` entries.
pub fn translator() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("translator".to_owned(), viper_capture::shader::sources().to_owned()),
        (
            "translator_diagnostics".to_owned(),
            u8::from(diagnostics()).to_string(),
        ),
    ])
}

/// The key of a translation: fidelity, program, options (the first 16 digits of their
/// digest), the by-hash rules that apply to the program (`emit::rules_for`), and what
/// the statistics assume.
pub fn translation_key(
    fidelity: Fidelity,
    program: &str,
    options: &str,
    rules: &str,
    assumed: &str,
) -> String {
    let options = &options[..options.len().min(16)];
    format!("{} {program} {options} {rules} {assumed}", fidelity.name())
}

/// The key of a compilation: the DXIL and the compiler's toolchain entries.
pub fn compile_key(dxil: &str, toolchain: &BTreeMap<String, String>) -> String {
    let tool: Vec<String> = toolchain.iter().map(|(k, v)| format!("{k}={v}")).collect();
    format!("l2 {dxil} {}", tool.join(" "))
}

pub struct Journal {
    path: PathBuf,
    state: Mutex<(File, HashMap<String, Entry>)>,
    /// Translations of another translator, by its digest: never reused.
    pub stale: BTreeMap<String, usize>,
    /// Lines that are no record: an interrupted write, or another tool's line.
    pub unread: usize,
}

impl Journal {
    pub fn open(dir: &Path) -> Result<Journal> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .with_context(|| format!("opening {}", path.display()))?;
        let mut text = String::new();
        file.read_to_string(&mut text)?;
        if !text.is_empty() && !text.ends_with('\n') {
            file.write_all(b"\n")?;
        }
        let current = translator();
        let mut done = HashMap::new();
        let mut stale = BTreeMap::new();
        let mut unread = 0;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let Some(Ok(entry)) = Entry::parse(line) else {
                unread += 1;
                continue;
            };
            let translation = entry.fidelity().is_some_and(|f| f < Fidelity::L2);
            let made_by = |k: &str| entry.toolchain(k) == current.get(k).map(String::as_str);
            if translation && !(made_by("translator") && made_by("translator_diagnostics")) {
                let by = entry.toolchain("translator").unwrap_or("?").to_owned();
                *stale.entry(by).or_default() += 1;
                continue;
            }
            done.insert(entry.keys.key.clone(), entry);
        }
        Ok(Journal {
            path,
            state: Mutex::new((file, done)),
            stale,
            unread,
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, (File, HashMap<String, Entry>)> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, key: &str) -> Option<Entry> {
        self.state().1.get(key).cloned()
    }

    /// Writes `entry` at the end of the file, then indexes it.
    pub fn append(&self, entry: Entry) -> Result<()> {
        let mut state = self.state();
        writeln!(state.0, "{}", entry.line())
            .with_context(|| format!("writing {}", self.path.display()))?;
        state.1.insert(entry.keys.key.clone(), entry);
        Ok(())
    }

    /// Every record indexed, by key.
    pub fn entries(&self) -> Vec<Entry> {
        let mut all: Vec<Entry> = self.state().1.values().cloned().collect();
        all.sort_by(|a, b| a.keys.key.cmp(&b.keys.key));
        all
    }

    /// What opening said, in a line; nothing when all was read and fresh.
    pub fn said(&self) -> Option<String> {
        let stale: usize = self.stale.values().sum();
        if stale == 0 && self.unread == 0 {
            return None;
        }
        let others: Vec<String> = self
            .stale
            .iter()
            .map(|(by, n)| format!("{n} of translator {}", &by[..by.len().min(16)]))
            .collect();
        Some(format!(
            "{}: {stale} translations of another translator not reused ({}), {} lines not read",
            self.path.display(),
            others.join(", "),
            self.unread
        ))
    }
}
