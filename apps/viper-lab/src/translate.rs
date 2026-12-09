//! `viper-lab translate`: every console program through the translator
//! under named strategies, with the statistics of the DXIL it writes.
//!
//! Each strategy is a value of the translator's options (`emit::Options`),
//! and its programs are translated under it in this process
//! (`emit::with_options`), on `--jobs` threads. With `--isolate` each
//! strategy runs in a process of its own instead, the lab's executable again
//! as `worker`: a crash in the translator then ends that strategy alone.
//!
//! A strategy's switches are its own: the translator's `LARP_*` switches set
//! in the shell are not taken (the run says which it leaves). The host model
//! and the lab's own variables come from the strategy, else the shell.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use larp_shader::SWITCHES;
use larp_shader::emit::{self, stats};

use crate::dump::{self, Program};
use crate::json::Json;
use crate::strategy;

/// The host a strategy translates for, as the layer tells the translator at
/// start-up (`larp-gpu` `host.rs`, `descriptor.rs`): each a variable of the
/// strategy (else of the shell) and its value when unset. The defaults are an RX
/// 6700 XT as far as it is known without one: AMD, RDNA 2, waves of 64
/// lanes, the two null slots of the view heap that `larp translate` names
/// for the cards measured so far, and none of the half-float probes passed.
/// A run's `play.log` says what the card really reported. The last is not
/// the card's: what the divergence model assumes of its compiler
/// (`stats::Assumptions`).
pub(crate) const HOST: [(&str, u32); 10] = [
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

/// A strategy as the translator takes it: its name, its options, what the
/// divergence model assumes, and as `dxil.json` records them, its host
/// ([`HOST`]) and the switches it sets.
pub(crate) struct Variant {
    pub(crate) name: Option<String>,
    pub(crate) options: emit::Options,
    pub(crate) assumed: stats::Assumptions,
    pub(crate) host: Json,
    pub(crate) switches: Json,
}

/// The strategy `name` of the variables `vars` gives.
pub(crate) fn variant(name: Option<&str>, vars: &dyn Fn(&str) -> Option<String>) -> Variant {
    let value = |n: usize| {
        let (key, default) = HOST[n];
        vars(key).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
    };
    let host = emit::HostModel {
        amd: value(0) != 0,
        rdna2: value(1) != 0,
        rdna4: value(2) != 0,
        max_wave: value(3),
        view_heap_limit: value(4),
        view_title_limit: value(5),
        native_half: value(6) != 0,
        native_half_ops: value(7) != 0,
        native_min_max: value(8) != 0,
        learned_no_live_quads: Vec::new(),
    };
    let set = |name: &&str| Some(((*name).to_owned(), Json::Str(vars(name)?)));
    Variant {
        name: name.map(str::to_owned),
        options: emit::Options::from_vars(vars, host),
        assumed: stats::Assumptions {
            uniform_readonly_loads: value(9) != 0,
        },
        host: Json::obj((0..HOST.len()).map(|n| (HOST[n].0, Json::from(value(n))))),
        switches: Json::Obj(SWITCHES.iter().filter_map(set).collect()),
    }
}

/// The variables of strategy `s`: its own, then (but the translator's
/// switches) `shell`'s.
pub(crate) fn strategy_vars(
    s: &strategy::Strategy,
    shell: impl Fn(&str) -> Option<String>,
) -> impl Fn(&str) -> Option<String> {
    move |name| {
        let own = s.env.iter().rev().find(|(key, _)| key == name);
        match own {
            Some((_, value)) => Some(value.clone()),
            None if SWITCHES.contains(&name) => None,
            None => shell(name),
        }
    }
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

/// One program as `dxil.json` records it: its translation, and its partition verdict.
fn translate(p: &Program, assumed: stats::Assumptions, emit_to: Option<&Path>) -> Json {
    let mut entry = translated(p, assumed, emit_to);
    if let (Json::Obj(fields), Some(found)) = (&mut entry, partition(p)) {
        fields.insert("partition".to_owned(), found);
    }
    entry
}

/// One program's translation.
fn translated(p: &Program, assumed: stats::Assumptions, emit_to: Option<&Path>) -> Json {
    let error = |text: String| Json::obj([("error", Json::Str(text))]);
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

/// The programs translated under `v`, on `jobs` threads: `dxil.json` (and
/// with `emit` each `<hash>.<stage>.dxil`) in `out`, with the settings the
/// translator took (`emit::Options::settings`) and their digest.
pub(crate) fn write(
    v: &Variant,
    programs: &[Program],
    out: &Path,
    emit: bool,
    jobs: usize,
) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let made = crate::each(programs, jobs, |p| {
        emit::with_options(&v.options, || {
            translate(p, v.assumed, emit.then_some(out))
        })
    });
    let settings = v.options.settings().into_iter();
    let doc = Json::obj([
        ("kind", Json::from("dxil")),
        ("strategy", Json::from(v.name.as_deref())),
        ("translator", Json::from(larp_shader::SOURCES)),
        ("host", v.host.clone()),
        ("switches", v.switches.clone()),
        (
            "settings",
            Json::obj(settings.map(|(k, value)| (k, Json::Str(value)))),
        ),
        ("settings_digest", Json::from(v.options.digest().as_str())),
        (
            "programs",
            Json::obj(programs.iter().map(|p| p.key.clone()).zip(made)),
        ),
    ]);
    let path = out.join("dxil.json");
    std::fs::write(&path, doc.write()).with_context(|| format!("writing {}", path.display()))
}

/// The hidden `worker` command: one strategy (`LAB_STRATEGY`) of this
/// process's environment, as [`write`] writes it.
pub fn worker(paths: &[PathBuf], out: &Path, emit: bool, jobs: usize) -> Result<()> {
    let name = std::env::var("LAB_STRATEGY").ok();
    let v = variant(name.as_deref(), &|key| std::env::var(key).ok());
    write(&v, &dump::programs(paths)?, out, emit, jobs)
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

/// The translator's switches set in the shell, which no strategy takes.
fn left_in_the_shell() -> Vec<&'static str> {
    SWITCHES
        .iter()
        .copied()
        .filter(|name| std::env::var_os(name).is_some())
        .collect()
}

pub fn run(
    paths: &[PathBuf],
    names: &[String],
    file: Option<&Path>,
    out: &Path,
    emit: bool,
    jobs: usize,
    isolate: bool,
) -> Result<()> {
    let strategies = strategy::resolve(names, file)?;
    let left = left_in_the_shell();
    if !left.is_empty() {
        eprintln!(
            "not taken from the shell (a strategy sets its own switches): {}",
            left.join(", ")
        );
    }
    if isolate {
        return run_isolated(paths, &strategies, out, emit, jobs);
    }
    let programs = dump::programs(paths)?;
    let shell = |key: &str| std::env::var(key).ok();
    for s in &strategies {
        let dir = out.join(&s.name);
        let v = variant(Some(&s.name), &strategy_vars(s, shell));
        write(&v, &programs, &dir, emit, jobs)?;
        summary(&s.name, &dir)?;
    }
    Ok(())
}

/// The environment of strategy `s`'s own process (`worker`): the shell's
/// without the translator's switches, then the strategy's variables.
pub(crate) fn worker_env(worker: &mut Command, s: &strategy::Strategy) {
    for name in SWITCHES {
        worker.env_remove(name);
    }
    worker
        .envs(s.env.iter().map(|(k, v)| (k, v)))
        .env("LAB_STRATEGY", &s.name);
}

/// [`run`] with each strategy in a process of its own, `worker`
/// ([`worker_env`]).
fn run_isolated(
    paths: &[PathBuf],
    strategies: &[strategy::Strategy],
    out: &Path,
    emit: bool,
    jobs: usize,
) -> Result<()> {
    let exe = std::env::current_exe()?;
    let mut failed = Vec::new();
    for s in strategies {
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
        worker.args(paths);
        worker_env(&mut worker, s);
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
