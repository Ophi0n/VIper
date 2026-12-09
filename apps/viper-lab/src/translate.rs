//! `viper-lab translate`: every console program through the translator
//! under named strategies, with the statistics of the DXIL it writes.
//!
//! The translator reads its switches once per process, so each strategy
//! runs in a process of its own: the lab's executable again, as `worker`,
//! with the strategy's environment.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use larp_shader::emit::{self, stats};

use crate::dump::{self, Program};
use crate::json::Json;
use crate::strategy;

/// The host a worker translates for, as the layer tells the translator at
/// start-up (`larp-gpu` `host.rs`, `descriptor.rs`): each a variable of the
/// worker's environment and its value when unset. The defaults are an RX
/// 6700 XT as far as it is known without one: AMD, RDNA 2, waves of 64
/// lanes, the two null slots of the view heap that `larp translate` names
/// for the cards measured so far, and none of the half-float probes passed.
/// A run's `play.log` says what the card really reported. The last is not
/// the card's: what the divergence model assumes of its compiler
/// (`stats::Assumptions`).
const HOST: [(&str, u32); 10] = [
    ("LAB_HOST_AMD", 1),
    ("LAB_HOST_RDNA2", 1),
    ("LAB_HOST_RDNA4", 0),
    ("LARP_HOST_MAX_WAVE", 64),
    ("LARP_VIEW_HEAP_LIMIT", 999_999),
    ("LARP_VIEW_TITLE_LIMIT", 606_782),
    ("LAB_NATIVE_HALF", 0),
    ("LAB_NATIVE_HALF_OPS", 0),
    ("LAB_NATIVE_MIN_MAX", 0),
    ("LAB_UNIFORM_READONLY_LOADS", 1),
];

/// The value of variable `n` of [`HOST`] in this process.
fn value(n: usize) -> u32 {
    let (name, default) = HOST[n];
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// Tells the translator its host and gives what it was told.
fn set_host() -> Json {
    emit::set_host_amd(value(0) != 0);
    emit::set_host_rdna2(value(1) != 0);
    emit::set_host_rdna4(value(2) != 0);
    emit::set_host_max_wave(value(3));
    emit::set_view_heap_limit(value(4));
    emit::set_view_title_limit(value(5));
    emit::half_convert::set_native(value(6) != 0);
    emit::half_convert::set_native_ops(value(7) != 0);
    emit::half_convert::set_native_min_max(value(8) != 0);
    Json::obj((0..HOST.len()).map(|n| (HOST[n].0, Json::from(value(n)))))
}

/// Whether what the program stores depends on the waves its invocations run in
/// (`emit::partition`): the verdict, its first reason, and the counts; none where the
/// program does not build.
fn partition(p: &Program) -> Option<Json> {
    let found = catch_unwind(|| emit::partition(&p.container)).ok()??;
    let verdict = match found.verdict {
        emit::partition::Verdict::Invariant => "invariant",
        emit::partition::Verdict::ConsoleWaves => "needs console waves",
        emit::partition::Verdict::Unknown => "unknown",
    };
    let counts = [
        ("draw", found.draw),
        ("own", found.own),
        ("own_mask", found.own_mask),
        ("cons", found.cons),
        ("coll", found.coll),
        ("unproven", found.unproven),
        ("regions", found.regions),
        ("regions_wide", found.regions_wide),
        ("wave_scalars", found.wave_scalars),
        ("effects", found.effects),
    ];
    let named = [("verdict", Json::from(verdict)), ("why", Json::from(found.why))];
    Some(Json::obj(named.into_iter().chain(counts.map(|(k, n)| (k, Json::from(n))))))
}

/// One program as the worker records it: its translation, and its partition verdict.
fn translate(p: &Program, emit_to: Option<&Path>) -> Json {
    let mut entry = translated(p, emit_to);
    if let (Json::Obj(fields), Some(found)) = (&mut entry, partition(p)) {
        fields.insert("partition".to_owned(), found);
    }
    entry
}

/// One program's translation.
fn translated(p: &Program, emit_to: Option<&Path>) -> Json {
    let error = |text: String| Json::obj([("error", Json::Str(text))]);
    let assumed = stats::Assumptions {
        uniform_readonly_loads: value(9) != 0,
    };
    let translated = catch_unwind(AssertUnwindSafe(|| stats::translate(&p.container, assumed)));
    let (shader, stats) = match translated {
        Ok(Ok(made)) => made,
        Ok(Err(e)) => return error(e.to_string()),
        Err(panic) => {
            let text = panic.downcast_ref::<String>().map(String::as_str);
            let text = text
                .or(panic.downcast_ref::<&str>().copied())
                .unwrap_or("?");
            return error(format!("panic: {text}"));
        }
    };
    let mut fields = BTreeMap::from([(
        "dxil_bytes".to_owned(),
        Json::from(shader.dxil.len() as u64),
    )]);
    // Scalars of the wave read outside the lanes that wrote them: such a program is not
    // translated exactly (finding W1).
    if let Some(class) = emit::scalar_class(&p.container) {
        fields.insert("scalar_escapes".to_owned(), Json::from(class.scalar_escapes));
    }
    // What the run that wrote the dump translated, where it lies beside.
    if let Ok(dumped) = std::fs::read(p.path.with_extension("dxil")) {
        fields.insert("matches_dump".to_owned(), Json::Bool(dumped == shader.dxil));
    }
    if let Some(dir) = emit_to
        && let Err(e) = std::fs::write(dir.join(format!("{}.dxil", p.key)), &shader.dxil)
    {
        eprintln!("{}: not written: {e}", p.key);
    }
    let Some(stats) = stats else {
        return Json::Obj(fields);
    };
    let counts =
        |map: Vec<(String, u32)>| Json::obj(map.into_iter().map(|(k, n)| (k, Json::from(n))));
    let live = stats.max_live;
    let found = stats.divergence;
    let split = |s: stats::Split| {
        Json::obj([
            ("uniform", Json::from(s.uniform)),
            ("divergent", Json::from(s.divergent)),
        ])
    };
    let values = |v: stats::Values| {
        Json::obj([
            ("int", Json::from(v.int)),
            ("float", Json::from(v.float)),
            ("bool", Json::from(v.bool)),
            ("other", Json::from(v.other)),
        ])
    };
    fields.extend([
        ("blocks".to_owned(), Json::from(stats.blocks)),
        (
            "instructions".to_owned(),
            Json::from(stats.kinds.values().sum::<u32>()),
        ),
        (
            "kinds".to_owned(),
            counts(
                stats
                    .kinds
                    .iter()
                    .map(|(k, n)| ((*k).to_owned(), *n))
                    .collect(),
            ),
        ),
        (
            "calls".to_owned(),
            counts(stats.calls.into_iter().collect()),
        ),
        (
            "max_live".to_owned(),
            Json::obj([
                ("total", Json::from(live.total)),
                ("int", Json::from(live.int)),
                ("float", Json::from(live.float)),
                ("bool", Json::from(live.bool)),
                ("other", Json::from(live.other)),
                ("scalar", Json::from(live.scalar)),
                ("vector", Json::from(live.vector)),
            ]),
        ),
        (
            "divergence".to_owned(),
            Json::obj([
                ("uniform", values(found.uniform)),
                ("divergent", values(found.divergent)),
                ("branches", split(found.branches)),
                (
                    "phis",
                    Json::obj([
                        ("uniform", Json::from(found.phis.uniform)),
                        ("data", Json::from(found.phis.data)),
                        ("temporal", Json::from(found.phis.temporal)),
                        ("sync", Json::from(found.phis.sync)),
                    ]),
                ),
                ("loads", split(found.loads)),
            ]),
        ),
    ]);
    Json::Obj(fields)
}

/// The hidden `worker` command: translates under this process's environment
/// and writes `dxil.json` (and with `emit` each `<hash>.<stage>.dxil`) in `out`.
pub fn worker(paths: &[PathBuf], out: &Path, emit: bool, jobs: usize) -> Result<()> {
    let host = set_host();
    let programs = dump::programs(paths)?;
    std::fs::create_dir_all(out)?;
    let made = crate::each(&programs, jobs, |p| translate(p, emit.then_some(out)));
    let set = |name: &&str| Some(((*name).to_owned(), Json::Str(std::env::var(name).ok()?)));
    let doc = Json::obj([
        ("kind", Json::from("dxil")),
        (
            "strategy",
            Json::from(std::env::var("LAB_STRATEGY").ok().as_deref()),
        ),
        ("translator", Json::from(larp_shader::SOURCES)),
        ("host", host),
        (
            "switches",
            Json::Obj(larp_shader::SWITCHES.iter().filter_map(set).collect()),
        ),
        (
            "programs",
            Json::obj(programs.iter().map(|p| p.key.clone()).zip(made)),
        ),
    ]);
    let path = out.join("dxil.json");
    std::fs::write(&path, doc.write()).with_context(|| format!("writing {}", path.display()))
}

/// What a worker wrote, in a line.
fn summary(name: &str, dir: &Path) -> Result<()> {
    let path = dir.join("dxil.json");
    let doc = Json::parse(
        &std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?,
    )?;
    let (mut programs, mut failed, mut instructions, mut bytes) = (0, 0, 0.0, 0.0);
    let mut matches = [0; 2];
    for (_, p) in doc.get("programs").fields() {
        programs += 1;
        failed += usize::from(!p.get("error").is_null());
        instructions += p.get("instructions").num().unwrap_or(0.0);
        bytes += p.get("dxil_bytes").num().unwrap_or(0.0);
        if let Json::Bool(same) = p.get("matches_dump") {
            matches[usize::from(*same)] += 1;
        }
    }
    let dumps = match matches {
        [0, 0] => String::new(),
        [differ, same] => format!(", {same} as the dump's .dxil and {differ} not"),
    };
    println!(
        "{name:<18} {programs} programs, {failed} not translated, {instructions} DXIL instructions, {bytes} bytes{dumps}; {}",
        path.display()
    );
    Ok(())
}

pub fn run(
    paths: &[PathBuf],
    names: &[String],
    file: Option<&Path>,
    out: &Path,
    emit: bool,
    jobs: usize,
) -> Result<()> {
    let strategies = strategy::resolve(names, file)?;
    let exe = std::env::current_exe()?;
    let mut failed = Vec::new();
    for s in &strategies {
        let dir = out.join(&s.name);
        let mut worker = Command::new(&exe);
        worker
            .arg("worker")
            .arg("--out")
            .arg(&dir)
            .arg("--jobs")
            .arg(jobs.to_string());
        if emit {
            worker.arg("--emit");
        }
        worker
            .args(paths)
            .envs(s.env.iter().map(|(k, v)| (k, v)))
            .env("LAB_STRATEGY", &s.name);
        let status = worker
            .status()
            .with_context(|| format!("starting {}", exe.display()))?;
        if !status.success() {
            eprintln!("{}: the worker ended with {status}", s.name);
            failed.push(s.name.as_str());
            continue;
        }
        summary(&s.name, &dir)?;
    }
    anyhow::ensure!(
        failed.is_empty(),
        "strategies without a result: {}",
        failed.join(", ")
    );
    Ok(())
}
