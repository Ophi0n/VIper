//! `viper-probe replay`: a dispatch package (`viper-capture`, `viper.dispatch/1`) run again
//! on a D3D12 adapter under its own translation and under variants: another DXIL file, or
//! its console program translated again under changed settings. Each variant is run twice
//! from the captured contents (writable resources restored before each run), its outputs
//! hashed and judged: `ok`, `output-mismatch`, `incompatible-binding`, `nondeterministic`
//! or `failed`. With `--time`, the variants judged `ok` are then timed on the measurement
//! session (`crate::bench`): the dispatch alone between the timestamps, the restore and the
//! read-back outside them, in shuffled rounds with the reference kernel, until the
//! stopping rule says enough; `viper.run/1` records. `--card-times` sets the base's time
//! beside the game's for the same program.
//!
//! Choosing the variants, judging them, the timing's plan and the calibration are portable
//! and tested everywhere.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::Args;
use viper_capture::{
    Output, OutputRuns, Package, REPLAY_SCHEMA, Replayed, Verdict, bindings, shader,
};

use crate::cli::Choice;
use crate::lab::analysis::Outcome;
use crate::lab::json::Json;
use crate::lab::record::{Status, num, text};
use crate::lab::spec::{Mode, Spec};

#[cfg(windows)]
mod d3d12;
#[cfg(windows)]
mod timed;
#[cfg(windows)]
pub use d3d12::run;

#[derive(Debug, Args)]
pub struct Replay {
    /// The package's folder: `manifest.json` and `blobs/`.
    pub package: PathBuf,
    #[arg(long, default_value = "hardware", value_parser = crate::cli::choice)]
    pub adapter: Choice,
    /// A DXIL container run in place of the package's; again for another.
    #[arg(long = "dxil", value_name = "FILE")]
    pub dxil: Vec<PathBuf>,
    /// The package's console program translated again under its settings with these
    /// changed (`NAME=VALUE,...`; `as-captured` for none); again for another.
    #[arg(long = "translate", value_name = "CHANGES")]
    pub translate: Vec<String>,
    /// A `viper.replay/1` record per variant, a JSON line each.
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Times the variants judged `ok`; `viper.run/1` records to `--records`.
    #[arg(long)]
    pub time: bool,
    /// isolated, chained:N or chained-barrier:N.
    #[arg(long, default_value = "isolated", value_parser = timing_mode)]
    pub mode: Mode,
    /// The seed the rounds are shuffled by, kept in the records.
    #[arg(long, default_value_t = 1)]
    pub seed: u64,
    /// A few samples, no warm-up: plumbing only, on any adapter.
    #[arg(long)]
    pub smoke: bool,
    /// normal, or dev-stable (`SetStablePowerState`, Windows' developer mode).
    #[arg(long, default_value = "normal", value_parser = crate::cli::clock)]
    pub clock: String,
    /// Where the timing writes `records.jsonl` and `rounds.txt` (default
    /// `viper-lab-out/replay-<program>`).
    #[arg(long)]
    pub records: Option<PathBuf>,
    /// `cardtimes.json` of `viper-lab cardtimes` on the run the package was captured in.
    #[arg(long, value_name = "FILE")]
    pub card_times: Option<PathBuf>,
}

fn timing_mode(text: &str) -> Result<Mode, String> {
    match Mode::parse(text)? {
        Mode::ShaderClock => {
            Err("shader-clock is not implemented (docs/viper/lab/laboratoire-gpu.md)".to_owned())
        }
        mode => Ok(mode),
    }
}

/// The timing's plan as a lab spec: its warm-up, rounds and stopping rule are the lab's
/// defaults (`lab::spec`), its smoke form the lab's.
pub fn timing(program: &str, mode: Mode, seed: u64, smoke: bool) -> Result<Spec, String> {
    let doc = serde_json::json!({
        "id": "gpu.replay",
        "name": format!("replay-{program}"),
        "workload": "replay",
        "mode": mode.name(),
        "rounds": { "seed": seed },
    });
    let spec = Spec::parse(&doc.to_string())?;
    if smoke { spec.smoke() } else { Ok(spec) }
}

/// What a variant's timing starts from: its identity in the record, and the verdict
/// that gates it (not `ok`: refused or failed, never timed).
pub fn outcome(p: &Package, v: &Variant, r: &Replayed, mode: Mode) -> Outcome {
    let m = &p.manifest;
    let params = BTreeMap::from([
        ("program".to_owned(), text(&m.program.hash)),
        (
            "dispatch".to_owned(),
            Json::List(m.dispatch.iter().map(|&n| num(n)).collect()),
        ),
    ]);
    let mut o = Outcome::new(&v.name, &m.program.hash, &params, None);
    o.settings.insert("dxil".to_owned(), text(&r.dxil));
    if let Some(digest) = &v.settings_digest {
        o.settings
            .insert("settings_digest".to_owned(), text(digest));
    }
    o.conditions.insert("mode".to_owned(), text(&mode.name()));
    o.conditions
        .insert("dispatches_per_sample".to_owned(), num(mode.dispatches()));
    o.conditions.insert(
        "restore".to_owned(),
        text("each sample, outside the timestamps"),
    );
    o.conditions.insert("cache".to_owned(), text("warm"));
    let why = || format!("{}: {}", r.verdict, r.reason.clone().unwrap_or_default());
    match r.verdict {
        Verdict::Ok => {}
        Verdict::Failed => o.refuse(Status::Failed, why()),
        _ => o.refuse(Status::Refused, why()),
    }
    o
}

/// The game's time of `program` in `cardtimes.json` (`viper-lab cardtimes`): the median
/// milliseconds a frame of every entry of its hash (each queue it ran on), summed.
pub fn card_time(doc: &serde_json::Value, program: &str) -> Option<f64> {
    let programs = doc.pointer("/all/programs")?.as_object()?;
    let medians: Vec<f64> = (programs.iter())
        .filter(|(name, _)| name.starts_with(program))
        .filter_map(|(_, stats)| stats.get("median")?.as_f64())
        .collect();
    (!medians.is_empty()).then(|| medians.iter().sum())
}

/// The calibration of a replay against the game (`recherche-capture-rejeu.md` 4.1): the
/// game's milliseconds a frame for the program, the dispatches of it in the captured
/// frame, what one took in the game on average, and the replay's median over that.
pub fn calibration(card_ms: f64, dispatches: f64, replay_ns: f64) -> Vec<(String, f64)> {
    let game_ns = card_ms * 1e6 / dispatches.max(1.0);
    vec![
        ("calibration.card_ms_per_frame".to_owned(), card_ms),
        ("calibration.dispatches_in_frame".to_owned(), dispatches),
        ("calibration.game_ns_per_dispatch".to_owned(), game_ns),
        ("calibration.ratio".to_owned(), replay_ns / game_ns),
    ]
}

/// The dispatches of the program in the frame its package was captured in, as the
/// capture counted them.
pub fn dispatches_in_frame(p: &Package) -> Option<f64> {
    p.manifest.capture.get("dispatches_in_frame")?.parse().ok()
}

/// What is run in place of the package's own DXIL, or that DXIL itself (`base`).
pub struct Variant {
    pub name: String,
    pub dxil: Vec<u8>,
    pub settings_digest: Option<String>,
    /// Why it cannot run under the package's root signature: `incompatible-binding`.
    pub refused: Option<String>,
}

/// The settings `--translate`'s text changes: `NAME=VALUE` pairs by commas, `NAME=` to
/// unset one, `as-captured` for none.
pub fn changes(text: &str) -> Result<Vec<(String, String)>, String> {
    if text.trim() == "as-captured" {
        return Ok(Vec::new());
    }
    text.split(',')
        .map(|pair| {
            let (name, value) = pair
                .trim()
                .split_once('=')
                .ok_or(format!("`{pair}` is no NAME=VALUE"))?;
            if name.is_empty() {
                return Err(format!("`{pair}` names no setting"));
            }
            Ok((name.to_owned(), value.to_owned()))
        })
        .collect()
}

/// Why `dxil` cannot run under `p`'s root signature, if it cannot.
fn refusal(p: &Package, dxil: &[u8]) -> Option<String> {
    bindings::check(dxil, &p.manifest.root).err()
}

fn base(p: &Package) -> Result<Variant, String> {
    let dxil = p.blob(&p.manifest.translation.dxil)?;
    let digest = &p.manifest.translation.settings_digest;
    Ok(Variant {
        name: "base".to_owned(),
        refused: refusal(p, &dxil),
        dxil,
        settings_digest: (!digest.is_empty()).then(|| digest.clone()),
    })
}

fn file(p: &Package, path: &Path) -> Result<Variant, String> {
    let dxil = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Variant {
        name: format!("dxil:{}", path.display()),
        refused: refusal(p, &dxil),
        dxil,
        settings_digest: None,
    })
}

/// The package's settings with `changed` applied.
pub fn settings_with(p: &Package, changed: &[(String, String)]) -> BTreeMap<String, String> {
    let mut settings = p.manifest.translation.settings.clone();
    for (name, value) in changed {
        if value.is_empty() {
            settings.remove(name);
        } else {
            settings.insert(name.clone(), value.clone());
        }
    }
    settings
}

fn retranslated(p: &Package, text: &str) -> Result<Variant, String> {
    let console = p
        .manifest
        .translation
        .console
        .as_deref()
        .ok_or("the package holds no console program to translate")?;
    let console = p.blob(console)?;
    let options = shader::options(&settings_with(p, &changes(text)?));
    let translated =
        larp_shader::emit::with_options(&options, || larp_shader::emit::translate(&console))
            .map_err(|e| format!("--translate {text}: {e}"))?;
    let interface = shader::interface(&translated);
    let refused = match &p.manifest.translation.interface {
        Some(captured) if *captured != interface => Some(
            "the translation declares another host interface (user data, root views, samplers)"
                .to_owned(),
        ),
        _ => refusal(p, &translated.dxil),
    };
    Ok(Variant {
        name: format!("translate:{text}"),
        dxil: translated.dxil,
        settings_digest: Some(options.digest()),
        refused,
    })
}

/// The package's own DXIL, then each variant `args` asks for.
pub fn variants(p: &Package, args: &Replay) -> Result<Vec<Variant>, String> {
    let mut all = vec![base(p)?];
    for path in &args.dxil {
        all.push(file(p, path)?);
    }
    for text in &args.translate {
        all.push(retranslated(p, text)?);
    }
    Ok(all)
}

/// The record of `v`'s replay of `p` on `adapter`, with the output hashes of its runs.
pub fn record(
    p: &Package,
    v: &Variant,
    adapter: &str,
    verdict: Verdict,
    reason: Option<String>,
    runs: &[Vec<Output>],
) -> Replayed {
    let outputs = p
        .manifest
        .outputs
        .iter()
        .enumerate()
        .map(|(i, o)| OutputRuns {
            resource: o.resource,
            expected: o.hash.clone(),
            runs: runs
                .iter()
                .filter_map(|r| r.get(i))
                .map(|h| h.hash.clone())
                .collect(),
        })
        .collect();
    Replayed {
        schema: REPLAY_SCHEMA.to_owned(),
        package: p.dir.display().to_string(),
        program: p.manifest.program.hash.clone(),
        variant: v.name.clone(),
        dxil: viper_capture::hash(&v.dxil),
        settings_digest: v.settings_digest.clone(),
        adapter: adapter.to_owned(),
        verdict,
        reason,
        outputs,
    }
}

/// The verdict of two runs (`Err`: why they could not be made).
pub fn verdict(p: &Package, runs: &Result<Vec<Vec<Output>>, String>) -> (Verdict, Option<String>) {
    match runs {
        Err(why) => (Verdict::Failed, Some(why.clone())),
        Ok(runs) if runs.len() == 2 => {
            viper_capture::judge(&p.manifest.outputs, &runs[0], &runs[1])
        }
        Ok(runs) => (
            Verdict::Failed,
            Some(format!("{} runs where two are compared", runs.len())),
        ),
    }
}

/// A record's line on the terminal.
pub fn line(r: &Replayed) -> String {
    match &r.reason {
        Some(why) => format!("{}: {} ({why})", r.variant, r.verdict),
        None => format!("{}: {}", r.variant, r.verdict),
    }
}

#[cfg(test)]
mod tests;
