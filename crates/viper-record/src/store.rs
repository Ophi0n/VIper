//! The JSON Lines store: records appended one a line to `.jsonl` files and
//! read back from files or whole folders. A line that is not a record of a
//! known schema is reported with its file and line, never dropped silently;
//! a run or a comparison seen twice (same id) is counted once.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::schema::{Bench, Comparison, Plan, Record, Run, TaskDone};

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub file: PathBuf,
    pub line: usize,
    pub error: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}:{}: {}", self.file.display(), self.line, self.error)
    }
}

#[derive(Debug, Default)]
pub struct Loaded {
    pub benches: Vec<Bench>,
    pub runs: Vec<Run>,
    pub comparisons: Vec<Comparison>,
    pub plans: Vec<Plan>,
    pub journal: Vec<TaskDone>,
    pub problems: Vec<Problem>,
    /// Records left out because the same one was read before.
    pub duplicates: usize,
    seen: HashSet<String>,
}

impl Loaded {
    fn first(&mut self, id: &str) -> bool {
        let new = self.seen.insert(id.to_owned());
        self.duplicates += usize::from(!new);
        new
    }

    fn add(&mut self, record: Record, file: &Path, line: usize) {
        match record {
            Record::Run(run) => {
                if self.first(&run.run_id) {
                    self.runs.push(*run);
                }
            }
            Record::Comparison(comparison) => {
                if self.first(&comparison.comparison_id) {
                    self.comparisons.push(*comparison);
                }
            }
            Record::Bench(bench) => self.add_bench(bench, file, line),
            Record::Plan(plan) => self.plans.push(*plan),
            Record::Task(task) => self.journal.push(task),
        }
    }

    fn add_bench(&mut self, bench: Bench, file: &Path, line: usize) {
        let Some(known) = self.bench(&bench.id, bench.version) else {
            self.benches.push(bench);
            return;
        };
        if *known == bench {
            self.duplicates += 1;
            return;
        }
        self.problems.push(Problem {
            file: file.to_owned(),
            line,
            error: format!(
                "{}@{} defined again, differently: a changed bench needs a new version",
                bench.id, bench.version
            ),
        });
    }

    fn read_file(&mut self, file: &Path) -> Result<()> {
        let text =
            fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match Record::parse(line) {
                Ok(record) => self.add(record, file, n + 1),
                Err(error) => self.problems.push(Problem {
                    file: file.to_owned(),
                    line: n + 1,
                    error: format!("{error:#}"),
                }),
            }
        }
        Ok(())
    }

    /// The definition of a bench at a version, if one was read.
    pub fn bench(&self, id: &str, version: u32) -> Option<&Bench> {
        self.benches
            .iter()
            .find(|b| b.id == id && b.version == version)
    }
}

/// Every `.jsonl` file under `dir`, in path order.
fn jsonl_files(dir: &Path, found: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<std::io::Result<_>>()?;
    entries.sort();
    for path in entries {
        if path.is_dir() {
            jsonl_files(&path, found)?;
        } else if path.extension().is_some_and(|e| e == "jsonl") {
            found.push(path);
        }
    }
    Ok(())
}

/// The records of files and folders (their `.jsonl` files, recursively).
pub fn read(paths: &[PathBuf]) -> Result<Loaded> {
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            jsonl_files(path, &mut files)?;
        } else {
            files.push(path.clone());
        }
    }
    let mut loaded = Loaded::default();
    for file in &files {
        loaded.read_file(file)?;
    }
    Ok(loaded)
}

/// Appends the records to `path`, one a line, making its folder if needed.
pub fn append(path: &Path, records: &[Record]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let text: String = records.iter().map(|r| r.line() + "\n").collect();
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

/// The identity a store deduplicates a record by.
fn identity(record: &Record) -> Option<&str> {
    match record {
        Record::Run(run) => Some(&run.run_id),
        Record::Comparison(comparison) => Some(&comparison.comparison_id),
        _ => None,
    }
}

/// Appends the records `path` does not hold yet; how many were new.
pub fn append_new(path: &Path, records: &[Record]) -> Result<usize> {
    let mut held = if path.exists() {
        read(&[path.to_owned()])?
    } else {
        Loaded::default()
    };
    let new: Vec<Record> = records
        .iter()
        .filter(|record| match (identity(record), record) {
            (Some(id), _) => held.seen.insert(id.to_owned()),
            (None, Record::Bench(bench)) => held.bench(&bench.id, bench.version) != Some(bench),
            _ => true,
        })
        .cloned()
        .collect();
    append(path, &new)?;
    Ok(new.len())
}
