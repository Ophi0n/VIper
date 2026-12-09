//! `viper-probe replay`: a dispatch package (`viper-capture`, `viper.dispatch/1`) run again
//! on a D3D12 adapter under its own translation and under variants: another DXIL file, or
//! its console program translated again under changed settings. Each variant is run twice
//! from the captured contents (writable resources restored before each run), its outputs
//! hashed and judged: `ok`, `output-mismatch`, `incompatible-binding`, `nondeterministic`
//! or `failed`. Untimed; the D3D12 side (`d3d12`) records its restore, its dispatch and its
//! read-back apart, for a timed session to put its timestamps around the dispatch alone.
//!
//! Choosing the variants and judging them is portable and tested everywhere.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use clap::Args;
use viper_capture::{
    Output, OutputRuns, Package, REPLAY_SCHEMA, Replayed, Verdict, bindings, shader,
};

use crate::cli::Choice;

#[cfg(windows)]
mod d3d12;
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
