//! `autolab` on the Mac: the choice of winners from fabricated records, the variants of
//! synthetic packages, `run` with a stand-in for `viper-probe`, `verify` on fabricated
//! run folders. And, where `VIPER_PROBE` names a built `viper-probe` (Windows CI, on
//! WARP), `run` end to end over a synthetic package. No time here is a measurement.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use clap::Parser;
use larp_shader::emit::{self, HostModel, Options, ROOT_CBV_SPACE};
use serde_json::Value;
use viper_capture::synthetic::{self, Layout, Synthetic, Written};
use viper_capture::{Package, REPLAY_SCHEMA, Replayed, Verdict, shader};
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

fn command(words: &[&str]) -> Command {
    #[derive(Parser)]
    struct Cli {
        #[command(subcommand)]
        command: Command,
    }
    let words = [&["autolab"], words].concat();
    Cli::try_parse_from(words).expect("parsed").command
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
    let p = judge(&verdicts(), &processes, 0.02);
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
    let p = judge(&verdicts(), &processes, 0.02);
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
        (144, 48),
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
        96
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
    assert_eq!(studied.same_as_base + all, 144);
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
fn widening_every_program_is_asked_for_by_name_alone() {
    let replay = |widen_all| super::probe::Replay {
        package: Path::new("pkg"),
        adapter: "warp",
        variants: Path::new("variants.txt"),
        out: Path::new("verdicts.jsonl"),
        widen_all,
    };
    let flag = "--allow-widen-all".to_owned();
    assert!(!replay(false).verdicts().contains(&flag));
    assert!(replay(true).verdicts().contains(&flag));
    assert!(
        replay(true)
            .timed(1, Path::new("p1"), false, None)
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
/// base itself writes otherwise; anything else, every variant as fast as the base.
struct Fake {
    calls: RefCell<Vec<Vec<String>>>,
}

fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1).map(String::as_str)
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
        for changes in listed.lines().filter(|l| !l.starts_with('#')) {
            all.push((format!("translate:{changes}"), changes.to_owned()));
        }
        let wrong = |name: &str| match kind.as_str() {
            "unfaithful" => true,
            "mismatch" => name.starts_with("translate:"),
            _ => false,
        };
        let judged: Vec<Replayed> = (all.iter())
            .map(|(name, s)| {
                let v = if wrong(name) {
                    Verdict::OutputMismatch
                } else {
                    Verdict::Ok
                };
                verdict(name, s, v)
            })
            .collect();
        let lines: String = judged.iter().map(|r| r.json() + "\n").collect();
        std::fs::write(after(args, "--out").unwrap(), lines)?;
        let Some(records) = after(args, "--records") else {
            return Ok(());
        };
        let factor = if kind == "winner" { 0.9 } else { 1.0 };
        let mut runs: Vec<Run> = (all.iter())
            .filter(|(name, _)| !wrong(name))
            .map(|(name, s)| {
                let f = if name.starts_with("translate:") {
                    factor
                } else {
                    1.0
                };
                timed(name, s, &rounds(12, f, 0.002))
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
    assert!(
        after(&verdicts, "--variants-file")
            .unwrap()
            .ends_with("variants.txt")
    );
    for (n, seed) in [(1, "1"), (2, "2")] {
        let timed = to(n, "winner").unwrap();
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

fn card_line(program_ms: f64) -> String {
    format!(
        "2026-01-01T00:00:05Z  INFO larp_gpu::cardzones: the card's time by what ran (LARP_CARD_TIMES), per frame over 300 frames: graphics queue 20.00 ms in 412 kinds, compute queue 6.00 ms in 37 kinds, 0.0 marks not taken (list full); the heaviest as ms a frame (stretches a frame, the longest stretch in ms): compute 0123456789abcdef {program_ms:.3} (1.0, 5.000)"
    )
}

/// A run folder of `Run-Bench.ps1`: three reports, the program at `program_ms`.
fn launch(series: &Path, side: &str, round: u32, program_ms: f64, extra: &str, being_made: u32) {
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
        log += &card_line(program_ms + jitter);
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
        launch(&series, "A", round, 4.0, "", made);
        let taken = match round {
            3 => String::new(),
            7 => taken_line("0123456789abcdef", "0123"),
            _ => taken_line("0123456789abcdef", DIGEST),
        };
        launch(&series, "B", round, 3.0, &taken, 0);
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

// End to end, with the real viper-probe.

/// Case 0 of the proof of concept's cases (`viper-probe`'s fixtures): constants, input,
/// expected output.
fn case_zero() -> (Vec<u32>, Vec<u8>, Vec<u8>) {
    let text = include_str!("../../../viper-probe/fixtures/vir-eligible.cases.txt");
    let words = |key: &str| -> Vec<u32> {
        let line = text
            .lines()
            .find(|l| l.starts_with(&format!("{key} ")))
            .unwrap();
        let hex = line.split_whitespace().skip(1);
        hex.map(|w| u32::from_str_radix(w, 16).unwrap()).collect()
    };
    let bytes = |words: Vec<u32>| words.into_iter().flat_map(u32::to_le_bytes).collect();
    (
        words("constants"),
        bytes(words("input")),
        bytes(words("expect")),
    )
}

/// `autolab run` with the viper-probe `VIPER_PROBE` names, on WARP in smoke mode, over a
/// synthetic package of the proof of concept's program: what it writes is checked, no
/// time it measures (WARP's mean nothing).
#[test]
fn a_run_on_warp_with_the_real_probe() {
    let Some(probe) = std::env::var_os("VIPER_PROBE") else {
        eprintln!("SKIPPED: VIPER_PROBE names no viper-probe executable");
        return;
    };
    let captures = folder("warp-captures");
    let (constants, input, expected) = case_zero();
    let s = Synthetic {
        program: "0123456789abcdef",
        dxil: include_bytes!("../../../viper-probe/fixtures/vir-eligible-wave-any.compute.dxil"),
        layout: Layout::RootViews {
            space: ROOT_CBV_SPACE,
        },
        constants,
        inputs: vec![input],
        outputs: vec![Written {
            initial: vec![0; expected.len()],
            expected,
        }],
        dispatch: [1, 1, 1],
    };
    synthetic::write(&captures.join("0123456789abcdef-1"), &s).expect("the package");
    let out = folder("warp-out");
    let (captures_text, out_text) = (captures.display().to_string(), out.display().to_string());
    let probe_text = PathBuf::from(&probe).display().to_string();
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
    let done = run::run(&args, &Executable(PathBuf::from(&probe))).expect("autolab run");
    let judged = done[0]
        .outcome
        .as_ref()
        .unwrap_or_else(|why| panic!("{why}"));
    assert!(
        done[0]
            .notes
            .iter()
            .any(|n| n.contains("no console program"))
    );
    assert_eq!(judged.aa.len(), 2);
    let work = out.join("packages/0123456789abcdef-1");
    let text = std::fs::read_to_string(work.join("verdicts.jsonl")).unwrap();
    let base = Replayed::parse(text.lines().next().unwrap()).unwrap();
    assert_eq!((base.variant.as_str(), base.verdict), (BASE, Verdict::Ok));
    assert_eq!(base.settings.as_deref(), Some("as-captured"));
    let mut stored = 0;
    for process in ["p1", "p2"] {
        let text = std::fs::read_to_string(work.join(process).join("records.jsonl")).unwrap();
        let runs: Vec<Run> = (text.lines())
            .map(|l| match Record::parse(l) {
                Ok(Record::Run(run)) => *run,
                other => panic!("{other:?}: {l}"),
            })
            .collect();
        stored += runs.len();
        for run in &runs {
            assert_eq!(
                run.clone().sealed().run_id,
                run.run_id,
                "{}",
                run.variant.name
            );
        }
        let names: Vec<&str> = runs.iter().map(|r| r.variant.name.as_str()).collect();
        assert_eq!(names, [BASE, TWIN, "reference"], "{process}");
        for run in &runs[..2] {
            let settings = &run.variant.settings;
            assert_eq!(settings.get("settings"), Some(&Value::from("as-captured")));
            assert_eq!(settings.get("dxil"), Some(&Value::from(base.dxil.as_str())));
        }
    }
    let all = std::fs::read_to_string(out.join("runs.jsonl")).unwrap();
    assert_eq!(all.lines().count(), stored);
    let doc: Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("autolab.json")).unwrap()).unwrap();
    assert_eq!(doc["packages"][0]["status"], "judged");
    assert_eq!(doc["seeds"], serde_json::json!([7, 8]));
    let options = std::fs::read_to_string(out.join("program-options.txt")).unwrap();
    assert_eq!(read_options(&options).unwrap(), []);
}
