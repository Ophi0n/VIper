//! The held-out programs, against overfitting a few shaders: chosen by hash, so the
//! split stays when programs are added; near-duplicates (the same console instructions
//! but for registers and constants) fall on one side together; and every stratum
//! (stage, weight class) holds some. The held-out programs choose nothing: policies
//! and strategies are chosen on the others and judged on them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use larp_shader::gfx10;

use crate::dump::Program;
use crate::json::Json;

pub const FILE: &str = "programs.json";

/// What the tuner keeps of a program beside the journal.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub stage: String,
    /// The hash of its console mnemonics in order: near-duplicates share it.
    pub group: String,
    pub instructions: u64,
}

pub fn facts(p: &Program) -> Facts {
    let stage = p.key.rsplit('.').next().unwrap_or_default().to_owned();
    let Ok(code) = gfx10::decode(&p.native.code) else {
        return Facts {
            stage,
            group: p.key.clone(),
            instructions: 0,
        };
    };
    let names: Vec<&str> = code.iter().map(|i| i.name().unwrap_or("?")).collect();
    Facts {
        stage,
        group: blake3::hash(names.join(" ").as_bytes()).to_hex()[..16].to_owned(),
        instructions: names.len() as u64,
    }
}

/// `programs.json` of `dir`, by program.
pub fn read(dir: &Path) -> Result<BTreeMap<String, Facts>> {
    let path = dir.join(FILE);
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let doc = Json::parse(&text)?;
    let read = |entry: &Json| Facts {
        stage: entry.get("stage").str().unwrap_or("").to_owned(),
        group: entry.get("group").str().unwrap_or("").to_owned(),
        instructions: entry.get("instructions").num().unwrap_or(0.0) as u64,
    };
    Ok(doc
        .fields()
        .map(|(key, entry)| (key.to_owned(), read(entry)))
        .collect())
}

/// Adds `found` to `programs.json` of `dir`.
pub fn write(dir: &Path, found: BTreeMap<String, Facts>) -> Result<()> {
    let mut all = read(dir)?;
    all.extend(found);
    let entry = |f: &Facts| {
        Json::obj([
            ("stage", Json::from(f.stage.as_str())),
            ("group", Json::from(f.group.as_str())),
            ("instructions", Json::from(f.instructions)),
        ])
    };
    let doc = Json::Obj(all.iter().map(|(k, f)| (k.clone(), entry(f))).collect());
    std::fs::write(dir.join(FILE), doc.write())?;
    Ok(())
}

pub fn hash_of(text: &str) -> u64 {
    u64::from_be_bytes(
        blake3::hash(text.as_bytes()).as_bytes()[..8]
            .try_into()
            .expect("8 bytes"),
    )
}

/// A program's stratum: its stage and its weight class (the decile of its time in the
/// game among the timed programs, else the power of two of its console instructions).
fn stratum(key: &str, facts: &Facts, deciles: &BTreeMap<&str, usize>) -> String {
    match deciles.get(key) {
        Some(decile) => format!("{} time decile {}", facts.stage, decile + 1),
        None => format!(
            "{} untimed, 2^{} instructions",
            facts.stage,
            64 - facts.instructions.leading_zeros()
        ),
    }
}

#[derive(Debug, Default)]
pub struct Split {
    pub held_out: BTreeSet<String>,
    /// By stratum: programs, of them held out.
    pub strata: BTreeMap<String, [usize; 2]>,
}

/// One program in `every` held out, by the hash of its group; and in each stratum of
/// two groups or more that would have none, the group of the smallest hash.
pub fn split(
    programs: &BTreeMap<String, Facts>,
    times: &BTreeMap<String, f64>,
    every: u64,
) -> Split {
    let mut timed: Vec<(&str, f64)> = times
        .iter()
        .filter(|(k, _)| programs.contains_key(*k))
        .map(|(k, ms)| (k.as_str(), *ms))
        .collect();
    timed.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    let deciles: BTreeMap<&str, usize> = timed
        .iter()
        .enumerate()
        .map(|(n, (k, _))| (*k, n * 10 / timed.len()))
        .collect();
    let mut groups: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    for (key, facts) in programs {
        groups
            .entry(stratum(key, facts, &deciles))
            .or_default()
            .insert(&facts.group);
    }
    let out = |group: &str| every > 0 && hash_of(group).is_multiple_of(every);
    let mut held: BTreeSet<&str> = programs
        .values()
        .map(|f| f.group.as_str())
        .filter(|g| out(g))
        .collect();
    for members in groups.values() {
        if members.len() < 2 || members.iter().any(|g| held.contains(g)) {
            continue;
        }
        held.extend(members.iter().min_by_key(|g| hash_of(g)));
    }
    let mut found = Split::default();
    for (key, facts) in programs {
        let is_out = held.contains(facts.group.as_str());
        let row = found
            .strata
            .entry(stratum(key, facts, &deciles))
            .or_default();
        row[0] += 1;
        row[1] += usize::from(is_out);
        if is_out {
            found.held_out.insert(key.clone());
        }
    }
    found
}
