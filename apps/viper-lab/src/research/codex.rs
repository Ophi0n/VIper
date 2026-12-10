//! The plan for Codex: what only the owner's PC can do, written and never run. Each step is
//! a `viper.plan/1` file, which `viper-lab results plan status` and `results plan mark` follow,
//! and a section of `codex.md` with the commands to type in PowerShell from the repository's
//! root. A hardware probe with no runnable code in the repository says so: its protocol is
//! the plan, and writing the probe is Codex's or the owner's work.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use anyhow::Result;
use serde_json::Value;
use viper_record::plan::Spec;
use viper_record::{BenchRef, Kind as PlanKind, Record, Variant};

use super::item::{Action, Item};

fn bench(id: &str, params: BTreeMap<String, Value>) -> BenchRef {
    BenchRef {
        id: id.to_owned(),
        version: 1,
        params,
    }
}

fn variant(name: &str, settings: &[(&str, &str)]) -> Variant {
    Variant {
        name: name.to_owned(),
        settings: settings
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Value::from(*v)))
            .collect(),
    }
}

fn spec(
    session: &str,
    step: &str,
    kind: PlanKind,
    instances: Vec<BenchRef>,
    variants: Vec<Variant>,
) -> Spec {
    Spec {
        id: format!("research-{session}-{step}"),
        seed: Some(7),
        kind,
        rounds: 1,
        instances,
        variants,
    }
}

const SETUP: &str = "cargo build --release -p viper-lab -p viper-probe\n$lab = \".\\target\\release\\viper-lab.exe\"\n$P = \".\\target\\release\\viper-probe.exe\"\n$W = \"D:\\viper-captures\"\n";

fn autolab(session: &str, items: &[&Item], md: &mut String) -> Spec {
    let families: Vec<&str> = items
        .iter()
        .filter_map(|i| i.subject.strip_prefix("LARP_SYNTH_RULES="))
        .collect();
    let _ = writeln!(
        md,
        "## Autolab: the rule families {}\n\nNever measured on the card. The replay times every exact variant of each captured program, `LARP_SYNTH_RULES` among them; capture the hot compute programs where `synth applies` counts sites (step below), with `LARP_CARD_TIMES=1` (`docs/viper/lab/autolab.md`, « Ce que Codex lance »).\n\n```powershell\ncargo build --profile diag -p larp --features diagnostics\n{SETUP}& $lab cardtimes <play.log> --out $W\\cardtimes\n$env:LARP_RECORD = \"<hash1>:p,<hash2>:p\"\n$env:LARP_RECORD_PACKAGES_DIR = \"$W\\captures\"\n$env:LARP_CARD_TIMES = \"1\"\n# play to the scene; the log says \"dispatch package: written\"\nRemove-Item Env:LARP_RECORD, Env:LARP_RECORD_PACKAGES_DIR, Env:LARP_CARD_TIMES\n& $lab autolab run $W\\captures --probe $P --out $W\\autolab --card-times $W\\cardtimes\\cardtimes.json --seed 7\n```\n\nReport `autolab.json`; the next session reads it with `--autolab`.\n",
        families.join(", ")
    );
    let mut variants = vec![variant("base", &[])];
    variants.extend(
        families
            .iter()
            .map(|f| variant(f, &[("LARP_SYNTH_RULES", f)])),
    );
    spec(
        session,
        "autolab",
        PlanKind::Gpu,
        vec![bench("autolab.replay", BTreeMap::new())],
        variants,
    )
}

fn applies(session: &str, md: &mut String) -> Spec {
    let _ = writeln!(
        md,
        "## Sites of the exported rules in the title's dump\n\n```powershell\n{SETUP}& $lab synth applies <the LARP_SHADER_SAVE folder> --out $W\\applies\n```\n\nReport `applies.json`: counts only, no program of the title.\n"
    );
    spec(
        session,
        "applies",
        PlanKind::Offline,
        vec![bench("synth.applies", BTreeMap::new())],
        vec![variant("default", &[])],
    )
}

fn probes(session: &str, items: &[&Item], md: &mut String) -> Spec {
    let _ = writeln!(
        md,
        "## Hardware probes\n\nNo probe below has runnable code in the repository: the protocol is the plan. A HIP way waits for the owner's decision to install HIP; a D3D12 way is a compute shader and its RGA listing. Mark each task with `viper-lab results plan mark <plan> <position> --status ok` once its answer is in the register (`docs/viper/nuit/desaccords/`).\n"
    );
    let mut instances = Vec::new();
    for item in items {
        let _ = writeln!(
            md,
            "- `{}` ({}): {}",
            item.subject,
            item.family,
            item.why.join(" ")
        );
        let params = BTreeMap::from([
            ("question".to_owned(), Value::from(item.subject.as_str())),
            ("way".to_owned(), Value::from(item.family.as_str())),
        ]);
        instances.push(bench("probe", params));
    }
    md.push('\n');
    spec(
        session,
        "probes",
        PlanKind::Gpu,
        instances,
        vec![variant("protocol", &[])],
    )
}

fn step(item: &Item) -> &str {
    match &item.action {
        Action::Codex { step } => step,
        _ => "",
    }
}

/// Writes `codex.md` and a plan per step in `dir`; returns the plan files written.
pub fn write(dir: &Path, session: &str, items: &[&Item]) -> Result<Vec<String>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(dir)?;
    let mut md = format!(
        "# Plan for Codex, session {session}\n\nWritten by `viper-lab research run`; nothing here has run. Each step is also a `viper.plan/1` file beside this one.\n\n"
    );
    let of = |s: &str| {
        items
            .iter()
            .copied()
            .filter(|i| step(i) == s)
            .collect::<Vec<_>>()
    };
    let mut specs = Vec::new();
    let measures = of("autolab");
    if !measures.is_empty() {
        specs.push(autolab(session, &measures, &mut md));
    }
    if !of("applies").is_empty() {
        specs.push(applies(session, &mut md));
    }
    let probed = of("probe");
    if !probed.is_empty() {
        specs.push(probes(session, &probed, &mut md));
    }
    let mut written = Vec::new();
    for s in specs {
        let plan = s.plan(7)?;
        let path = dir.join(format!("{}.json", plan.id));
        let record = Record::Plan(Box::new(plan));
        std::fs::write(&path, serde_json::to_string_pretty(&record)? + "\n")?;
        written.push(path.display().to_string());
    }
    std::fs::write(dir.join("codex.md"), md)?;
    Ok(written)
}
