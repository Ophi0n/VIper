//! The variants of a package's console program: each point of `tune`'s exact space set
//! over the captured settings, translated in this process (`tune::eval` at L0), and for
//! each distinct DXIL the smallest change from the captured settings that makes it, as
//! the text `viper-probe replay --translate` takes.
//!
//! A lever at its default is unset (`NAME=`), any other set to its value, each written
//! only where the translator reads it otherwise than the captured settings
//! (`Options::changed`, `Options::changes_from`). The settings the game keeps for the
//! whole process are never changed. The captured settings must translate into the
//! package's own DXIL: otherwise the base is not what this build runs in the game, and no
//! comparison with it predicts anything.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use larp_shader::emit::{self, Options, stats};
use serde_json::{Value, json};
use viper_capture::{Package, shader};

use crate::dump;
use crate::json::Json;
use crate::translate::Variant;
use crate::tune::eval::{self, Fidelity};
use crate::tune::space::{Dim, Point, Space};

/// The settings `LARP_PROGRAM_OPTIONS` refuses to change for one program: the host binds
/// every program by them.
const OF_THE_PROCESS: [&str; 3] = [
    "host.view_heap_limit",
    "host.view_title_limit",
    "LARP_LOOP_REPORT",
];

/// A distinct DXIL of the space other than the base's.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The smallest change from the captured settings that makes it.
    pub settings: String,
    /// The switches it changes.
    pub changed: usize,
    pub dxil: String,
    pub dxil_bytes: usize,
    pub settings_digest: String,
    /// The points of the space that make it.
    pub points: usize,
}

#[derive(Debug)]
pub struct Variants {
    /// The console program's hash as the game knows it (`emit::program_hash`).
    pub program: String,
    pub base_dxil: String,
    pub points: usize,
    /// Distinct options translated.
    pub translations: usize,
    /// Points that make the base's DXIL.
    pub same_as_base: usize,
    /// Points left out because they widen every program (`LARP_AMD_WIDEN=all`).
    pub withheld: usize,
    pub found: Vec<Found>,
    /// Changes the translator refused or failed on, and why.
    pub infeasible: Vec<(String, String)>,
}

/// The changes from `captured` that set each searched switch as `point` does.
fn changes(space: &Space, point: &Point, captured: &Options) -> Vec<String> {
    let change = |(dim, &value): (&Dim, &usize)| {
        let set = if value == 0 {
            ""
        } else {
            dim.values[value].text
        };
        let pair = format!("{}={set}", dim.switch.name);
        let moved = captured.changed(&pair).ok()?;
        (!moved.changes_from(captured).is_empty()).then_some(pair)
    };
    let searched = (space.dims.iter().zip(point))
        .filter(|(dim, _)| !OF_THE_PROCESS.contains(&dim.switch.name));
    searched.filter_map(change).collect()
}

/// The text of `changes` as `--translate` takes it.
pub fn text(changes: &[String]) -> String {
    if changes.is_empty() {
        return "as-captured".to_owned();
    }
    changes.join(",")
}

/// `program` translated under `options` as `tune` translates at L0.
fn translate(program: &dump::Program, options: Options) -> (eval::Outcome, Vec<u8>) {
    let variant = Variant {
        name: None,
        options,
        assumed: stats::Assumptions {
            uniform_readonly_loads: false,
        },
        host: Json::Null,
        switches: Json::Null,
    };
    eval::translate(program, &variant, Fidelity::L0)
}

/// The package's console program, as the lab reads a dump's.
fn console(p: &Package) -> Result<dump::Program> {
    let blob = (p.manifest.translation.console.as_deref())
        .context("the package holds no console program to translate")?;
    let bytes = p.blob(blob).map_err(anyhow::Error::msg)?;
    dump::program(&p.dir, &bytes).context("the package's console program is no container")
}

/// The variants of `p`'s console program over the exact space; the points that widen
/// every program (`LARP_AMD_WIDEN=all`, never made a pipeline of on a card) only with
/// `widen_all`.
pub fn of(p: &Package, widen_all: bool) -> Result<Variants> {
    of_selected(p, widen_all, &[])
}

pub fn of_selected(p: &Package, widen_all: bool, selected: &[String]) -> Result<Variants> {
    let program = console(p)?;
    let hash = emit::program_hash(&program.container).context("no program hash")?;
    let t = &p.manifest.translation;
    let captured = shader::options(&t.settings);
    let base_dxil = viper_capture::hash(&p.blob(&t.dxil).map_err(anyhow::Error::msg)?);
    let (made, dxil) = translate(&program, captured.clone());
    ensure!(
        made.feasible(),
        "the captured settings do not translate here: {}",
        made.reason.unwrap_or_default()
    );
    ensure!(
        viper_capture::hash(&dxil) == base_dxil,
        "this build translates the captured settings into another DXIL than the package's: \
         capture with this build, or build the lab at the capture's commit"
    );
    let candidates: Vec<Vec<String>> = if selected.is_empty() {
        let amd = t.settings.get("host.amd").is_some_and(|v| v == "1");
        let space = Space::new(false, amd);
        space.points.iter().map(|point| changes(&space, point, &captured)).collect()
    } else {
        selected.iter().map(|settings| settings.split(',').map(str::to_owned).collect()).collect()
    };
    let mut by_options: BTreeMap<String, Result<(String, usize), String>> = BTreeMap::new();
    let mut found: Vec<Found> = Vec::new();
    let mut infeasible = Vec::new();
    let (mut same_as_base, mut withheld) = (0, 0);
    for changed in &candidates {
        let settings = text(changed);
        ensure!(
            !changed.iter().filter_map(|change| change.split_once('=')).any(|(name, _)| OF_THE_PROCESS.contains(&name.trim())),
            "{settings} changes a process-wide option"
        );
        let options = captured.changed(&settings).map_err(anyhow::Error::msg)?;
        if shader::widens_all(&options) && !widen_all {
            withheld += 1;
            continue;
        }
        let digest = options.digest();
        let made = by_options.entry(digest.clone()).or_insert_with(|| {
            let (outcome, dxil) = translate(&program, options);
            if !outcome.feasible() {
                return Err(outcome.reason.unwrap_or_default());
            }
            Ok((viper_capture::hash(&dxil), dxil.len()))
        });
        let (dxil, dxil_bytes) = match made {
            Ok(made) => made.clone(),
            Err(why) => {
                infeasible.push((settings, why.clone()));
                continue;
            }
        };
        if dxil == base_dxil {
            same_as_base += 1;
            continue;
        }
        let candidate = Found {
            settings,
            changed: changed.len(),
            dxil,
            dxil_bytes,
            settings_digest: digest,
            points: 1,
        };
        match found.iter_mut().find(|f| f.dxil == candidate.dxil) {
            Some(f) if candidate.changed < f.changed => {
                *f = Found {
                    points: f.points + 1,
                    ..candidate
                }
            }
            Some(f) => f.points += 1,
            None => found.push(candidate),
        }
    }
    found.sort_by_key(|f| f.changed);
    Ok(Variants {
        program: format!("{hash:016x}"),
        base_dxil,
        points: candidates.len(),
        translations: by_options.len(),
        same_as_base,
        withheld,
        found,
        infeasible,
    })
}

/// The variants file: comments, then a change a line.
pub fn file(v: &Variants, p: &Package) -> String {
    let mut text = format!(
        "# viper-lab autolab variants of program {} ({})\n\
         # translator {}; {} points of the exact space, {} translations, {} DXIL besides the base's\n\
         # {} points left out: LARP_AMD_WIDEN=all is never made a pipeline of on a card\n\
         # each line: the smallest change from the captured settings that gives one DXIL\n",
        v.program,
        p.dir.display(),
        larp_shader::SOURCES,
        v.points,
        v.translations,
        v.found.len(),
        v.withheld
    );
    for f in &v.found {
        text += &f.settings;
        text.push('\n');
    }
    text
}

pub fn summary(v: &Variants, p: &Package) -> Value {
    let found: Vec<Value> = (v.found.iter())
        .map(|f| {
            json!({
                "settings": f.settings,
                "changed": f.changed,
                "dxil": f.dxil,
                "dxil_bytes": f.dxil_bytes,
                "settings_digest": f.settings_digest,
                "points": f.points,
            })
        })
        .collect();
    let infeasible: Vec<Value> = (v.infeasible.iter())
        .map(|(settings, why)| json!({ "settings": settings, "reason": why }))
        .collect();
    json!({
        "kind": "autolab.variants",
        "package": p.dir.display().to_string(),
        "program": v.program,
        "package_program": p.manifest.program.hash,
        "translator": larp_shader::SOURCES,
        "captured_translator": p.manifest.translation.translator,
        "base": {
            "dxil": v.base_dxil,
            "settings_digest": p.manifest.translation.settings_digest,
        },
        "points": v.points,
        "translations": v.translations,
        "same_as_base": v.same_as_base,
        "withheld_widen_all": v.withheld,
        "variants": found,
        "infeasible": infeasible,
    })
}

/// `variants.txt` and `variants.json` of `p` in `out`.
pub fn write(v: &Variants, p: &Package, out: &Path) -> Result<()> {
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    std::fs::write(out.join("variants.txt"), file(v, p))?;
    let doc = serde_json::to_string_pretty(&summary(v, p))? + "\n";
    std::fs::write(out.join("variants.json"), doc)?;
    Ok(())
}

/// `viper-lab autolab variants`.
pub fn run(package: &Path, out: &Path, widen_all: bool) -> Result<()> {
    let p = Package::open(package).map_err(anyhow::Error::msg)?;
    let v = of(&p, widen_all)?;
    write(&v, &p, out)?;
    println!(
        "{} variants of program {} from {} points ({} translations, {} infeasible): {}",
        v.found.len(),
        v.program,
        v.points,
        v.translations,
        v.infeasible.len(),
        out.join("variants.txt").display()
    );
    Ok(())
}
