//! The first runs of this crate's D3D12 code: `cargo test` runs them on the hardware
//! adapter and WARP, those there are (a CI runner has WARP alone). Each says what it
//! found. A missing device, compiler or feature is said and skipped, as `larp-shader`'s
//! `emit/buffer_tests.rs` does; what must hold on any D3D12 adapter is asserted; what
//! is a question for the card (the wave layout, float results) is printed.

/// What a test found, a line at a time, written past the test harness's capture: these
/// are this code's first runs, and a CI log shows what a passing test printed only so.
macro_rules! say {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        for line in format!($($arg)*).lines() {
            let _ = writeln!(std::io::stderr(), "viper-probe: {line}");
        }
    }};
}

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use larp_shader::emit::host::Host;

use crate::cli::Choice;
use crate::commands::{self, Session};
use crate::dxc::Dxc;
use crate::fixtures;
use crate::gpu::{self, Dispatch, Pipeline};
use crate::layout::{self, Variant};
use crate::semantic::{self, Ran};
use crate::text::{self, Adapter};

/// One GPU test at a time (several at once on WARP have hung `larp-shader`'s).
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

/// The devices the probes can run on, each said.
fn devices() -> Vec<(Host, Adapter)> {
    let mut found = Vec::new();
    for (label, choice) in [("hardware", Choice::Hardware), ("warp", Choice::Warp)] {
        match gpu::open(choice) {
            Ok((host, adapter)) => {
                say!("{label}: {}", adapter.line());
                found.push((host, adapter));
            }
            Err(why) => say!("no {label} device for the probes ({why}); skipped"),
        }
    }
    found
}

/// A session per device, its files in a folder of the test's own; none without dxc.
fn sessions(test: &str) -> Vec<Session> {
    let dxc = match Dxc::find() {
        Ok(dxc) => dxc,
        Err(why) => {
            say!("{why}; skipped");
            return Vec::new();
        }
    };
    say!("dxc: {} ({})", dxc.version, dxc.path.display());
    let dir = std::env::temp_dir()
        .join(format!("viper-probe-test-{}", std::process::id()))
        .join(test);
    std::fs::create_dir_all(&dir).expect("a folder for the test's files");
    devices()
        .into_iter()
        .map(|(host, adapter)| Session {
            host,
            adapter,
            dxc: dxc.clone(),
            dir: dir.clone(),
        })
        .collect()
}

fn source(session: &Session, name: &str, hlsl: &str) -> PathBuf {
    let path = session.dir.join(name);
    std::fs::write(&path, hlsl).expect("the shader's source");
    path
}

/// Whether the session's dxc builds `hlsl`, the smallest shader with `feature`; said
/// where it does not. What needs the feature is then skipped: a compiler without it is
/// no fault of the runner's.
fn builds(session: &Session, feature: &str, hlsl: &str) -> bool {
    let path = source(session, "feature.hlsl", hlsl);
    match session.dxc.compile(
        &path,
        "main",
        "cs_6_6",
        &[],
        &session.dir.join("feature.dxil"),
    ) {
        Ok(_) => true,
        Err(why) => {
            say!(
                "this dxc builds no {feature} ({}); skipped",
                why.lines().last().unwrap_or_default()
            );
            false
        }
    }
}

const SHADER_MODEL_6_6: &str = "[numthreads(1, 1, 1)]\nvoid main() {}\n";

#[test]
fn the_adapters_are_listed() {
    let _one = alone();
    match gpu::list() {
        Ok(lines) => say!("{}", lines.join("\n")),
        Err(why) => say!("{why}; skipped"),
    }
    if devices().is_empty() {
        say!("no adapter with shader model 6.6; skipped");
    }
}

/// Every binding in one shader: a thread stores its `SV_GroupIndex`, and a dword of
/// `t0` plus two of `b0`.
const TRIVIAL: &str = "\
ByteAddressBuffer rows : register(t0);
RWByteAddressBuffer results : register(u0);
cbuffer Constants : register(b0) { uint k0; uint k1; uint k2; uint k3; };

[numthreads(64, 1, 1)]
void main(uint3 group : SV_GroupID, uint index : SV_GroupIndex)
{
    uint flat = 64 * group.x + index;
    results.Store(8 * flat, index);
    results.Store(8 * flat + 4, rows.Load(4 * flat) + k0 + k3);
}
";

#[test]
fn a_trivial_shader_stores_its_group_index() {
    let _one = alone();
    for session in sessions("trivial") {
        if !builds(&session, "shader model 6.6", SHADER_MODEL_6_6) {
            continue;
        }
        let name = &session.adapter.name;
        let pipeline = session
            .pipeline(&source(&session, "trivial.hlsl", TRIVIAL), &[], "trivial")
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        let input: Vec<u32> = (0..192).map(|flat| 7 * flat + 1).collect();
        let dispatches = [
            Dispatch {
                constants: [0x100, 0xBAD, 0xBAD, 0x2_0000],
                groups: [3, 1, 1],
            },
            Dispatch {
                constants: [1, 0xBAD, 0xBAD, 2],
                groups: [3, 1, 1],
            },
        ];
        let stored = gpu::run(&session.host, &pipeline, &input, 2 * 192, &dispatches)
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        assert_eq!(stored.len(), 2);
        for (d, stored) in dispatches.iter().zip(&stored) {
            let expected: Vec<u32> = (0..192)
                .flat_map(|flat| {
                    [
                        flat % 64,
                        input[flat as usize] + d.constants[0] + d.constants[3],
                    ]
                })
                .collect();
            assert_eq!(stored, &expected, "{name}: constants {:x?}", d.constants);
        }
        say!(
            "{name}: 192 threads stored their group index, their input dword and their constants, in two dispatches"
        );
    }
}

/// What the load's thread dispatches in the tests: little, WARP runs it on the CPU.
const LIGHT: Dispatch = Dispatch {
    constants: [16, 0, 0, 0],
    groups: [16, 1, 1],
};

/// The wave-layout probe on waves of the adapter's smallest size, one variant under
/// load (on a card). Asserted: the records are well-formed. Printed: whether the adapter's waves
/// are consecutive runs of the group (on WARP this is not the project's question).
#[test]
fn the_wave_layout_probe_stores_well_formed_records() {
    let _one = alone();
    for session in sessions("layout") {
        let (name, wave) = (&session.adapter.name, session.adapter.wave_lanes[0]);
        if !(wave.is_power_of_two() && (4..=128).contains(&wave)) {
            say!(
                "{name}: its smallest wave has {wave} lanes, which WaveSize cannot require; skipped"
            );
            continue;
        }
        if !builds(
            &session,
            "WaveSize shader",
            &format!("[WaveSize({wave})]\n[numthreads({wave}, 1, 1)]\nvoid main() {{}}\n"),
        ) {
            continue;
        }
        let probe = source(&session, "wave_layout.hlsl", layout::SOURCE);
        let load = session.pipeline(&source(&session, "load.hlsl", layout::LOAD), &[], "load");
        let mut ran = 0;
        for (threads, diverge, under_load) in [
            ([64, 1], false, false),
            ([8, 4], true, false),
            // (under load on a card only: see `Session::layout_variant`)
            ([8, 8], true, !session.adapter.software),
        ] {
            let v = Variant {
                wave,
                threads,
                diverge,
                load: under_load,
            };
            let dispatches = match session.layout_variant(&probe, &load, LIGHT, &v) {
                Ok(dispatches) => dispatches,
                // (a host may refuse a pipeline that requires a wave size: said, and no
                // fault of the runner's, whose pipelines the trivial shader's test makes)
                Err(why) if why.starts_with("the pipeline:") => {
                    say!("{name}: {}: not run: {why}", v.label());
                    continue;
                }
                Err(why) => panic!("{name}: {}: {why}", v.label()),
            };
            assert_eq!(dispatches.len(), layout::REPEATS);
            for dwords in &dispatches {
                layout::well_formed(&v, dwords)
                    .unwrap_or_else(|why| panic!("{name}: {}: {why}", v.label()));
            }
            say!(
                "{name}: {}: {}",
                v.label(),
                layout::outcome(&v, &dispatches).line()
            );
            let waves: Vec<[u32; 3]> = dispatches[0]
                .chunks_exact(layout::RECORD)
                .take(16)
                .map(|r| [r[1], r[3], r[4]])
                .collect();
            say!("  the first threads' (lane, wave's first thread, lanes running): {waves:?}");
            ran += 1;
        }
        say!("{name}: {ran} of 3 variants ran");
    }
}

/// Variants whose answer is two's complement arithmetic alone: held against the table.
const EXACT: [u32; 8] = [6, 9, 12, 17, 19, 25, 40, 47];

/// A few rows of the semantic probe. Asserted: the integer variants store what the
/// table says (rows from threads, and for the uniform variants from the constant
/// buffer). Printed, not asserted: the float variants (a host may differ from the
/// console on NaNs, and on denormals) and the first-lane read (the host's waves).
#[test]
fn semantic_rows_run_and_integer_rows_agree_with_the_table() {
    let _one = alone();
    let dump = semantic::dump(fixtures::ROWS);
    for session in sessions("semantic") {
        if !builds(&session, "shader model 6.6", SHADER_MODEL_6_6) {
            continue;
        }
        let name = &session.adapter.name;
        let probe = source(&session, "semantic_probe.hlsl", semantic::SOURCE);
        let (mut ran, mut compared) = (Vec::new(), Vec::new());
        for p in semantic::probes()
            .into_iter()
            .filter(|p| fixtures::PROBES.contains(&p.index))
        {
            let rows: Vec<semantic::Row> = dump
                .rows
                .iter()
                .filter(|row| row.probe == p.index)
                .copied()
                .collect();
            let got = session
                .semantic_variant(&probe, &p, &rows)
                .unwrap_or_else(|why| panic!("{name}: probe {}: {why}", p.index));
            assert_eq!(got.len(), rows.len());
            let outcome = semantic::compare(&p, &rows, &got, session.adapter.wave_lanes);
            if EXACT.contains(&p.index) {
                assert!(
                    matches!(&outcome, Ran::Compared { differ, .. } if differ.is_empty()),
                    "{name}: {}",
                    semantic::report(&[(p.clone(), outcome.clone())], &[])
                );
            }
            ran.push((p.clone(), outcome));
            compared.push((p, rows, got));
        }
        say!(
            "{name}:\n{}{}",
            semantic::report(&ran, &[]),
            semantic::n2(&compared)
        );
    }
}

/// The proof of concept's eligible program as the two containers `VIR_EMIT_DUMP`
/// writes: both forms must store what the console interpreter stores, on any adapter
/// and however it groups threads into waves (integer arithmetic and wave operations).
#[test]
fn the_proof_of_concept_containers_store_what_the_console_stores() {
    let _one = alone();
    let cases = text::cases(fixtures::CASES).expect("the cases");
    for (host, adapter) in devices() {
        for (form, container) in [
            ("per-lane", fixtures::PER_LANE),
            ("wave-faithful", fixtures::WAVE_FAITHFUL),
        ] {
            let pipeline = Pipeline::new(&host, container, larp_shader::emit::ROOT_CBV_SPACE)
                .unwrap_or_else(|why| panic!("{}: the {form} form: {why}", adapter.name));
            for (n, case) in cases.iter().enumerate() {
                let stored = commands::run_case(&host, &pipeline, case).unwrap_or_else(|why| {
                    panic!("{}: the {form} form, case {n}: {why}", adapter.name)
                });
                case.stored(&stored).unwrap_or_else(|why| {
                    panic!("{}: the {form} form, case {n}: {why}", adapter.name)
                });
            }
            say!(
                "{}: the {form} form stores what the console stores in {} cases",
                adapter.name,
                cases.len()
            );
        }
    }
}

#[test]
fn a_shader_dxc_refuses_is_an_error_with_its_message() {
    let Ok(dxc) = Dxc::find() else { return };
    let dir = std::env::temp_dir().join(format!("viper-probe-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    std::fs::write(dir.join("broken.hlsl"), "void main() { nonsense; }\n").expect("a source");
    let refused = dxc
        .compile(
            &dir.join("broken.hlsl"),
            "main",
            "cs_6_0",
            &[],
            &dir.join("broken.dxil"),
        )
        .expect_err("refused");
    assert!(refused.starts_with("dxc refused"), "{refused}");
}

/// The measurement session on WARP: timestamps resolve, a pair alone and a dispatch take
/// some time or none (never a negative one), the calibration moves forward, and a
/// validation dispatch stores what the CPU reference says. Plumbing, never timing.
#[test]
fn the_measurement_session_times_and_counts_on_warp() {
    use crate::bench::{Bench, Binding, Shape};
    use crate::lab::kernels::{self, SENTINEL, ZERO};
    let _one = alone();
    let Ok(dxc) = Dxc::find() else {
        say!("no dxc; skipped");
        return;
    };
    let mut bench = match Bench::open(Choice::Warp) {
        Ok(bench) => bench,
        Err(why) => {
            say!("no WARP session ({why}); skipped");
            return;
        }
    };
    say!(
        "WARP: timestamps at {} Hz, the counter at {} Hz",
        bench.frequency,
        bench.qpc_frequency
    );
    assert!(bench.frequency > 0 && bench.qpc_frequency > 0);
    let w = kernels::workload("valu", &kernels::reference()).expect("the reference kernel");
    let dir = std::env::temp_dir().join(format!("viper-probe-bench-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    std::fs::write(dir.join("k.hlsl"), w.kernel().source).expect("the source");
    let dxil = dxc
        .compile(
            &dir.join("k.hlsl"),
            "main",
            "cs_6_6",
            &[],
            &dir.join("k.dxil"),
        )
        .expect("compiled");
    let pipeline = Pipeline::new(&bench.host, &dxil, 0).expect("a pipeline");
    let data = w.input();
    let input = bench.upload(&data).expect("the input");
    let output = bench.output(w.out_dwords(2)).expect("the output");
    let b = Binding {
        pipeline: &pipeline,
        input: &input,
        output: &output,
        constants: [2, ZERO, SENTINEL, w.param()],
        groups: [2, 1, 1],
    };
    let (got, invocations) = bench.validate(&b, w.out_dwords(2)).expect("validated");
    assert_eq!(got, w.expected(&data, 2, 2));
    say!("WARP: {invocations} compute invocations counted for 512 threads");
    let before = bench.calibration().expect("a calibration");
    for shape in [
        Shape::Stamps,
        Shape::Isolated,
        Shape::Chained {
            n: 3,
            barrier: false,
        },
        Shape::Chained {
            n: 3,
            barrier: true,
        },
    ] {
        let samples = bench.measure(&b, shape, 4).expect("timed");
        assert_eq!(samples.len(), 4);
        assert!(
            samples.iter().all(|ns| ns.is_finite() && *ns >= 0.0),
            "{shape:?}: {samples:?}"
        );
        say!("WARP: {shape:?}: {samples:?} ns");
    }
    bench.warm(&b, 2).expect("warmed");
    let after = bench.calibration().expect("a calibration");
    assert!(after.1 > before.1, "{before:?} {after:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every built-in experiment in its smoke form on WARP, end to end: kernels built,
/// validated against their CPU reference, timed in rounds, written as records. Asserted:
/// every record is a well-formed `viper.run/1` line, none failed its CPU reference, and
/// each experiment measured something. Its times are WARP's and mean nothing.
#[test]
fn every_experiment_runs_in_smoke_mode_on_warp() {
    use crate::lab::{builtin, record};
    let _one = alone();
    if Dxc::find().is_err() || gpu::open(Choice::Warp).is_err() {
        say!("no dxc or no WARP device with shader model 6.6; skipped");
        return;
    }
    let root = std::env::temp_dir().join(format!("viper-probe-lab-{}", std::process::id()));
    let mut wrong = Vec::new();
    for name in builtin::names() {
        let out = root.join(name);
        let args = crate::cli::Experiment {
            spec: name.to_owned(),
            adapter: Choice::Warp,
            out: Some(out.clone()),
            smoke: true,
            plan_only: false,
            rga: None,
            asic: "gfx1031".to_owned(),
            amdxc: None,
            clock: "normal".to_owned(),
            conditions: vec![("ci".to_owned(), "warp-smoke".to_owned())],
            seed: None,
        };
        if let Err(why) = crate::experiment::run(&args) {
            wrong.push(format!("{name}: {why}"));
            continue;
        }
        let text = std::fs::read_to_string(out.join("records.jsonl")).expect("records.jsonl");
        let mut measured = 0;
        for line in text.lines() {
            let run = match record::check(line) {
                Ok(run) => run,
                Err(why) => {
                    wrong.push(format!("{name}: {why}: {line}"));
                    continue;
                }
            };
            let reason = run.reason.clone().unwrap_or_default();
            say!(
                "{name}: {}: {} {reason}",
                run.variant.name,
                record::word(run.status)
            );
            if run.status == record::Status::Failed {
                wrong.push(format!("{name}: {}: {reason}", run.variant.name));
            }
            measured += usize::from(!run.samples.is_empty());
        }
        if measured == 0 {
            wrong.push(format!("{name}: nothing was measured"));
        }
    }
    let _ = std::fs::remove_dir_all(&root);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
