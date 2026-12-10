//! `viper-probe replay --time`: the variants judged `ok` timed on the measurement session
//! as the lab's experiments are (`crate::experiment`): the session warmed by the reference
//! kernel, each variant warmed and its block sized, then rounds in a shuffled order of
//! every variant still running and the reference kernel, until the stopping rule says
//! enough. Samples are screened by their round's reference. A variant whose verdict is not
//! `ok` is never timed: its record says why. `--time-differing` lets an `output-mismatch`
//! through, its record marked `output=differs`. `records.jsonl` (`viper.run/1`) and
//! `rounds.txt` in the records folder.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use viper_capture::{Package, Replayed};
use windows::Win32::Graphics::Direct3D12::{ID3D12PipelineState, ID3D12Resource};

use super::d3d12::{Pass, Replayer};
use super::{Replay, Variant, calibration, card_time, outcome, timing};
use crate::bench::{Bench, Binding, Shape, Work};
use crate::dxc::Dxc;
use crate::experiment::{REFERENCE, REFERENCE_SMOKE};
use crate::gpu::Pipeline;
use crate::lab::analysis::{self, Outcome};
use crate::lab::json::Json;
use crate::lab::kernels::{self, SENTINEL, ZERO};
use crate::lab::out_dir;
use crate::lab::plan::{self, Item};
use crate::lab::record::{self, Fields, Run, Session, Status, num, text};
use crate::lab::spec::{MAX_BLOCK_MS, Mode, Spec};
use crate::lab::stats::{self, Progress, Stopping};

/// The reference kernel of every round, made as `experiment` makes it.
struct Reference {
    pipeline: Pipeline,
    input: ID3D12Resource,
    output: ID3D12Resource,
    constants: [u32; 4],
    groups: u32,
}

impl Reference {
    fn binding(&self) -> Binding<'_> {
        Binding {
            pipeline: &self.pipeline,
            input: &self.input,
            output: &self.output,
            constants: self.constants,
            groups: [self.groups, 1, 1],
        }
    }
}

const REFERENCE_SHAPE: Shape = Shape::Chained {
    n: 1,
    barrier: false,
};

fn write(path: &Path, text: impl AsRef<[u8]>) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn reference(
    bench: &mut Bench,
    dxc: &Dxc,
    dir: &Path,
    smoke: bool,
) -> Result<(Reference, Outcome), String> {
    let params = kernels::reference();
    let w = kernels::workload("valu", &params)?;
    let kernel = w.kernel();
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let source = dir.join("reference.hlsl");
    write(&source, &kernel.source)?;
    let dxil = dxc.compile_with(
        &source,
        "main",
        &kernel.profile,
        &[],
        &kernel.args,
        &dir.join("reference.dxil"),
    )?;
    let (groups, iterations) = if smoke { REFERENCE_SMOKE } else { REFERENCE };
    let r = Reference {
        pipeline: Pipeline::new(&bench.host, &dxil, 0)?,
        input: bench.upload(&w.input())?,
        output: bench.output(w.out_dwords(groups))?,
        constants: [iterations, ZERO, SENTINEL, w.param()],
        groups,
    };
    let mut o = Outcome::new("reference", "reference", &params, None);
    o.params.insert("groups".to_owned(), num(groups));
    o.params.insert("iterations".to_owned(), num(iterations));
    o.conditions.insert(
        "mode".to_owned(),
        text(
            &Mode::Chained {
                n: 1,
                barrier: false,
            }
            .name(),
        ),
    );
    Ok((r, o))
}

fn shape(mode: Mode) -> Shape {
    match mode {
        Mode::Chained { n, barrier } => Shape::Chained { n, barrier },
        Mode::Restored { n } => Shape::Restored { n },
        Mode::Isolated | Mode::ShaderClock => Shape::Isolated,
    }
}

/// The samples a list holds: as many as fit the plan's budget at the wall time of a list
/// of one (restores and read-backs included); an error past what a list may take.
fn block(bench: &mut Bench, w: &impl Work, shape: Shape, spec: &Spec) -> Result<u32, String> {
    let begun = Instant::now();
    let ns = bench.measure(w, shape, 1)?[0];
    let wall = begun.elapsed().as_secs_f64() * 1e9;
    if ns > MAX_BLOCK_MS * 1e6 {
        return Err(format!(
            "a sample takes {:.0} ms, past the {MAX_BLOCK_MS} ms a command list may take",
            ns / 1e6
        ));
    }
    Ok(plan::block(
        ns.max(wall),
        spec.rounds.block_ms,
        spec.rounds.max_block.min(shape.samples_per_list()),
    ))
}

/// One block of `w` into `o`, in nanoseconds a dispatch; its wall time.
fn sample(
    bench: &mut Bench,
    w: &impl Work,
    (shape, block, dispatches): (Shape, u32, u32),
    o: &mut Outcome,
    round: u32,
) -> Result<f64, String> {
    if let Ok(pair) = bench.calibration() {
        o.calibrations.push(pair);
    }
    let begun = Instant::now();
    for ns in bench.measure(w, shape, block)? {
        o.samples.push(ns / f64::from(dispatches));
        o.rounds.push(round);
    }
    Ok(begun.elapsed().as_secs_f64())
}

/// A variant ready to time: its pass, its outcome's place, its block.
struct Timed<'a> {
    pass: Pass<'a>,
    n: usize,
    block: u32,
}

/// The rounds, until every variant's rule stops it or the rounds run out: how many.
fn rounds(
    bench: &mut Bench,
    spec: &Spec,
    items: &[Timed],
    reference: (&Binding, u32),
    (outcomes, reference_outcome): (&mut [Outcome], &mut Outcome),
    log: &mut String,
) -> Result<u32, String> {
    let (timed, dispatches) = (shape(spec.mode), spec.mode.dispatches());
    let mut stopping: Vec<Stopping> = items.iter().map(|_| Stopping::new(spec.stop)).collect();
    let mut active: Vec<usize> = (0..items.len()).collect();
    let mut round = 0;
    while !active.is_empty() && round < spec.rounds.max_rounds {
        let order = plan::round(spec.rounds.seed, 0, round, &active);
        let names: Vec<&str> = (order.iter())
            .map(|item| match item {
                Item::Reference => "reference",
                Item::Variant(i) => &outcomes[items[*i].n].name,
            })
            .collect();
        *log += &format!("round {round}: {}\n", names.join(" "));
        for item in order {
            let started_us = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_micros();
            let Item::Variant(i) = item else {
                let wall = sample(
                    bench,
                    reference.0,
                    (REFERENCE_SHAPE, reference.1, 1),
                    reference_outcome,
                    round,
                )?;
                let _ = writeln!(log, "block {round} reference {started_us} {wall:.6}");
                continue;
            };
            let it = &items[i];
            let before = outcomes[it.n].samples.len();
            let wall = sample(
                bench,
                &it.pass,
                (timed, it.block, dispatches),
                &mut outcomes[it.n],
                round,
            )?;
            let _ = writeln!(
                log,
                "block {round} {} {started_us} {wall:.6}",
                outcomes[it.n].name
            );
            for &ns in &outcomes[it.n].samples[before..] {
                stopping[i].push(ns);
            }
            stopping[i].elapse(wall);
        }
        active.retain(|&i| stopping[i].progress() == Progress::Running);
        round += 1;
    }
    for (i, it) in items.iter().enumerate() {
        let o = &mut outcomes[it.n];
        o.counter("rounds", f64::from(round));
        o.counter("block", f64::from(it.block));
        o.counter("dispatches_per_block", f64::from(it.block * dispatches));
        if stopping[i].progress() != Progress::Converged {
            let noise = stats::noise(&stopping[i].samples);
            o.refuse(
                Status::Timeout,
                format!(
                    "noise {:.2} % still over {:.2} % when it stopped; samples kept",
                    100.0 * noise,
                    100.0 * spec.stop.noise
                ),
            );
        }
    }
    Ok(round)
}

/// The base's record set beside the game's time of the same program (`--card-times`).
fn calibrate(p: &Package, path: &Path, run: &mut Run) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let doc: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let program = &p.manifest.program.hash;
    let card = card_time(&doc, program)
        .ok_or(format!("{}: no time for program {program}", path.display()))?;
    let dispatches = (p.manifest.calls_in_frame())
        .ok_or("the package does not say its dispatches or draws in the frame")?;
    let replay = run
        .summary
        .as_ref()
        .map(|s| s.median)
        .ok_or("the base was not timed")?;
    let found = calibration(card, dispatches, replay);
    println!(
        "calibration: the game {:.0} ns a dispatch ({card:.3} ms a frame over {dispatches} dispatches), the replay {replay:.0} ns, ratio {:.2}",
        found[2].1, found[3].1
    );
    run.counters.extend(found);
    Ok(())
}

fn conditions(bench: &Bench, args: &Replay, p: &Package) -> Fields {
    let (gpu, cpu) = bench.calibration().unwrap_or_default();
    Fields::from([
        ("clocks".to_owned(), text(&args.clock)),
        (
            "restore_source".to_owned(),
            text(args.restore_source.name()),
        ),
        ("timestamp_hz".to_owned(), num(bench.frequency as f64)),
        ("qpc_hz".to_owned(), num(bench.qpc_frequency as f64)),
        (
            "calibration".to_owned(),
            Json::List(vec![num(gpu as f64), num(cpu as f64)]),
        ),
        (
            "software_adapter".to_owned(),
            Json::Bool(bench.adapter.software),
        ),
        ("smoke".to_owned(), Json::Bool(args.smoke)),
        ("adapter".to_owned(), text(&bench.adapter.line())),
        ("package".to_owned(), text(&p.manifest.program.hash)),
    ])
}

/// The variants of `judged` their outcome lets through (`ok`, or `output-mismatch` with
/// `--time-differing`), timed; every variant's record and the reference kernel's written.
pub fn time(
    bench: &mut Bench,
    replayer: &Replayer,
    p: &Package,
    all: &[Variant],
    judged: &[(Replayed, Option<ID3D12PipelineState>)],
    args: &Replay,
) -> Result<(), String> {
    let started = (
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        Instant::now(),
    );
    let spec = timing(&p.manifest.program.hash, args.mode, args.seed, args.smoke)?;
    let out = args.records.clone().unwrap_or_else(|| out_dir(&spec.name));
    let dxc = Dxc::find()?;
    let (reference, mut reference_outcome) =
        reference(bench, &dxc, &out.join("kernels"), args.smoke)?;
    let mut outcomes: Vec<Outcome> = all
        .iter()
        .zip(judged)
        .map(|(v, (r, _))| outcome(p, v, r, spec.mode, args.time_differing))
        .collect();
    let session_until = Instant::now() + Duration::from_secs_f64(spec.warmup.ms / 1e3);
    loop {
        bench.warm(&reference.binding(), 1)?;
        if Instant::now() >= session_until {
            break;
        }
    }
    let mut items = Vec::new();
    for (n, (_, pso)) in judged.iter().enumerate() {
        let Some(pso) = pso.as_ref().filter(|_| outcomes[n].status == Status::Ok) else {
            continue;
        };
        let pass = Pass {
            replayer,
            pso,
            read: false,
        };
        for _ in 0..spec.warmup.runs.max(1) {
            bench.warm(&pass, 1)?;
        }
        match block(bench, &pass, shape(spec.mode), &spec) {
            Ok(block) => items.push(Timed { pass, n, block }),
            Err(why) if bench.stopped() => return Err(why),
            Err(why) => outcomes[n].refuse(Status::Refused, why),
        }
    }
    // The positions within a native list must have the same weight for A and B.
    if let Some(block) = items.iter().map(|it| it.block).min() {
        let block = block.min(args.block_limit.unwrap_or(u32::MAX));
        for it in &mut items {
            it.block = block;
        }
    }
    let binding = reference.binding();
    let reference_block = block(bench, &binding, REFERENCE_SHAPE, &spec)?;
    let mut log = String::new();
    let made = rounds(
        bench,
        &spec,
        &items,
        (&binding, reference_block),
        (&mut outcomes, &mut reference_outcome),
        &mut log,
    )?;
    reference_outcome.counter("rounds", f64::from(made));
    let clock = (bench.frequency, bench.qpc_frequency);
    let deviations = analysis::deviations(&reference_outcome);
    let mut runs: Vec<Run> = outcomes
        .iter()
        .enumerate()
        .map(|(n, o)| analysis::record(&spec, o, &deviations, 0, n, clock))
        .collect();
    if let (Some(path), Some(base)) = (&args.card_times, runs.first_mut()) {
        calibrate(p, path, base)?;
    }
    runs.push(analysis::record(
        &spec,
        &reference_outcome,
        &BTreeMap::new(),
        0,
        outcomes.len(),
        clock,
    ));
    let session = Session {
        provenance: record::provenance(started.0, started.1.elapsed().as_secs_f64()),
        host: record::host(&bench.adapter.name, bench.adapter.driver.as_deref()),
        toolchain: BTreeMap::from([
            ("dxc".to_owned(), dxc.version.clone()),
            (
                "viper-probe".to_owned(),
                env!("CARGO_PKG_VERSION").to_owned(),
            ),
        ]),
        conditions: conditions(bench, args, p),
    };
    let lines: String = runs.iter().map(|r| r.line(&session) + "\n").collect();
    write(&out.join("records.jsonl"), lines)?;
    write(&out.join("rounds.txt"), &log)?;
    for r in &runs {
        println!("{}", analysis::line(r));
    }
    println!(
        "{} records written to {}",
        runs.len(),
        out.join("records.jsonl").display()
    );
    Ok(())
}
