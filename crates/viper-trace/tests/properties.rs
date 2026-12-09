//! Properties over many synthetic titles: each seed gives a different
//! shape and a different interleaving of its threads.

use viper_trace::deps::Deps;
use viper_trace::event::{Op, Trace};
use viper_trace::format::{decode, encode, encode_counted};
use viper_trace::mock::{Mock, Outcome, frame_hashes};
use viper_trace::replay::{MODES, Mode, replay};
use viper_trace::rng::Rng;
use viper_trace::synth::{Shape, UPDATE, generate};
use viper_trace::trim::trim;
use viper_trace::validate::validate;

const SEEDS: u64 = 200;

fn shape(seed: u64) -> Shape {
    let mut rng = Rng::new(seed ^ 0x5eed_5eed);
    Shape {
        seed,
        frames: 3 + rng.below(5) as u32,
        recorders: 1 + rng.below(5) as u32,
        draws: 1 + rng.below(10) as u32,
        page_size: *rng.pick(&[1024, 4096]),
    }
}

fn run(trace: &Trace, deps: &Deps, mode: Mode) -> Outcome {
    let mock = Mock::new(trace, deps).with_jitter();
    replay(trace, deps, mode, &mock);
    mock.finish()
}

#[test]
fn generated_traces_are_valid() {
    for seed in 0..SEEDS {
        let trace = generate(&shape(seed));
        let problems = validate(&trace);
        assert!(problems.is_empty(), "seed {seed}: {problems:?}");
    }
}

#[test]
fn traces_round_trip() {
    for seed in 0..SEEDS {
        let trace = generate(&shape(seed));
        let (bytes, sizes) = encode_counted(&trace);
        assert_eq!(sizes.total(), bytes.len() as u64, "seed {seed}");
        let back = decode(&bytes).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
        assert_eq!(back, trace, "seed {seed}");
        assert_eq!(encode(&back), bytes, "seed {seed}");
    }
}

#[test]
fn pages_are_stored_once() {
    for seed in 0..SEEDS {
        let trace = generate(&shape(seed));
        let named: usize = trace
            .events
            .iter()
            .map(|e| match &e.op {
                Op::MemoryWrite { pages, .. } => pages.len(),
                _ => 0,
            })
            .sum();
        assert!(
            trace.pages.len() < named,
            "seed {seed}: {} pages for {named} written",
            trace.pages.len()
        );
    }
}

#[test]
fn every_cut_trace_is_refused() {
    for seed in 0..20 {
        let bytes = encode(&generate(&Shape {
            frames: 2,
            recorders: 2,
            draws: 2,
            page_size: 1024,
            seed,
        }));
        let mut rng = Rng::new(seed);
        let cuts = (0..200).map(|_| rng.below(bytes.len() as u64) as usize);
        for cut in cuts.chain(bytes.len() - 16..bytes.len()) {
            assert!(
                decode(&bytes[..cut]).is_err(),
                "seed {seed}: accepted {cut} of {} bytes",
                bytes.len()
            );
        }
    }
}

#[test]
fn the_reader_accepts_only_what_it_writes() {
    for seed in 0..SEEDS {
        let mut rng = Rng::new(seed);
        let mut bytes = encode(&generate(&shape(seed)));
        for _ in 0..1 + rng.below(3) {
            let at = rng.below(bytes.len() as u64) as usize;
            bytes[at] ^= 1 << rng.below(8);
        }
        if let Ok(trace) = decode(&bytes) {
            assert_eq!(
                encode(&trace),
                bytes,
                "seed {seed}: a changed file read as another"
            );
        }
    }
}

#[test]
fn replays_respect_dependencies_and_agree() {
    let mut reordered = 0;
    for seed in 0..SEEDS {
        let trace = generate(&shape(seed));
        let deps = Deps::build(&trace);
        let reference = run(&trace, &deps, Mode::Serial);
        assert!(
            reference.violations.is_empty(),
            "seed {seed}: {:?}",
            reference.violations
        );
        for mode in MODES {
            let outcome = run(&trace, &deps, mode);
            assert!(
                outcome.violations.is_empty(),
                "seed {seed} {mode:?}: {:?}",
                outcome.violations
            );
            assert_eq!(outcome.work, reference.work, "seed {seed} {mode:?}");
            assert_eq!(
                frame_hashes(&trace, &outcome.work),
                frame_hashes(&trace, &reference.work)
            );
            if outcome.order != reference.order {
                assert_eq!(
                    mode,
                    Mode::Parallel,
                    "seed {seed}: only the parallel mode reorders"
                );
                reordered += 1;
            }
        }
    }
    assert!(
        reordered > SEEDS / 4,
        "parallel replays reordered only {reordered} of {SEEDS}"
    );
}

#[test]
fn conflicting_accesses_are_ordered() {
    for seed in 0..30 {
        let trace = generate(&Shape {
            frames: 3,
            ..shape(seed)
        });
        let deps = Deps::build(&trace);
        let n = trace.events.len();
        for b in 0..n {
            for a in 0..b {
                let conflict = deps.accesses[a]
                    .iter()
                    .any(|x| deps.accesses[b].iter().any(|y| x.conflicts(y)));
                if conflict || trace.events[a].thread == trace.events[b].thread {
                    assert!(
                        deps.ordered(a, b),
                        "seed {seed}: {a} {:?} and {b} {:?}",
                        trace.events[a],
                        trace.events[b]
                    );
                }
            }
        }
    }
}

#[test]
fn edges_point_back_and_waits_follow_signals() {
    for seed in 0..SEEDS {
        let trace = generate(&shape(seed));
        let deps = Deps::build(&trace);
        for (e, preds) in deps.preds.iter().enumerate() {
            assert!(preds.iter().all(|&(p, _)| p < e), "seed {seed}: event {e}");
        }
        assert!(
            deps.unreached.is_empty() && deps.stuck.is_empty(),
            "seed {seed}"
        );
        assert!(
            deps.executions.iter().all(|x| x.done.is_some()),
            "seed {seed}"
        );
    }
}

#[test]
fn trimmed_windows_are_valid_and_replay_the_same() {
    for seed in 0..SEEDS {
        let mut rng = Rng::new(seed ^ 0x7417);
        let trace = generate(&shape(seed));
        let frames = *trace.frames().last().expect("events");
        let first = rng.below(u64::from(frames) + 1) as u32;
        let last = first + rng.below(u64::from(frames - first) + 1) as u32;
        let window = trim(&trace, first..=last).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
        let problems = validate(&window);
        assert!(
            problems.is_empty(),
            "seed {seed} frames {first}..={last}: {problems:?}"
        );

        let frame_of = trace.frames();
        let start = frame_of
            .iter()
            .position(|&f| f >= first)
            .expect("the window's first event");
        let count = frame_of
            .iter()
            .filter(|f| (first..=last).contains(f))
            .count();
        let prologue = window.events.len() - count;
        let deps = Deps::build(&trace);
        let full = run(&trace, &deps, Mode::Serial);
        let in_window: Vec<_> = full
            .work
            .iter()
            .filter(|w| (start..start + count).contains(&w.event))
            .collect();

        let window_deps = Deps::build(&window);
        for mode in MODES {
            let outcome = run(&window, &window_deps, mode);
            assert!(
                outcome.violations.is_empty(),
                "seed {seed} {mode:?}: {:?}",
                outcome.violations
            );
            let replayed: Vec<_> = outcome
                .work
                .iter()
                .filter(|w| w.event >= prologue)
                .collect();
            assert_eq!(replayed.len(), in_window.len(), "seed {seed} {mode:?}");
            for (a, b) in replayed.iter().zip(&in_window) {
                assert_eq!(
                    (a.event - prologue, a.command, a.digest),
                    (b.event - start, b.command, b.digest)
                );
            }
        }
    }
}

#[test]
fn trimming_every_frame_changes_nothing() {
    for seed in 0..50 {
        let trace = generate(&shape(seed));
        let last = *trace.frames().last().expect("events");
        assert_eq!(
            trim(&trace, 0..=last).expect("a window"),
            trace,
            "seed {seed}"
        );
    }
}

/// Validation is sound for what the mock can show: a trace it passes
/// replays the same in every mode, even with the title's own waits taken
/// away.
#[test]
fn traces_without_the_titles_waits_pass_only_if_they_replay_the_same() {
    let (mut passed, mut refused) = (0, 0);
    for seed in 0..SEEDS {
        let mut trace = generate(&shape(seed));
        trace.events.retain(|e| !matches!(e.op, Op::CpuWait { .. }));
        renumber(&mut trace);
        if !validate(&trace).is_empty() {
            refused += 1;
            continue;
        }
        passed += 1;
        let deps = Deps::build(&trace);
        let reference = run(&trace, &deps, Mode::Serial);
        for _ in 0..3 {
            let outcome = run(&trace, &deps, Mode::Parallel);
            assert!(
                outcome.violations.is_empty(),
                "seed {seed}: {:?}",
                outcome.violations
            );
            assert_eq!(
                outcome.work, reference.work,
                "seed {seed}: passed, yet replays differ"
            );
        }
    }
    assert!(
        refused > 0,
        "no race found in {passed} traces without waits"
    );
}

fn renumber(trace: &mut Trace) {
    for (i, e) in trace.events.iter_mut().enumerate() {
        e.seq = i as u64;
    }
}

#[test]
fn update_thread_runs_in_every_frame() {
    let trace = generate(&Shape::new(1));
    let frames = trace.frames();
    let last = *frames.last().expect("events");
    for f in 0..=last {
        assert!(
            trace
                .events
                .iter()
                .zip(&frames)
                .any(|(e, &g)| g == f && e.thread == UPDATE),
            "frame {f}"
        );
    }
}

#[test]
fn sizes_by_kind_add_up() {
    let trace = generate(&Shape {
        frames: 8,
        recorders: 4,
        draws: 20,
        ..Shape::new(9)
    });
    let (bytes, sizes) = encode_counted(&trace);
    let events: u64 = sizes.events.values().map(|v| v.0).sum();
    assert_eq!(events, trace.events.len() as u64);
    assert_eq!(sizes.pages.0, trace.pages.len() as u64);
    assert_eq!(sizes.total(), bytes.len() as u64);
}
