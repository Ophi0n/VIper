//! `autolab` on the Mac: the choice of winners from fabricated records, the variants of
//! synthetic packages, `run` with a stand-in for `viper-probe`, `verify` on fabricated
//! run folders. And, where `VIPER_PROBE` names a built `viper-probe` (Windows CI, on
//! WARP), `run` end to end over a synthetic package. No time here is a measurement.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use clap::Parser;
use larp_shader::emit::{self, HostModel, Options, ROOT_CBV_SPACE, USER_DATA_SPACE};
use serde_json::Value;
use viper_capture::synthetic::{self, Layout, Synthetic, Written};
use viper_capture::{
    Argument, HeapView, Manifest, Output, Package, Parameter, REPLAY_SCHEMA, Replayed, Resource,
    RootLayout, SCHEMA, SamplerHeap, Span, Translation, Verdict, View, ViewHeap, Writer, shader,
};
use viper_record::ratio::student_log_ratio;
use viper_record::{BenchRef, Host, Provenance, Record, Run, Status, Summary, Variant};

use super::probe::{Executable, Probe};
use super::run::RunArgs;
use super::select::{BASE, CALIBRATION, Process, TWIN, blocks, judge, ratio};
use super::verify::{VerifyArgs, refusal};
use super::*;

/// A fresh folder outside any repository, for one test.
fn folder(test: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir()
        .join(format!("viper-lab-autolab-{}", std::process::id()))
        .join(format!("{test}-{}", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

fn parse(words: &[&str]) -> Result<Command, clap::Error> {
    Cli::try_parse_from([&["autolab"], words].concat()).map(|c| c.command)
}

fn command(words: &[&str]) -> Command {
    parse(words).expect("parsed")
}

fn run_args(words: &[&str]) -> RunArgs {
    match command(&[&["run"], words].concat()) {
        Command::Run(args) => *args,
        _ => panic!("not run"),
    }
}

// The choice of winners.

const DRIFT: [f64; 12] = [
    1.00, 1.02, 0.99, 1.01, 1.00, 0.98, 1.03, 1.00, 0.99, 1.01, 1.00, 1.02,
];

/// A timed record of `name`: a block of four samples a round, each round's near
/// `1000 × DRIFT × factor`.
fn timed(name: &str, settings: &str, factors: &[f64]) -> Run {
    let samples: Vec<f64> = (factors.iter().zip(DRIFT.iter().cycle()))
        .flat_map(|(f, d)| (0..4).map(move |i| 1000.0 * d * f * (1.0 + 0.0005 * f64::from(i))))
        .collect();
    Run {
        run_id: String::new(),
        plan: None,
        bench: BenchRef {
            id: "gpu.replay".to_owned(),
            version: 1,
            params: BTreeMap::new(),
        },
        variant: Variant {
            name: name.to_owned(),
            settings: BTreeMap::from([("settings".to_owned(), Value::from(settings))]),
        },
        provenance: Provenance {
            tool: "viper-probe".to_owned(),
            ..Provenance::default()
        },
        host: Host::default(),
        toolchain: BTreeMap::new(),
        conditions: BTreeMap::new(),
        status: Status::Ok,
        reason: None,
        unit: "ns".to_owned(),
        summary: Summary::of(&samples),
        counters: BTreeMap::from([("block".to_owned(), 4.0)]),
        samples,
    }
    .sealed()
}

/// `n` rounds at `factor`, every other one `spread` above and the others below.
fn rounds(n: usize, factor: f64, spread: f64) -> Vec<f64> {
    let side = |i: usize| if i.is_multiple_of(2) { 1.0 } else { -1.0 };
    (0..n).map(|i| factor + side(i) * spread).collect()
}

fn verdict(name: &str, settings: &str, verdict: Verdict) -> Replayed {
    Replayed {
        schema: REPLAY_SCHEMA.to_owned(),
        package: "p".to_owned(),
        program: "0123456789abcdef".to_owned(),
        variant: name.to_owned(),
        dxil: format!("dxil of {settings}"),
        settings_digest: Some(blake3::hash(settings.as_bytes()).to_hex().to_string()),
        settings: Some(settings.to_owned()),
        adapter: "fabricated".to_owned(),
        verdict,
        reason: (verdict != Verdict::Ok).then(|| "fabricated".to_owned()),
        outputs: Vec::new(),
        differing_dwords: None,
    }
}

const WINNER: &str = "LARP_JOIN_EDGES=0";
const NOISY: &str = "LARP_LOOP_EXIT=0";
const ONCE: &str = "LARP_WAVE_FLOW=proven";
const WRONG: &str = "LARP_LEGACY_MUL_FORM=or";

fn verdicts() -> Vec<Replayed> {
    let translated = |s: &str, v| verdict(&format!("translate:{s}"), s, v);
    vec![
        verdict(BASE, "as-captured", Verdict::Ok),
        translated(WINNER, Verdict::Ok),
        translated(NOISY, Verdict::Ok),
        translated(ONCE, Verdict::Ok),
        translated(WRONG, Verdict::OutputMismatch),
    ]
}

/// A process of twelve rounds: the twin at `twin`, a clear winner at 0.90, a noisy
/// variant about 0.95, one at `once`; the variant judged wrong untimed.
fn process(seed: u64, twin: f64, once: f64) -> Process {
    let mut base = timed(BASE, "as-captured", &rounds(12, 1.0, 0.0));
    base.counters.extend([
        (CALIBRATION[0].to_owned(), 0.5),
        (CALIBRATION[1].to_owned(), 4.0),
    ]);
    let runs = vec![
        base,
        timed(TWIN, "as-captured", &rounds(12, twin, 0.002)),
        timed(
            &format!("translate:{WINNER}"),
            WINNER,
            &rounds(12, 0.90, 0.003),
        ),
        timed(
            &format!("translate:{NOISY}"),
            NOISY,
            &rounds(10, 0.95, 0.15),
        ),
        timed(&format!("translate:{ONCE}"), ONCE, &rounds(12, once, 0.003)),
    ];
    Process { seed, runs }
}

fn find<'a>(p: &'a select::Program, settings: &str) -> &'a select::Judged {
    (p.variants.iter())
        .find(|j| j.settings.as_deref() == Some(settings))
        .unwrap_or_else(|| panic!("no {settings}"))
}

#[test]
fn a_winner_beats_the_base_in_every_process_beyond_delta() {
    let processes = [process(1, 1.0, 0.90), process(2, 1.0, 1.00)];
    let p = judge(&verdicts(), &processes, 0.02, &[]);
    assert!(p.aa_equivalent, "{:?}", p.aa);
    assert_eq!(p.variants.len(), 4, "the base is no variant");
    let winner = find(&p, WINNER);
    assert!(winner.winner, "{}", winner.why);
    let r = winner.processes[0].as_ref().unwrap().ratio.clone().unwrap();
    assert!((r.estimate - 0.90).abs() < 0.005 && r.high < 0.98, "{r:?}");
    assert_eq!(winner.processes[0].as_ref().unwrap().pairs, 12);
    let gain = p.gain_ms(winner).expect("an estimate");
    assert!(
        (gain - 0.05).abs() < 0.002,
        "0.5 ms a frame × (1 - 0.90): {gain}"
    );
    let noisy = find(&p, NOISY);
    assert!(!noisy.winner && noisy.why.contains("does not lie below 1 - δ"));
    let once = find(&p, ONCE);
    assert!(
        !once.winner && once.why.starts_with("process 2"),
        "{}",
        once.why
    );
    assert!(
        once.processes[0]
            .as_ref()
            .unwrap()
            .ratio
            .as_ref()
            .unwrap()
            .high
            < 0.98
    );
    let wrong = find(&p, WRONG);
    assert!(!wrong.winner && wrong.why.contains("output-mismatch"));
    assert!(wrong.processes.iter().all(Option::is_none));
    assert_eq!(
        p.best().map(|j| j.name.as_str()),
        Some("translate:LARP_JOIN_EDGES=0")
    );
}

#[test]
fn an_aa_twin_outside_delta_judges_nothing() {
    let processes = [process(1, 1.0, 0.90), process(2, 1.08, 0.90)];
    let p = judge(&verdicts(), &processes, 0.02, &[]);
    assert!(!p.aa_equivalent);
    assert!(p.variants.iter().all(|j| !j.winner));
    assert!(find(&p, WINNER).why.contains("A/A twin"));
    assert!(p.best().is_none());
}

#[test]
fn blocks_pair_by_round() {
    let run = timed(BASE, "as-captured", &[1.0, 1.0, 1.0]);
    assert_eq!(blocks(&run).map(|b| b.len()), Some(3));
    let mut torn = run.clone();
    torn.samples.pop();
    assert_eq!(blocks(&torn), None, "samples that are no whole blocks");
    let mut unknown = run.clone();
    unknown.counters.clear();
    assert_eq!(blocks(&unknown), None);
    let (a, b): ([f64; 3], [f64; 4]) = ([100.0, 110.0, 90.0], [90.0, 100.0, 80.0, 70.0]);
    let logs: Vec<f64> = (0..3).map(|i| (b[i] / a[i]).ln()).collect();
    assert_eq!(ratio(&a, &b, 1), Some(student_log_ratio(&logs, 0.95)));
    assert_eq!(ratio(&a[..1], &b, 1), None, "one round in common");
    let long: Vec<f64> = (0..12).map(|i| 100.0 + f64::from(i)).collect();
    let r = ratio(&long, &long, 1).unwrap();
    assert_eq!(
        (r.estimate, r.method.as_str()),
        (1.0, "percentile-bootstrap-log-ratio")
    );
}

// The variants.

/// The RX 6700 XT as `viper-lab translate` models it.
fn host() -> HostModel {
    HostModel {
        amd: true,
        rdna2: true,
        max_wave: 64,
        view_heap_limit: 999_999,
        view_title_limit: 606_782,
        ..HostModel::default()
    }
}

/// A package of program `program`, the synthetic console program `code` captured under
/// `vars`: its DXIL the translator's.
fn console_package(dir: &Path, program: &str, code: &[u32], vars: &[(&str, &str)]) -> Package {
    let console = crate::tests::container(code);
    let set = |name: &str| (vars.iter().find(|(k, _)| *k == name)).map(|(_, v)| (*v).to_owned());
    let options = Options::from_vars(set, host());
    let made = emit::with_options(&options, || emit::translate(&console)).expect("translated");
    let s = Synthetic {
        program,
        dxil: &made.dxil,
        layout: Layout::RootViews { space: 0 },
        constants: vec![0; 4],
        inputs: vec![vec![1; 16]],
        outputs: vec![Written {
            initial: vec![0; 16],
            expected: vec![2; 16],
        }],
        dispatch: [1, 1, 1],
    };
    synthetic::write_with(dir, &s, |w, m| {
        m.translation.console = Some(w.blob(&console)?);
        m.translation.settings = shader::settings(&options);
        m.translation.settings_digest = options.digest();
        m.translation.interface = Some(shader::interface(&made));
        m.capture
            .insert("dispatches_in_frame".to_owned(), "4".to_owned());
        Ok(())
    })
    .expect("written");
    Package::open(dir).expect("read")
}

fn program(name: &str) -> Vec<u32> {
    let all = crate::tests::programs();
    let found = all.into_iter().find(|(n, _)| *n == name);
    found.expect("a synthetic program").1
}

/// The hash of `p`'s console program translated under its settings changed by `text`.
fn retranslated(p: &Package, text: &str) -> String {
    let t = &p.manifest.translation;
    let console = p.blob(t.console.as_deref().unwrap()).unwrap();
    let options = shader::options(&t.settings).changed(text).unwrap();
    let made = emit::with_options(&options, || emit::translate(&console)).unwrap();
    viper_capture::hash(&made.dxil)
}

/// The hash the game knows the console program of `code` by.
fn game_hash(code: &[u32]) -> String {
    let hash = emit::program_hash(&crate::tests::container(code)).unwrap();
    format!("{hash:016x}")
}

#[test]
fn a_variant_is_the_smallest_change_for_each_distinct_dxil() {
    let p = console_package(
        &folder("words"),
        "0123456789abcdef",
        &crate::tests::words(8),
        &[],
    );
    let v = variants::of(&p, false).expect("variants");
    assert_eq!(
        (v.points, v.withheld),
        (4032, 1344),
        "LARP_AMD_WIDEN=all left out"
    );
    assert_eq!(v.program, game_hash(&crate::tests::words(8)));
    assert_eq!(
        v.base_dxil,
        viper_capture::hash(&p.blob(&p.manifest.translation.dxil).unwrap())
    );
    assert!(!v.found.is_empty());
    assert_eq!(
        v.same_as_base + v.found.iter().map(|f| f.points).sum::<usize>(),
        2688
    );
    let mut seen = vec![v.base_dxil.clone()];
    for f in &v.found {
        assert!(!seen.contains(&f.dxil), "{} repeats a DXIL", f.settings);
        seen.push(f.dxil.clone());
        assert_eq!(f.changed, f.settings.split(',').count());
        assert_eq!(retranslated(&p, &f.settings), f.dxil, "{}", f.settings);
        let process = [
            "host.view_heap_limit",
            "host.view_title_limit",
            "LARP_LOOP_REPORT",
        ];
        assert!(process.iter().all(|name| !f.settings.contains(name)));
        assert!(!f.settings.contains("LARP_AMD_WIDEN=all"));
    }
    assert_eq!(v.found[0].changed, 1, "one switch alone makes the first");
    let studied = variants::of(&p, true).expect("variants");
    assert_eq!(studied.withheld, 0);
    let all: usize = studied.found.iter().map(|f| f.points).sum();
    assert_eq!(studied.same_as_base + all, 4032);
    let dir = folder("words-out");
    variants::write(&v, &p, &dir).unwrap();
    let text = std::fs::read_to_string(dir.join("variants.txt")).unwrap();
    let listed: Vec<&str> = (text.lines()).filter(|l| !l.starts_with('#')).collect();
    let found: Vec<&str> = v.found.iter().map(|f| f.settings.as_str()).collect();
    assert_eq!(listed, found);
    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("variants.json")).unwrap()).unwrap();
    assert_eq!(doc["kind"], "autolab.variants");
    assert_eq!(
        doc["variants"].as_array().map(Vec::len),
        Some(v.found.len())
    );
}

#[test]
fn selected_variants_skip_the_full_search_and_deduplicate() {
    let programs = crate::tests::integer_programs();
    let code = &programs.iter().find(|(name, _)| *name == "median").expect("median program").1;
    let p = console_package(
        &folder("selected-variants"),
        "0123456789abcdef",
        code,
        &[],
    );
    let change = "LARP_SYNTH_RULES=med3";
    let selected = vec![change.to_owned(), change.to_owned()];
    let result = variants::of_selected(&p, false, &selected).expect("curated variants");
    assert_eq!((result.points, result.translations), (2, 1));
    assert_eq!(result.found.len(), 1);
    assert_eq!(result.found[0].settings, change);
    assert_eq!(result.found[0].points, 2);
    assert!(variants::of_selected(&p, false, &["host.view_heap_limit=1".to_owned()]).is_err());
}

/// The families of `LARP_SYNTH_RULES` that change a program are its variants, each alone,
/// and `all` where it gives a DXIL no family alone does.
#[test]
fn the_synthesised_rules_are_variants_by_family() {
    let programs = crate::tests::integer_programs();
    let synthesised = |name: &str| {
        let code = &programs.iter().find(|(n, _)| *n == name).expect("a program").1;
        let p = console_package(&folder(name), "0123456789abcdef", code, &[]);
        let v = variants::of(&p, false).expect("variants");
        let found = v.found.iter().map(|f| f.settings.clone());
        found.filter(|s| s.contains("LARP_SYNTH_RULES")).collect::<Vec<_>>()
    };
    assert_eq!(synthesised("median"), ["LARP_SYNTH_RULES=med3"]);
    assert_eq!(
        synthesised("products"),
        [
            "LARP_SYNTH_RULES=mad24",
            "LARP_SYNTH_RULES=mul24",
            "LARP_SYNTH_RULES=all"
        ]
    );
}

#[test]
fn widening_every_program_is_asked_for_by_name_alone() {
    let replay = |widen_all| super::probe::Replay {
        package: Path::new("pkg"),
        adapter: "warp",
        variants: Path::new("variants.txt"),
        out: Path::new("verdicts.jsonl"),
        widen_all,
        translate: &[],
        differing: false,
    };
    let flag = "--allow-widen-all".to_owned();
    assert!(!replay(false).verdicts().contains(&flag));
    assert!(replay(true).verdicts().contains(&flag));
    assert!(
        replay(true)
            .timed(1, Path::new("p1"), "isolated", false, None, None)
            .contains(&flag)
    );
    assert!(!run_args(&["c", "--probe", "p", "--out", "o"]).allow_widen_all);
    assert!(run_args(&["c", "--probe", "p", "--out", "o", "--allow-widen-all"]).allow_widen_all);
    let studied = command(&["variants", "pkg", "--out", "o", "--allow-widen-all"]);
    assert!(matches!(
        studied,
        Command::Variants {
            allow_widen_all: true,
            ..
        }
    ));
}

#[test]
fn changes_are_written_from_the_captured_settings() {
    let p = console_package(
        &folder("masked"),
        "0123456789abcdef",
        &program("masked"),
        &[("LARP_JOIN_EDGES", "0")],
    );
    let v = variants::of(&p, false).expect("variants");
    let unset = v.found.iter().find(|f| f.settings == "LARP_JOIN_EDGES=");
    let unset = unset.expect("the default given back by unsetting the captured value");
    assert_eq!(retranslated(&p, &unset.settings), unset.dxil);
    assert!(v.found.iter().all(|f| f.settings != "LARP_JOIN_EDGES=0"));
}

#[test]
fn a_package_the_lab_cannot_translate_alike_gives_no_variants() {
    let cases = crate::tests::programs();
    let p = console_package(&folder("lane"), "0123456789abcdef", &cases[2].1, &[]);
    let mut other = p.manifest.clone();
    other.translation.console = None;
    let without = Package {
        dir: p.dir.clone(),
        manifest: other,
    };
    let why = variants::of(&without, false).unwrap_err().to_string();
    assert!(why.contains("no console program"), "{why}");
    let mut stale = p.manifest.clone();
    stale.translation.dxil = stale.translation.console.clone().unwrap();
    let stale = Package {
        dir: p.dir.clone(),
        manifest: stale,
    };
    let why = variants::of(&stale, false).unwrap_err().to_string();
    assert!(why.contains("another DXIL"), "{why}");
}

// `run`, with a stand-in for viper-probe.

/// Answers as `viper-probe replay` would, by the package's folder name: `winner`, every
/// variant 10 % faster; `mismatch`, every variant writes otherwise; `unfaithful`, the
/// base itself writes otherwise; anything else, every variant as fast as the base. The
/// exactness fixes ([`FIXES`]) write otherwise by 7 dwords and run 20 % faster: timed
/// only with `--time-differing`, marked `output=differs`.
struct Fake {
    calls: RefCell<Vec<Vec<String>>>,
}

const FIXES: [&str; 2] = ["LARP_FMA_FORM=exact", "LARP_LEGACY_FMA=fused"];

fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1).map(String::as_str)
}

fn each_after<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
    let named = args.windows(2).filter(|w| w[0] == flag);
    named.map(|w| w[1].as_str()).collect()
}

fn fixes(name: &str) -> bool {
    FIXES.iter().any(|f| name == format!("translate:{f}"))
}

impl Probe for Fake {
    fn run(&self, args: &[String], log: &Path) -> anyhow::Result<()> {
        self.calls.borrow_mut().push(args.to_vec());
        std::fs::write(log, "a stand-in")?;
        let kind = Path::new(&args[1])
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let listed = std::fs::read_to_string(after(args, "--variants-file").unwrap())?;
        let mut all = vec![(BASE.to_owned(), "as-captured".to_owned())];
        if args.iter().any(|a| a == "--aa") {
            all.push((TWIN.to_owned(), "as-captured".to_owned()));
        }
        let file = listed.lines().filter(|l| !l.starts_with('#'));
        for changes in each_after(args, "--translate").into_iter().chain(file) {
            all.push((format!("translate:{changes}"), changes.to_owned()));
        }
        let wrong = |name: &str| match kind.as_str() {
            "unfaithful" => true,
            "mismatch" => name.starts_with("translate:"),
            _ => fixes(name),
        };
        let counted = |name: &str| kind != "unfaithful" && fixes(name);
        let judged: Vec<Replayed> = (all.iter())
            .map(|(name, s)| {
                let v = if wrong(name) {
                    Verdict::OutputMismatch
                } else {
                    Verdict::Ok
                };
                Replayed {
                    differing_dwords: counted(name).then_some(7),
                    ..verdict(name, s, v)
                }
            })
            .collect();
        let lines: String = judged.iter().map(|r| r.json() + "\n").collect();
        std::fs::write(after(args, "--out").unwrap(), lines)?;
        let Some(records) = after(args, "--records") else {
            return Ok(());
        };
        let differing = args.iter().any(|a| a == "--time-differing");
        let factor = if kind == "winner" { 0.9 } else { 1.0 };
        let mut runs: Vec<Run> = (all.iter())
            .filter(|(name, _)| !wrong(name) || (differing && counted(name)))
            .map(|(name, s)| {
                let f = if fixes(name) {
                    0.8
                } else if name.starts_with("translate:") {
                    factor
                } else {
                    1.0
                };
                let mut run = timed(name, s, &rounds(12, f, 0.002));
                if wrong(name) {
                    run.conditions
                        .insert("output".to_owned(), Value::from("differs"));
                    run.conditions
                        .insert("differing_dwords".to_owned(), Value::from(7));
                }
                run.sealed()
            })
            .collect();
        if after(args, "--card-times").is_some() {
            runs[0].counters.insert(CALIBRATION[0].to_owned(), 2.0);
            runs[0] = runs[0].clone().sealed();
        }
        let lines: String = (runs.into_iter())
            .map(|r| Record::Run(Box::new(r)).line() + "\n")
            .collect();
        std::fs::write(Path::new(records).join("records.jsonl"), lines)?;
        Ok(())
    }
}

#[cfg(any(windows, unix))]
#[test]
fn a_stopped_gpu_skips_the_next_timing_process_and_package() {
    struct StopAtTiming(Fake);

    impl Probe for StopAtTiming {
        fn run(&self, args: &[String], log: &Path) -> anyhow::Result<()> {
            if !args.iter().any(|arg| arg == "--time") {
                return self.0.run(args, log);
            }
            self.0.calls.borrow_mut().push(args.to_vec());
            #[cfg(windows)]
            let (shell, exit) = ("cmd.exe", ["/D", "/C", "exit", "3"].map(str::to_owned));
            #[cfg(unix)]
            let (shell, exit) = ("sh", ["-c", "exit 3"].map(str::to_owned));
            Executable(shell.into()).run(&exit, log)
        }
    }

    let dir = folder("gpu-stop-captures");
    let code = crate::tests::words(8);
    console_package(&dir.join("a-first"), "1111111111111111", &code, &[]);
    console_package(&dir.join("b-second"), "2222222222222222", &code, &[]);
    let out = folder("gpu-stop-run");
    let args = run_args(&[
        dir.to_str().unwrap(),
        "--probe",
        "viper-probe.exe",
        "--out",
        out.to_str().unwrap(),
    ]);
    let probe = StopAtTiming(Fake {
        calls: RefCell::new(Vec::new()),
    });
    let stopped = run::run(&args, &probe)
        .err()
        .expect("the GPU stop is fatal");
    assert!(stopped.is::<super::probe::GpuStopped>(), "{stopped:#}");
    let calls = probe.0.calls.borrow();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|args| args[1].ends_with("a-first")));
    assert!(!calls[0].iter().any(|arg| arg == "--time"));
    assert!(calls[1].iter().any(|arg| arg == "--time"));
    let report = std::fs::read_to_string(out.join("autolab.md")).unwrap();
    assert!(report.contains("stopped after the GPU failed"), "{report}");
    assert!(!report.contains("b-second"), "{report}");
}

#[test]
fn a_capture_without_expected_outputs_cannot_qualify_variants() {
    let dir = folder("no-expected-outputs");
    let mut package = console_package(&dir, "1111111111111111", &crate::tests::words(8), &[]);
    package.manifest.outputs.clear();
    std::fs::write(
        dir.join(viper_capture::package::MANIFEST),
        serde_json::to_vec(&package.manifest).unwrap(),
    )
    .unwrap();
    Package::open(&dir).expect("still available for inspection");

    let out = folder("no-expected-outputs-run");
    let args = run_args(&[
        dir.to_str().unwrap(),
        "--probe",
        "viper-probe.exe",
        "--out",
        out.to_str().unwrap(),
    ]);
    let fake = Fake {
        calls: RefCell::new(Vec::new()),
    };
    let done = run::run(&args, &fake).expect("the run reports the ineligible package");
    assert_eq!(done.len(), 1);
    let why = done[0].outcome.as_ref().unwrap_err();
    assert!(why.contains("no expected outputs to compare"), "{why}");
    assert!(fake.calls.borrow().is_empty(), "the probe should not run");
}

#[test]
fn a_run_times_the_ok_variants_in_two_processes_and_writes_the_winners() {
    let captures = folder("captures");
    let packages = [
        ("winner", "1111111111111111", crate::tests::words(8)),
        ("mismatch", "2222222222222222", program("masked")),
        ("unfaithful", "3333333333333333", program("uniform")),
        ("flat", "4444444444444444", program("lane_loop")),
    ];
    for (name, hash, code) in &packages {
        console_package(&captures.join("session").join(name), hash, code, &[]);
    }
    let cards = captures.join("cardtimes.json");
    let doc = r#"{"all": {"programs": {"1111111111111111.compute": {"median": 2.0}}}}"#;
    std::fs::write(&cards, doc).unwrap();
    let out = folder("run-out");
    let (captures_text, out_text, cards_text) = (
        captures.display().to_string(),
        out.display().to_string(),
        cards.display().to_string(),
    );
    let args = run_args(&[
        &captures_text,
        "--probe",
        "viper-probe.exe",
        "--out",
        &out_text,
        "--card-times",
        &cards_text,
    ]);
    assert_eq!((args.processes, args.seed, args.threshold_pct), (2, 1, 2.0));
    let fake = Fake {
        calls: RefCell::new(Vec::new()),
    };
    let done = run::run(&args, &fake).expect("a run");
    assert_eq!(done.len(), 4);
    let calls = fake.calls.borrow();
    let widen = "--allow-widen-all".to_owned();
    assert!(
        calls.iter().all(|c| !c.contains(&widen)),
        "never unless asked"
    );
    let to = |n: usize, name: &str| {
        calls
            .iter()
            .filter(|c| c[1].ends_with(name))
            .nth(n)
            .cloned()
    };
    let verdicts = to(0, "winner").unwrap();
    assert!(!verdicts.contains(&"--time".to_owned()));
    assert_eq!(after(&verdicts, "--mode"), None);
    assert!(
        after(&verdicts, "--variants-file")
            .unwrap()
            .ends_with("variants.txt")
    );
    for (n, seed) in [(1, "1"), (2, "2")] {
        let timed = to(n, "winner").unwrap();
        assert_eq!(after(&timed, "--mode"), Some("isolated"));
        assert_eq!(after(&timed, "--seed"), Some(seed));
        assert!(timed.contains(&"--aa".to_owned()) && timed.contains(&"--time".to_owned()));
        assert!(
            after(&timed, "--variants-file")
                .unwrap()
                .ends_with("timed.txt")
        );
        assert_eq!(after(&timed, "--card-times"), Some(cards_text.as_str()));
    }
    assert_eq!(
        to(1, "flat").and_then(|c| after(&c, "--card-times").map(str::to_owned)),
        None
    );
    assert!(
        to(1, "unfaithful").is_none(),
        "an unfaithful base is never timed"
    );
    let mismatch = out.join("packages/mismatch/timed.txt");
    let ok_listed = std::fs::read_to_string(mismatch).unwrap();
    assert!(ok_listed.lines().all(|l| l.starts_with('#')), "{ok_listed}");

    let options = std::fs::read_to_string(out.join("program-options.txt")).unwrap();
    assert!(options.starts_with("# LARP_PROGRAM_OPTIONS written by viper-lab autolab run"));
    let winner = &done[3];
    assert_eq!(winner.name, "winner");
    let listed = read_options(&options).unwrap();
    let changes = std::fs::read_to_string(out.join("packages/winner/variants.txt")).unwrap();
    let first = changes.lines().find(|l| !l.starts_with('#')).unwrap();
    let program = game_hash(&crate::tests::words(8));
    let expected = Listed {
        program: program.clone(),
        changes: first.to_owned(),
        digest: Some(blake3::hash(first.as_bytes()).to_hex().to_string()),
    };
    assert_eq!(listed, [expected]);
    assert_eq!(winner.program, program);
    assert!(winner.notes.iter().any(|n| n.contains("1111111111111111")));

    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("autolab.json")).unwrap()).unwrap();
    assert_eq!(doc["kind"], "autolab");
    assert_eq!(doc["mode"], "isolated");
    let status = |n: usize| doc["packages"][n]["status"].as_str().unwrap().to_owned();
    assert_eq!(
        (0..4).map(status).collect::<Vec<_>>(),
        ["judged", "judged", "not judged", "judged"]
    );
    assert!(
        doc["packages"][2]["replay"]["reason"]
            .as_str()
            .unwrap()
            .contains("not faithful")
    );
    let gain = doc["winners"][0]["estimated_gain_ms_per_frame"]
        .as_f64()
        .unwrap();
    assert!(
        (gain - 0.2).abs() < 0.01,
        "2 ms a frame × (1 - 0.9): {gain}"
    );
    let page = std::fs::read_to_string(out.join("autolab.md")).unwrap();
    assert!(page.contains("Timing mode `isolated`"));
    assert!(page.contains("-Sides B -Runs 1"), "{page}");
    assert!(page.contains("-Order random -Seed 1 -Runs 8"));
    assert!(page.contains("autolab verify"));
    assert!(page.contains("**Estimated**"));
    let stored = std::fs::read_to_string(out.join("runs.jsonl")).unwrap();
    assert!(
        stored
            .lines()
            .all(|l| matches!(Record::parse(l), Ok(Record::Run(_))))
    );
}

#[test]
fn restored_timing_mode_sets_only_the_timed_probe_and_reports_its_scope() {
    let cli = ["run", "c", "--probe", "p", "--out", "o", "--mode"];
    for mode in ["restored:2", "restored:16"] {
        assert!(parse(&[&cli[..], &[mode]].concat()).is_ok(), "{mode}");
    }
    for mode in ["chained:8", "restored", "restored:1", "restored:17", "restored:+4"] {
        assert!(parse(&[&cli[..], &[mode]].concat()).is_err(), "{mode}");
    }
    let captures = folder("restored-captures");
    let hash = "1111111111111111";
    console_package(&captures.join("winner"), hash, &crate::tests::words(8), &[]);
    let cards = captures.join("cardtimes.json");
    std::fs::write(
        &cards,
        r#"{"all":{"programs":{"1111111111111111.compute":{"median":2.0}}}}"#,
    )
    .unwrap();
    let out = folder("restored-out");
    let args = run_args(&[
        captures.to_str().unwrap(),
        "--probe",
        "p",
        "--out",
        out.to_str().unwrap(),
        "--mode",
        "restored:8",
        "--block-limit",
        "4",
        "--card-times",
        cards.to_str().unwrap(),
    ]);
    let fake = Fake {
        calls: RefCell::new(Vec::new()),
    };
    let done = run::run(&args, &fake).expect("a run");
    assert!(done[0].outcome.as_ref().unwrap().aa_equivalent);
    let calls = fake.calls.borrow();
    assert_eq!(calls.len(), 3);
    assert_eq!(after(&calls[0], "--mode"), None);
    assert_eq!(after(&calls[0], "--block-limit"), None);
    for call in &calls[1..] {
        assert_eq!(after(call, "--mode"), Some("restored:8"));
        assert_eq!(after(call, "--block-limit"), Some("4"));
        assert_eq!(after(call, "--card-times"), None);
    }
    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("autolab.json")).unwrap()).unwrap();
    assert_eq!(doc["mode"], "restored:8");
    assert_eq!(doc["block_limit"], 4);
    assert!(
        doc["timing_scope"]
            .as_str()
            .unwrap()
            .contains("outside its timed interval")
    );
    assert_eq!(doc["winners"].as_array().unwrap().len(), 1);
    assert!(doc["winners"][0]["estimated_gain_ms_per_frame"].is_null());
    let page = std::fs::read_to_string(out.join("autolab.md")).unwrap();
    assert!(page.contains("Timing mode `restored:8`"));
    assert!(page.contains("outside its timed interval"));
}

#[test]
fn the_cost_of_exactness_is_timed_apart_and_never_wins() {
    let captures = folder("cost-captures");
    for (name, hash, code) in [
        ("winner", "1111111111111111", crate::tests::words(8)),
        ("flat", "4444444444444444", program("lane_loop")),
    ] {
        console_package(&captures.join(name), hash, &code, &[]);
    }
    let out = folder("cost-out");
    let (captures_text, out_text) = (captures.display().to_string(), out.display().to_string());
    let listed = "LARP_LOOP_EXIT=0";
    let args = run_args(&[
        &captures_text,
        "--probe",
        "viper-probe.exe",
        "--out",
        &out_text,
        "--cost-of",
        FIXES[0],
        "--cost-of",
        &format!(" {} ", FIXES[1]),
        "--cost-of",
        listed,
    ]);
    assert_eq!(args.cost_of, [FIXES[0], FIXES[1], listed]);
    let unknown = parse(&[
        "run",
        "c",
        "--probe",
        "p",
        "--out",
        "o",
        "--cost-of",
        "NO_SUCH=1",
    ]);
    assert!(unknown.is_err_and(|e| e.to_string().contains("no setting")));
    let fake = Fake {
        calls: RefCell::new(Vec::new()),
    };
    let done = run::run(&args, &fake).expect("a run");
    let calls = fake.calls.borrow();
    let of = |name: &str| -> Vec<Vec<String>> {
        (calls.iter())
            .filter(|c| c[1].ends_with(name))
            .cloned()
            .collect()
    };
    let (winner, flat) = (of("winner"), of("flat"));
    assert_eq!(
        each_after(&winner[0], "--translate"),
        [FIXES[0], FIXES[1], listed]
    );
    assert_eq!(
        each_after(&flat[0], "--translate"),
        FIXES,
        "a change the variants file lists is not asked twice"
    );
    for untimed in [&winner[0], &flat[0]] {
        assert!(!untimed.contains(&"--time-differing".to_owned()));
    }
    for timed in winner[1..].iter().chain(&flat[1..]) {
        assert!(timed.contains(&"--time-differing".to_owned()), "{timed:?}");
        assert!(each_after(timed, "--translate").is_empty());
    }
    let timed_list = std::fs::read_to_string(out.join("packages/flat/timed.txt")).unwrap();
    let timed_list: Vec<&str> = timed_list.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(timed_list, [FIXES[0], FIXES[1], listed]);

    let judged = |n: usize| done[n].outcome.as_ref().expect("judged");
    let (flat, winner) = (judged(0), judged(1));
    assert!(
        flat.variants.is_empty(),
        "its one variant asked for its cost"
    );
    for p in [flat, winner] {
        let costs: Vec<&str> = (p.costs.iter())
            .filter_map(|j| j.settings.as_deref())
            .collect();
        assert_eq!(costs.len(), 3, "{costs:?}");
        assert!(p.costs.iter().all(|j| !j.winner));
        for j in p
            .costs
            .iter()
            .filter(|j| j.settings.as_deref() != Some(listed))
        {
            assert_eq!(
                (j.verdict, j.differing_dwords),
                (Verdict::OutputMismatch, Some(7))
            );
            assert!(
                j.why.contains("differs from the capture's by 7 dwords"),
                "{}",
                j.why
            );
            for t in &j.processes {
                let t = t.as_ref().expect("timed in each process");
                assert!(t.differs);
                let r = t.ratio.as_ref().expect("B/A");
                assert!((r.estimate - 0.8).abs() < 0.01, "{r:?}");
            }
        }
    }
    let best = winner.best().expect("the exact variant wins");
    assert!(
        best.settings
            .as_deref()
            .is_some_and(|s| !FIXES.contains(&s))
    );
    let options =
        read_options(&std::fs::read_to_string(out.join("program-options.txt")).unwrap()).unwrap();
    assert_eq!(options.len(), 1);
    assert!(!FIXES.contains(&options[0].changes.as_str()));

    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("autolab.json")).unwrap()).unwrap();
    assert_eq!(
        doc["cost_of"],
        serde_json::json!([FIXES[0], FIXES[1], listed])
    );
    let costs = doc["packages"][1]["replay"]["cost_of_exactness"]
        .as_array()
        .unwrap();
    assert_eq!(costs.len(), 3);
    assert_eq!(costs[0]["differing_dwords"], 7);
    assert_eq!(costs[0]["winner"], false);
    assert!(costs[0]["processes"][1]["ratio"]["high"].as_f64().is_some());
    let page = std::fs::read_to_string(out.join("autolab.md")).unwrap();
    let section = page
        .split("## The cost of exactness")
        .nth(1)
        .expect("the section");
    let section = section.split("## Program options").next().unwrap();
    assert!(section.contains(&format!(
        "| winner | `{}` | output-mismatch | 7 |",
        FIXES[0]
    )));
    assert!(section.contains(&format!("| flat | `{listed}` | ok | - |")));
    let stored = runs_of(&out.join("runs.jsonl"));
    let (fixed, kept): (Vec<&Run>, Vec<&Run>) =
        stored.iter().partition(|run| fixes(&run.variant.name));
    let differs = Some(Value::from("differs"));
    assert!(!fixed.is_empty());
    assert!(
        fixed
            .iter()
            .all(|run| run.conditions.get("output") == differs.as_ref())
    );
    assert!(
        kept.iter()
            .all(|run| !run.conditions.contains_key("output"))
    );
}

#[test]
fn a_record_marked_differs_never_wins() {
    let mut processes = [process(1, 1.0, 0.90), process(2, 1.0, 0.90)];
    let winner = &mut processes[1].runs[2];
    winner
        .conditions
        .insert("output".to_owned(), Value::from("differs"));
    let p = judge(&verdicts(), &processes, 0.02, &[]);
    let marked = find(&p, WINNER);
    assert!(!marked.winner);
    assert!(
        marked.why.starts_with("process 2: its output differs"),
        "{}",
        marked.why
    );
    assert!(find(&p, ONCE).winner, "the next best wins");
    let asked = judge(
        &verdicts(),
        &[process(1, 1.0, 0.90)],
        0.02,
        &[ONCE.to_owned()],
    );
    assert!(
        asked
            .variants
            .iter()
            .all(|j| j.settings.as_deref() != Some(ONCE))
    );
    let cost = &asked.costs[0];
    assert!(
        !cost.winner && cost.why.contains("asked for its cost"),
        "{}",
        cost.why
    );
}

#[test]
fn program_options_are_read_back_as_they_are_written() {
    let text = "# a comment\n\n0123456789ABCDEF LARP_JOIN_EDGES=0  # digest 00FF\n\
                fedcba9876543210 LARP_LOOP_EXIT=0,LARP_JOIN_EDGES=\n";
    let listed = |program: &str, changes: &str, digest: Option<&str>| Listed {
        program: program.to_owned(),
        changes: changes.to_owned(),
        digest: digest.map(str::to_owned),
    };
    assert_eq!(
        read_options(text).unwrap(),
        [
            listed("0123456789abcdef", "LARP_JOIN_EDGES=0", Some("00ff")),
            listed(
                "fedcba9876543210",
                "LARP_LOOP_EXIT=0,LARP_JOIN_EDGES=",
                None
            ),
        ]
    );
    assert!(read_options("vir-eligible LARP_JOIN_EDGES=0").is_err());
    assert!(read_options("0123456789abcdef LARP_JOIN_EDGES").is_err());
    assert!(read_options("0123456789abcdef LARP_NO_SUCH_SWITCH=1").is_err());
    assert!(is_program("0123456789ABCDEF") && !is_program("0123456789abcde"));
}

// `verify`.

fn frame_line(ms: f64, being_made: u32) -> String {
    format!(
        "2026-01-01T00:00:05Z  INFO larp_gpu::host: {:.1} fps, {ms:.1} ms/frame (2.0 ms preparing: copies 0.1 ms 0.2 MB; 9.5 ms on the GPU; 0.8 ms copying back 1.5 MB), 8000 draws/frame; dropped per frame: 0 without a host pipeline ({being_made} being made), 0 indirect executions",
        1000.0 / ms
    )
}

fn card_line(program: &str, program_ms: f64) -> String {
    format!(
        "2026-01-01T00:00:05Z  INFO larp_gpu::cardzones: the card's time by what ran (LARP_CARD_TIMES), per frame over 300 frames: graphics queue 20.00 ms in 412 kinds, compute queue 6.00 ms in 37 kinds, 0.0 marks not taken (list full); the heaviest as ms a frame (stretches a frame, the longest stretch in ms): compute {program} {program_ms:.3} (1.0, 5.000)"
    )
}

/// A run folder of `Run-Bench.ps1`: three reports, `program` at its milliseconds.
fn launch(
    series: &Path,
    side: &str,
    round: u32,
    (program, program_ms): (&str, f64),
    extra: &str,
    being_made: u32,
) {
    let dir = series.join(format!("{side}-{round}"));
    std::fs::create_dir_all(&dir).unwrap();
    let run = serde_json::json!({
        "label": "autolab-test", "side": side, "run": round, "seed": 7, "position": 1,
        "package": "C:\\larp-dev", "env": { "LARP_CARD_TIMES": "1" },
    });
    std::fs::write(dir.join("run.json"), run.to_string()).unwrap();
    let mut log = format!("{extra}\n");
    for k in 0..3 {
        let jitter = 0.002 * f64::from((round + k) % 3);
        log += &frame_line(33.3 + jitter, being_made);
        log.push('\n');
        log += &card_line(program, program_ms + jitter);
        log.push('\n');
    }
    std::fs::write(dir.join("play.log"), log).unwrap();
}

/// The line `larp-gpu` logs for a program under its own options, as tracing writes it.
fn taken_line(program: &str, digest: &str) -> String {
    format!(
        "2026-01-01T00:00:01.000000Z  INFO larp_gpu::program_options: {} program={program} changes=LARP_JOIN_EDGES=0 digest={digest}",
        verify::TAKEN
    )
}

const DIGEST: &str = "5d41402abc4b2a76b9719d911017c592";

#[test]
fn a_verification_pairs_rounds_and_refuses_what_it_cannot_trust() {
    let series = folder("series");
    for round in 1..=8 {
        let made = if round == 5 { 12 } else { 0 };
        launch(&series, "A", round, ("0123456789abcdef", 4.0), "", made);
        let taken = match round {
            3 => String::new(),
            7 => taken_line("0123456789abcdef", "0123"),
            _ => taken_line("0123456789abcdef", DIGEST),
        };
        launch(&series, "B", round, ("0123456789abcdef", 3.0), &taken, 0);
    }
    let options = folder("verify-options");
    std::fs::create_dir_all(&options).unwrap();
    let file = options.join("program-options.txt");
    let text = format!("# winners\n0123456789abcdef LARP_JOIN_EDGES=0  # digest {DIGEST}\n");
    std::fs::write(&file, text).unwrap();
    let out = folder("verify-out");
    let (series_text, file_text, out_text) = (
        series.display().to_string(),
        file.display().to_string(),
        out.display().to_string(),
    );
    let Command::Verify(args) = command(&[
        "verify",
        &series_text,
        "--program-options",
        &file_text,
        "--out",
        &out_text,
    ]) else {
        panic!("not verify")
    };
    let args: VerifyArgs = args;
    assert_eq!(args.threshold_pct, 3.0);
    let v = verify::run(&args).expect("verified");
    assert_eq!(v.launches.len(), 16);
    let refused: Vec<(&str, Option<usize>)> = (v.launches.iter())
        .filter(|l| l.refused.is_some())
        .map(|l| (l.side.as_str(), l.round))
        .collect();
    assert_eq!(refused, [("A", Some(5)), ("B", Some(3)), ("B", Some(7))]);
    let (_, program) = &v.programs[0];
    let program = program.as_ref().expect("a comparison");
    assert_eq!(verify::verdict(&v.programs[0].1), "improved");
    assert_eq!(
        program.reference.runs.len(),
        5,
        "rounds 3, 5 and 7 lack a partner"
    );
    assert!((program.ratio.estimate - 0.75).abs() < 0.01);
    assert_ne!(verify::verdict(&v.frame), "improved");
    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("verify.json")).unwrap()).unwrap();
    assert_eq!(
        doc["programs"][0]["card_ms_per_frame"]["verdict"],
        "improved"
    );
    let page = std::fs::read_to_string(out.join("verify.md")).unwrap();
    assert!(page.contains("being made") && page.contains("no program-options line"));
    assert!(page.contains("under other options than digest"));
}

#[test]
fn a_program_options_line_is_found_by_its_hash_and_digest() {
    let listed = |digest: Option<&str>| Listed {
        program: "0123456789abcdef".to_owned(),
        changes: "LARP_JOIN_EDGES=0".to_owned(),
        digest: digest.map(str::to_owned),
    };
    let line = taken_line("0123456789abcdef", DIGEST);
    let other = taken_line("fedcba9876543210", DIGEST);
    assert_eq!(refusal("B", &[], &line, &[listed(Some(DIGEST))]), None);
    assert_eq!(refusal("B", &[], &line, &[listed(None)]), None);
    let wrong = refusal("B", &[], &line, &[listed(Some("0123"))]);
    assert!(wrong.is_some_and(|w| w.contains("other options")));
    let missing = refusal("B", &[], &other, &[listed(Some(DIGEST))]);
    assert!(missing.is_some_and(|w| w.contains("no program-options line for 0123456789abcdef")));
    let named = "LARP_PROGRAM_OPTIONS: programs with options of their own file=x programs=1";
    assert!(refusal("B", &[], named, &[listed(None)]).is_some());
    assert!(refusal("A", &[], &line, &[listed(None)]).is_some_and(|w| w.contains("side A")));
    assert_eq!(refusal("A", &[], named, &[listed(None)]), None);
}

// A console program the replay runs as the layer binds it, and end to end with the
// real viper-probe.

/// `masked` then `lane_loop` of the lab's synthetic programs in one, the first's scalar
/// kept in s23 and added to the second's result: two levers act on it
/// (`LARP_JOIN_EDGES`, `LARP_LOOP_EXIT`), three distinct DXIL besides the base's.
fn two_levers() -> Vec<u32> {
    const S_MOV_B32_S23_S22: u32 = 0xBE80_0300 | 23 << 16 | 22;
    const V_ADD_NC_U32_V4_S23_V4: u32 = 0x25 << 25 | 4 << 17 | 4 << 9 | 23;
    let body = |code: &[u32]| code[4..code.len() - 4].to_vec();
    let (masked, lane_loop) = (program("masked"), program("lane_loop"));
    let mut code = masked[..4].to_vec();
    code.extend(body(&masked));
    code.push(S_MOV_B32_S23_S22);
    code.extend(body(&lane_loop));
    code.push(V_ADD_NC_U32_V4_S23_V4);
    code.extend(&lane_loop[lane_loop.len() - 4..]);
    code
}

/// `ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT | CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED |
/// SAMPLER_HEAP_DIRECTLY_INDEXED`, the flags of the layer's root signatures.
const HOST_ROOT_FLAGS: u32 = 0x1 | 0x400 | 0x800;

/// The console program `code` as a package bound as the layer binds it
/// (`larp_shader::emit::host`, `root_signature_for`; larp-shader's `buffer_tests` run
/// it so on WARP): its user data in root constants, all zeros (the table's list at byte
/// 0 of `t252`, so its descriptor is the view at heap slot 0; the first group 0), its
/// root views over zeros, its output a raw view of 64 dwords at each of sixteen heap
/// slots, `expected` the hash of what it writes there.
fn bound_package(dir: &Path, code: &[u32], expected: &str) -> Package {
    let console = crate::tests::container(code);
    let options = Options::from_vars(|_| None, host());
    let made = emit::with_options(&options, || emit::translate(&console)).expect("translated");
    assert!(made.root_uavs.is_empty(), "no root UAV is bound here");
    let mut views: Vec<(u8, u8)> = (made.root_cbvs.iter().map(|&r| (r, 0)))
        .chain(made.root_srvs.iter().map(|&r| (r, 1)))
        .collect();
    views.sort_unstable();
    views.dedup();
    let dwords = made.user_data_dwords().max(1);
    let mut parameters = vec![Parameter::Constants {
        register: 0,
        space: USER_DATA_SPACE,
        count: dwords,
    }];
    let mut arguments = vec![Argument::Constants(vec![0; dwords as usize])];
    for (register, kind) in views {
        let (register, space, flags) = (u32::from(register), ROOT_CBV_SPACE, 0);
        parameters.push(match kind {
            0 => Parameter::Cbv {
                register,
                space,
                flags,
            },
            _ => Parameter::Srv {
                register,
                space,
                flags,
            },
        });
        arguments.push(Argument::View {
            resource: Some(0),
            offset: 0,
        });
    }
    let buffer = |bytes: u64, uav: bool| Resource::Buffer {
        bytes,
        uav,
        ranges: vec![Span {
            offset: 0,
            bytes,
            blob: None,
        }],
    };
    let raw = View::UavBuffer {
        resource: 1,
        format: 0,
        first: 0,
        elements: 64,
        stride: 0,
        raw: true,
    };
    let mut w = Writer::create(dir).expect("a package");
    let manifest = Manifest {
        schema: SCHEMA.to_owned(),
        program: viper_capture::Program {
            hash: game_hash(code),
            stage: "compute".to_owned(),
        },
        translation: Translation {
            settings: shader::settings(&options),
            settings_digest: options.digest(),
            translator: larp_shader::SOURCES.to_owned(),
            diagnostics: false,
            interface: Some(shader::interface(&made)),
            dxil: w.blob(&made.dxil).expect("a blob"),
            console: Some(w.blob(&console).expect("a blob")),
        },
        root: RootLayout {
            flags: HOST_ROOT_FLAGS,
            parameters,
            static_samplers: Vec::new(),
            visibility: Vec::new(),
        },
        resources: vec![buffer(1 << 16, false), buffer(256, true)],
        heap: ViewHeap {
            size: 16,
            views: (0..16)
                .map(|slot| HeapView {
                    slot,
                    view: raw.clone(),
                })
                .collect(),
        },
        samplers: SamplerHeap {
            size: 0,
            samplers: Vec::new(),
        },
        arguments,
        dispatch: Some([1, 1, 1]),
        draw: None,
        outputs: vec![Output {
            resource: 1,
            hash: expected.to_owned(),
        }],
        capture: BTreeMap::from([("source".to_owned(), "synthetic".to_owned())]),
    };
    w.finish(&manifest).expect("finished");
    Package::open(dir).expect("read")
}

/// The hash of 256 zero bytes: what the output held before the dispatch.
fn untouched() -> String {
    viper_capture::output_hash([&[0u8; 256][..]])
}

#[test]
fn a_console_package_binds_as_the_layer_does_under_each_variant() {
    let p = bound_package(&folder("bound"), &two_levers(), &untouched());
    let base = p.blob(&p.manifest.translation.dxil).unwrap();
    assert_eq!(
        viper_capture::bindings::check(&base, &p.manifest.root),
        Ok(())
    );
    let v = variants::of(&p, false).expect("variants");
    assert!(v.found.len() >= 2, "{:?}", v.found);
    let t = &p.manifest.translation;
    let console = p.blob(t.console.as_deref().unwrap()).unwrap();
    for f in &v.found {
        let options = shader::options(&t.settings).changed(&f.settings).unwrap();
        let made = emit::with_options(&options, || emit::translate(&console)).unwrap();
        let bound = viper_capture::bindings::check(&made.dxil, &p.manifest.root);
        assert_eq!(bound, Ok(()), "{}", f.settings);
        assert_eq!(
            Some(shader::interface(&made)),
            t.interface,
            "{}",
            f.settings
        );
    }
}

fn runs_of(path: &Path) -> Vec<Run> {
    let text = std::fs::read_to_string(path).unwrap();
    let parse = |l: &str| match Record::parse(l) {
        Ok(Record::Run(run)) => *run,
        other => panic!("{other:?}: {l}"),
    };
    text.lines().map(parse).collect()
}

fn verdicts_of(path: &Path) -> Vec<Replayed> {
    let text = std::fs::read_to_string(path).unwrap();
    let parse = |l: &str| Replayed::parse(l).unwrap_or_else(|e| panic!("{e}: {l}"));
    text.lines().map(parse).collect()
}

/// What the base translation writes on the adapter: a first replay of a package that
/// expects the output untouched gives the hash of its two runs.
fn written_by_the_base(probe: &Executable, code: &[u32]) -> String {
    let first = bound_package(&folder("warp-learn"), code, &untouched());
    let out = folder("warp-learned");
    std::fs::create_dir_all(&out).unwrap();
    let records = out.join("verdicts.jsonl");
    let words = [
        "replay".to_owned(),
        first.dir.display().to_string(),
        "--adapter".to_owned(),
        "warp".to_owned(),
        "--out".to_owned(),
        records.display().to_string(),
    ];
    probe
        .run(&words, &out.join("replay.log"))
        .expect("the first replay");
    let base = verdicts_of(&records).remove(0);
    let runs = &base.outputs[0].runs;
    assert_eq!(runs.len(), 2, "{base:?}");
    assert_eq!(runs[0], runs[1], "the base writes alike twice: {base:?}");
    runs[0].clone()
}

/// `autolab run` with the viper-probe `VIPER_PROBE` names, on WARP in smoke mode, over a
/// package of a console program with three variants; then `autolab verify` over run
/// folders made up for its options. The package expects what its own translation wrote
/// in a first replay (no console interpreter here): the test follows the variants
/// through the real probe, never a time (WARP's mean nothing).
#[test]
fn a_run_on_warp_with_the_real_probe() {
    let Some(probe) = std::env::var_os("VIPER_PROBE") else {
        eprintln!("SKIPPED: VIPER_PROBE names no viper-probe executable");
        return;
    };
    let probe_path = PathBuf::from(&probe);
    let executable = Executable(probe_path.clone());
    let code = two_levers();
    let expected = written_by_the_base(&executable, &code);
    let captures = folder("warp-captures");
    let name = format!("{}-1", game_hash(&code));
    let p = bound_package(&captures.join(&name), &code, &expected);
    let out = folder("warp-out");
    let (captures_text, out_text) = (captures.display().to_string(), out.display().to_string());
    let probe_text = probe_path.display().to_string();
    let args = run_args(&[
        &captures_text,
        "--probe",
        &probe_text,
        "--out",
        &out_text,
        "--adapter",
        "warp",
        "--smoke",
        "--seed",
        "7",
    ]);
    let done = run::run(&args, &executable).expect("autolab run");
    let judged = done[0]
        .outcome
        .as_ref()
        .unwrap_or_else(|why| panic!("{why}"));
    assert!(done[0].variants >= 2, "{:?}", done[0].notes);
    assert_eq!(done[0].program, p.manifest.program.hash);
    assert_eq!(judged.aa.len(), 2);

    let work = out.join("packages").join(&name);
    let listed = std::fs::read_to_string(work.join("variants.txt")).unwrap();
    let changes: Vec<&str> = listed.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(changes.len(), done[0].variants);
    let verdicts = verdicts_of(&work.join("verdicts.jsonl"));
    let names: Vec<String> = verdicts.iter().map(|v| v.variant.clone()).collect();
    let mut wanted = vec![BASE.to_owned()];
    wanted.extend(changes.iter().map(|c| format!("translate:{c}")));
    assert_eq!(names, wanted, "every variant gets a verdict");
    assert_eq!(verdicts[0].verdict, Verdict::Ok);
    let ok: Vec<&Replayed> = verdicts[1..]
        .iter()
        .filter(|v| v.verdict == Verdict::Ok)
        .collect();
    for v in &verdicts[1..] {
        eprintln!("{}: {}", v.variant, v.verdict);
    }
    assert!(
        !ok.is_empty(),
        "no variant of an exact change is ok on WARP"
    );

    let mut stored = 0;
    for process in ["p1", "p2"] {
        let runs = runs_of(&work.join(process).join("records.jsonl"));
        stored += runs.len();
        let names: Vec<&str> = runs.iter().map(|r| r.variant.name.as_str()).collect();
        let mut wanted = vec![BASE, TWIN];
        wanted.extend(ok.iter().map(|v| v.variant.as_str()));
        wanted.push("reference");
        assert_eq!(names, wanted, "{process}");
        for run in &runs {
            let name = &run.variant.name;
            assert_eq!(run.clone().sealed().run_id, run.run_id, "{name}");
            assert!(
                matches!(run.status, Status::Ok | Status::Timeout),
                "{name}: {:?}",
                run.reason
            );
            assert!(!run.samples.is_empty(), "{name}: no sample");
        }
        for (run, v) in runs[2..].iter().zip(&ok) {
            let settings = &run.variant.settings;
            assert_eq!(
                settings.get("settings"),
                Some(&Value::from(v.settings.as_deref()))
            );
            assert_eq!(settings.get("dxil"), Some(&Value::from(v.dxil.as_str())));
            let digest = v.settings_digest.as_deref();
            assert_eq!(settings.get("settings_digest"), Some(&Value::from(digest)));
        }
    }
    assert_eq!(
        std::fs::read_to_string(out.join("runs.jsonl"))
            .unwrap()
            .lines()
            .count(),
        stored
    );

    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("autolab.json")).unwrap()).unwrap();
    assert_eq!(doc["packages"][0]["status"], "judged");
    assert_eq!(doc["seeds"], serde_json::json!([7, 8]));
    let replayed = doc["packages"][0]["replay"]["variants"].as_array().unwrap();
    assert_eq!(replayed.len(), changes.len());
    assert!(
        replayed
            .iter()
            .all(|j| j["verdict"].is_string() && j["why"].is_string())
    );
    let page = std::fs::read_to_string(out.join("autolab.md")).unwrap();
    assert!(page.contains(&format!("## {name}")) && page.contains("A/A"));
    let options = std::fs::read_to_string(out.join("program-options.txt")).unwrap();
    let mut chosen = read_options(&options).expect("program-options.txt reads");
    assert!(chosen.iter().all(|l| l.program == p.manifest.program.hash));

    if chosen.is_empty() {
        let first = &replayed[0];
        chosen.push(Listed {
            program: p.manifest.program.hash.clone(),
            changes: first["settings"].as_str().unwrap().to_owned(),
            digest: first["settings_digest"].as_str().map(str::to_owned),
        });
    }
    let l = &chosen[0];
    let file = out.join("verify-options.txt");
    let digest = l.digest.clone().expect("a digest");
    std::fs::write(
        &file,
        format!("{} {}  # digest {digest}\n", l.program, l.changes),
    )
    .unwrap();
    let series = folder("warp-series");
    for round in 1..=8 {
        launch(&series, "A", round, (&l.program, 4.0), "", 0);
        let taken = taken_line(&l.program, &digest);
        launch(&series, "B", round, (&l.program, 3.0), &taken, 0);
    }
    let verify_out = out.join("verify");
    let (series_text, file_text, verify_text) = (
        series.display().to_string(),
        file.display().to_string(),
        verify_out.display().to_string(),
    );
    let Command::Verify(verify_args) = command(&[
        "verify",
        &series_text,
        "--program-options",
        &file_text,
        "--out",
        &verify_text,
    ]) else {
        panic!("not verify")
    };
    let v = verify::run(&verify_args).expect("verify");
    assert!(v.launches.iter().all(|l| l.refused.is_none()));
    assert_eq!(
        verify::verdict(&v.programs[0].1),
        "improved",
        "fabricated runs"
    );
}
