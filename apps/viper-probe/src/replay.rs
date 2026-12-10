//! `viper-probe replay`: a dispatch or draw package (`viper-capture`, `viper.dispatch/1` or
//! `viper.draw/1`) run again on a D3D12 adapter under its own translation and under
//! variants: another DXIL file, or its console program translated again under changed
//! settings. A draw's variants replace the stage under test, its other stage kept as
//! captured. Each variant is run twice from the captured contents (writable resources and
//! targets restored before each run), its outputs hashed and judged: `ok`,
//! `output-mismatch`, `incompatible-binding`, `nondeterministic` or `failed`. With
//! `--time`, the variants judged `ok` are then timed on the measurement session
//! (`crate::bench`): the dispatch or draw alone between the timestamps, the restore and the
//! read-back outside them, in shuffled rounds with the reference kernel, until the
//! stopping rule says enough; `viper.run/1` records. `--time-differing` times those judged
//! `output-mismatch` too, their records marked `output=differs`. `--card-times` sets the
//! base's time beside the game's for the same program.
//!
//! Choosing the variants, judging them, the timing's plan and the calibration are portable
//! and tested everywhere.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::{Args, ValueEnum};
use larp_shader::emit::Options;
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RestoreSource {
    Upload,
    Vram,
}

impl RestoreSource {
    pub fn name(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Vram => "vram",
        }
    }
}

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
    /// A file of `--translate` changes, one a line; blank lines and `#` comments skipped.
    #[arg(long, value_name = "FILE")]
    pub variants_file: Option<PathBuf>,
    /// A second copy of the base, `aa:base`, judged and timed in the same rounds: the
    /// replay's own noise floor.
    #[arg(long)]
    pub aa: bool,
    /// Runs variants whose settings widen every program (`LARP_AMD_WIDEN=all`), which
    /// are otherwise refused unrun: for a deliberate study only.
    #[arg(long)]
    pub allow_widen_all: bool,
    /// A `viper.replay/1` record per variant, a JSON line each.
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Times the variants judged `ok`; `viper.run/1` records to `--records`.
    #[arg(long)]
    pub time: bool,
    /// With `--time`, also the variants judged `output-mismatch` beside an `ok` base, their
    /// records marked `output=differs` with the dwords they differ by: what an exactness
    /// fix costs, never an equivalent.
    #[arg(long, requires = "time")]
    pub time_differing: bool,
    /// isolated, restored:N, chained:N or chained-barrier:N.
    #[arg(long, default_value = "isolated", value_parser = timing_mode)]
    pub mode: Mode,
    /// Where replay restores captured bytes from. `vram` stages the packed image
    /// into a GPU default-heap buffer before measuring.
    #[arg(long, value_enum, default_value_t = RestoreSource::Upload)]
    pub restore_source: RestoreSource,
    /// At most this many samples for each timed variant's command list.
    #[arg(long, requires = "time", value_parser = clap::value_parser!(u32).range(1..=1024))]
    pub block_limit: Option<u32>,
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
/// that gates it (not `ok`: refused or failed, never timed). With `differing`, an
/// `output-mismatch` whose differing dwords were counted is timed, marked `output=differs`.
pub fn outcome(p: &Package, v: &Variant, r: &Replayed, mode: Mode, differing: bool) -> Outcome {
    let m = &p.manifest;
    let mut params = BTreeMap::from([("program".to_owned(), text(&m.program.hash))]);
    if let Some(groups) = m.dispatch {
        params.insert(
            "dispatch".to_owned(),
            Json::List(groups.iter().map(|&n| num(n)).collect()),
        );
    }
    if let Some(d) = &m.draw {
        params.insert("stage".to_owned(), text(&m.program.stage));
        params.insert(
            "draw".to_owned(),
            Json::List(vec![num(d.call.count), num(d.call.instances)]),
        );
    }
    let per_sample = if m.draw.is_some() {
        "draws_per_sample"
    } else {
        "dispatches_per_sample"
    };
    let mut o = Outcome::new(&v.name, &m.program.hash, &params, None);
    o.settings.insert("dxil".to_owned(), text(&r.dxil));
    if let Some(digest) = &v.settings_digest {
        o.settings
            .insert("settings_digest".to_owned(), text(digest));
    }
    if let Some(changes) = &v.settings {
        o.settings.insert("settings".to_owned(), text(changes));
    }
    o.conditions.insert("mode".to_owned(), text(&mode.name()));
    o.conditions
        .insert(per_sample.to_owned(), num(mode.dispatches()));
    o.conditions.insert(
        "restore".to_owned(),
        text(match mode {
            Mode::Restored { .. } => "each dispatch, outside its own timestamp pair",
            _ => "each sample, outside the timestamps",
        }),
    );
    o.conditions.insert("cache".to_owned(), text("warm"));
    if m.indirect() {
        o.conditions.insert("call".to_owned(), text("indirect"));
    }
    let why = || format!("{}: {}", r.verdict, r.reason.clone().unwrap_or_default());
    match (r.verdict, r.differing_dwords) {
        (Verdict::Ok, _) => {}
        (Verdict::OutputMismatch, Some(dwords)) if differing => {
            o.conditions.insert("output".to_owned(), text("differs"));
            o.conditions
                .insert("differing_dwords".to_owned(), num(dwords as f64));
        }
        (Verdict::Failed, _) => o.refuse(Status::Failed, why()),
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
/// frame, what one took in the game on average, and the replay's median over that. A
/// draw's counters keep these names and count its draws.
pub fn calibration(card_ms: f64, dispatches: f64, replay_ns: f64) -> Vec<(String, f64)> {
    let game_ns = card_ms * 1e6 / dispatches.max(1.0);
    vec![
        ("calibration.card_ms_per_frame".to_owned(), card_ms),
        ("calibration.dispatches_in_frame".to_owned(), dispatches),
        ("calibration.game_ns_per_dispatch".to_owned(), game_ns),
        ("calibration.ratio".to_owned(), replay_ns / game_ns),
    ]
}

/// What is run in place of the package's own DXIL, or that DXIL itself (`base`).
#[derive(Clone)]
pub struct Variant {
    pub name: String,
    pub dxil: Vec<u8>,
    pub settings_digest: Option<String>,
    /// The `--translate` changes it was made under (`as-captured` for the base).
    pub settings: Option<String>,
    /// Why it cannot run under the package's root signature: `incompatible-binding`.
    pub refused: Option<String>,
    /// Why no pipeline of it may be made on a card: `refused`, never run.
    pub forbidden: Option<String>,
}

const WIDEN_ALL: &str = "LARP_AMD_WIDEN=all widens every program: studied offline under RGA \
                         only, never made a pipeline of on a card (--allow-widen-all for a \
                         deliberate study)";

/// Why a translation under `options` may not run, unless `allow`.
fn forbidden(options: &Options, allow: bool) -> Option<String> {
    (shader::widens_all(options) && !allow).then(|| WIDEN_ALL.to_owned())
}

/// Why `dxil` cannot run under `p`'s root signature, if it cannot. A draw's stage must
/// also declare the captured stage's inputs and outputs.
fn refusal(p: &Package, dxil: &[u8]) -> Option<String> {
    let m = &p.manifest;
    let stage = bindings::visibility(&m.program.stage);
    if let Err(why) = bindings::check_for(dxil, &m.root, stage) {
        return Some(why);
    }
    m.draw.as_ref()?;
    match p.blob(&m.translation.dxil) {
        Ok(captured) => bindings::same_signatures(&captured, dxil).err(),
        Err(why) => Some(why),
    }
}

fn base(p: &Package, allow: bool) -> Result<Variant, String> {
    let dxil = p.blob(&p.manifest.translation.dxil)?;
    let digest = &p.manifest.translation.settings_digest;
    let captured = shader::options(&p.manifest.translation.settings);
    Ok(Variant {
        name: "base".to_owned(),
        refused: refusal(p, &dxil),
        forbidden: forbidden(&captured, allow),
        dxil,
        settings_digest: (!digest.is_empty()).then(|| digest.clone()),
        settings: Some("as-captured".to_owned()),
    })
}

/// The base again under another name: its A/A twin.
fn twin(base: &Variant) -> Variant {
    Variant {
        name: "aa:base".to_owned(),
        ..base.clone()
    }
}

fn file(p: &Package, path: &Path) -> Result<Variant, String> {
    let dxil = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Variant {
        name: format!("dxil:{}", path.display()),
        refused: refusal(p, &dxil),
        forbidden: None,
        dxil,
        settings_digest: None,
        settings: None,
    })
}

/// The options of the package's settings changed by `text` (`Options::changed`: `NAME=VALUE`
/// pairs by commas, `NAME=` to unset one, `as-captured` for none).
pub fn options_with(p: &Package, text: &str) -> Result<Options, String> {
    shader::options(&p.manifest.translation.settings)
        .changed(text)
        .map_err(|e| format!("--translate {text}: {e}"))
}

fn retranslated(p: &Package, text: &str, allow: bool) -> Result<Variant, String> {
    let console = p
        .manifest
        .translation
        .console
        .as_deref()
        .ok_or("the package holds no console program to translate")?;
    let console = p.blob(console)?;
    let options = options_with(p, text)?;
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
        settings: Some(text.to_owned()),
        refused,
        forbidden: forbidden(&options, allow),
    })
}

/// The changes of a variants file: a line each, blank lines and `#` comments skipped.
pub fn variants_file(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// The `--translate` changes asked for, then those of `--variants-file`.
fn translations(args: &Replay) -> Result<Vec<String>, String> {
    let mut all = args.translate.clone();
    if let Some(path) = &args.variants_file {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        all.extend(variants_file(&text));
    }
    Ok(all)
}

/// The package's own DXIL (and its twin with `--aa`), then each variant `args` asks for.
pub fn variants(p: &Package, args: &Replay) -> Result<Vec<Variant>, String> {
    let base = base(p, args.allow_widen_all)?;
    let mut all = vec![base.clone()];
    if args.aa {
        all.push(twin(&base));
    }
    for path in &args.dxil {
        all.push(file(p, path)?);
    }
    for text in translations(args)? {
        all.push(retranslated(p, &text, args.allow_widen_all)?);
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
        settings: v.settings.clone(),
        adapter: adapter.to_owned(),
        verdict,
        reason,
        outputs,
        differing_dwords: None,
    }
}

/// The hashes of what a run wrote to `p`'s outputs, each output's bytes end to end.
pub fn hashes(p: &Package, written: &[Vec<u8>]) -> Vec<Output> {
    (p.manifest.outputs.iter().zip(written))
        .map(|(o, bytes)| Output {
            resource: o.resource,
            hash: viper_capture::output_hash([&bytes[..]]),
        })
        .collect()
}

/// The dwords in which two runs' outputs differ, output by output; a dword one has and the
/// other lacks differs.
pub fn differing_dwords(a: &[Vec<u8>], b: &[Vec<u8>]) -> u64 {
    let dwords = |(a, b): (&Vec<u8>, &Vec<u8>)| {
        let longer = a.len().max(b.len()).div_ceil(4);
        let same = a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x == y).count();
        (longer - same) as u64
    };
    a.iter().zip(b).map(dwords).sum()
}

/// For an `output-mismatch` beside an `ok` base, whose outputs are then the capture's: the
/// dwords what it wrote differs by from what the base wrote.
pub fn differs(r: &Replayed, base: Option<&[Vec<u8>]>, wrote: &[Vec<u8>]) -> Option<u64> {
    let base = base.filter(|_| r.verdict == Verdict::OutputMismatch)?;
    Some(differing_dwords(base, wrote))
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
