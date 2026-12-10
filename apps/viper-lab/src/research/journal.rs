//! The knowledge base: `journal.jsonl`, one `viper.research/1` line per event, appended and
//! never rewritten. A session line says what the inputs were; a start line is written before
//! an action runs and an outcome line when it ends, so a start without its outcome is an
//! interrupted item, run again first. An outcome is reused only under its own key, which
//! carries the digests of every input its kind depends on: a changed input is a new key, and
//! the old outcome is reported as invalidated, never taken.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::item::{Item, Kind};

pub const SCHEMA: &str = "viper.research/1";
pub const FILE: &str = "journal.jsonl";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// Ran to its end; `paid` says whether it found what its kind looks for.
    Done,
    /// The tool ran and said no (a test failed, a gate was rejected): a finding.
    Failed,
    Timeout,
    Crashed,
    /// Could not run (no z3, a build that failed): not the item's fault, never learned from.
    Error,
    /// Written into the plan for Codex.
    Planned,
    /// Left to a person.
    Human,
}

impl Status {
    /// An outcome that stands for its key: not run again under the same inputs.
    pub fn settled(self) -> bool {
        matches!(
            self,
            Status::Done | Status::Failed | Status::Planned | Status::Human
        )
    }

    /// An outcome the priors learn from.
    pub fn learned(self) -> bool {
        matches!(
            self,
            Status::Done | Status::Failed | Status::Timeout | Status::Crashed
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Outcome {
    pub session: String,
    pub item: String,
    pub key: String,
    pub kind: Kind,
    pub family: String,
    pub subject: String,
    pub inputs: BTreeMap<String, String>,
    pub status: Status,
    pub paid: bool,
    pub seconds: f64,
    pub units: f64,
    pub solver_calls: u64,
    #[serde(default)]
    pub found: Vec<String>,
    #[serde(default)]
    pub artefacts: Vec<String>,
    #[serde(default)]
    pub note: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Budget {
    pub seconds: f64,
    pub solver_calls: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Event {
    Session {
        session: String,
        at: String,
        commit: String,
        inputs: BTreeMap<String, String>,
        versions: BTreeMap<String, String>,
        budget: Budget,
    },
    Start {
        session: String,
        item: String,
        key: String,
        at: String,
    },
    Outcome(Outcome),
    End {
        session: String,
        at: String,
        seconds: f64,
        solver_calls: u64,
    },
}

#[derive(Serialize, Deserialize)]
struct Line {
    schema: String,
    #[serde(flatten)]
    event: Event,
}

pub struct Journal {
    path: PathBuf,
    pub events: Vec<Event>,
    /// Lines that are no `viper.research/1` event: another schema, or a write cut short.
    pub unread: usize,
}

impl Journal {
    pub fn open(dir: &Path) -> Result<Journal> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let mut events = Vec::new();
        let mut unread = 0;
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str::<Line>(line) {
                Ok(l) if l.schema == SCHEMA => events.push(l.event),
                _ => unread += 1,
            }
        }
        Ok(Journal {
            path,
            events,
            unread,
        })
    }

    pub fn append(&mut self, event: Event) -> Result<()> {
        let line = Line {
            schema: SCHEMA.to_owned(),
            event,
        };
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .with_context(|| format!("opening {}", self.path.display()))?;
        writeln!(f, "{}", serde_json::to_string(&line)?)?;
        self.events.push(line.event);
        Ok(())
    }

    pub fn outcomes(&self) -> impl Iterator<Item = &Outcome> {
        self.events.iter().filter_map(|e| match e {
            Event::Outcome(o) => Some(o),
            _ => None,
        })
    }

    /// The last outcome that stands for `key`.
    pub fn settled(&self, key: &str) -> Option<&Outcome> {
        self.outcomes()
            .filter(|o| o.key == key && o.status.settled())
            .last()
    }

    /// The last outcome of an item, under any key.
    pub fn latest(&self, item: &str) -> Option<&Outcome> {
        self.outcomes().filter(|o| o.item == item).last()
    }

    /// Items started and never ended: the loop was stopped while they ran.
    pub fn interrupted(&self) -> BTreeSet<String> {
        let mut open = BTreeSet::new();
        for e in &self.events {
            match e {
                Event::Start { item, key, .. } => {
                    open.insert((item.clone(), key.clone()));
                }
                Event::Outcome(o) => {
                    open.remove(&(o.item.clone(), o.key.clone()));
                }
                _ => {}
            }
        }
        open.into_iter().map(|(item, _)| item).collect()
    }

    /// The id and inputs of the last session other than `session`.
    pub fn previous_session(&self, session: &str) -> Option<(String, BTreeMap<String, String>)> {
        self.events.iter().rev().find_map(|e| match e {
            Event::Session {
                session: s, inputs, ..
            } if s != session => Some((s.clone(), inputs.clone())),
            _ => None,
        })
    }
}

/// An item whose last outcome was under other inputs, and the groups that changed.
#[derive(Debug, Clone, Serialize)]
pub struct Invalidated {
    pub item: String,
    pub was: String,
    pub changed: Vec<String>,
}

pub fn invalidated(journal: &Journal, items: &[Item]) -> Vec<Invalidated> {
    items
        .iter()
        .filter_map(|item| {
            let last = journal.latest(&item.id)?;
            if last.key == item.key || !last.status.settled() {
                return None;
            }
            Some(Invalidated {
                item: item.id.clone(),
                was: last.key.clone(),
                changed: super::inputs::changed(&last.inputs, &item.inputs),
            })
        })
        .collect()
}

pub(crate) use crate::results::plan::now;
