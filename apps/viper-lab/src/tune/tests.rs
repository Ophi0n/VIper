//! The tuner over the lab's synthetic programs (`crate::tests`, written as a dump by
//! its ignored test in a process of its own) and over tables made here. No title's
//! data; RGA and the game are stand-ins, said so where they are.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use clap::Parser;
use viper_record::{BenchRef, PlanRef, Record, Run, Status, Variant};

use super::eval::{self, Fidelity, Outcome};
use super::holdout::{self, Facts};
use super::journal::{self, Journal};
use super::rank::{self, State};
use super::record::Entry;
use super::search::{Search, Strategy};
use super::space::{self, Space};
use super::{Command, SpaceArgs, budget, space_of};
use crate::dump;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

fn tune(args: &[&str]) {
    let cli = Cli::try_parse_from([&["tune"], args].concat()).unwrap();
    super::run_command(cli.command).unwrap();
}

/// A folder of this test's own.
fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("viper-lab-tune-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The lab's six synthetic programs as a dump in `dir/dump`.
fn synthetic_dump(dir: &Path) -> PathBuf {
    let dump = dir.join("dump");
    let out = Process::new(std::env::current_exe().unwrap())
        .args([
            "tests::the_synthetic_programs_as_a_dump",
            "--exact",
            "--ignored",
            "--test-threads=1",
        ])
        .env("VIPER_LAB_DUMP", &dump)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    dump
}

fn s(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn ok(dxil: &str) -> Outcome {
    Outcome {
        status: Status::Ok,
        reason: None,
        dxil: Some(dxil.to_owned()),
        isa: None,
        shape: None,
        counters: BTreeMap::new(),
        seconds: 0.0,
    }
}

/// An ISA of these counts: vector, scalar, VGPRs, scratch bytes, waves.
fn isa(hash: &str, [vector, scalar, vgprs, scratch, waves]: [f64; 5]) -> Outcome {
    let counters = [
        ("vector", vector),
        ("scalar", scalar),
        ("vgprs", vgprs),
        ("scratch_bytes", scratch),
        ("waves_per_simd", waves),
    ];
    Outcome {
        isa: Some(hash.to_owned()),
        dxil: None,
        counters: counters
            .iter()
            .map(|(k, v)| ((*k).to_owned(), *v))
            .collect(),
        ..ok("")
    }
}

#[test]
fn every_switch_the_translator_reads_has_a_domain_it_reads() {
    let names: Vec<&str> = space::SWITCHES.iter().map(|s| s.name).collect();
    assert_eq!(names, larp_shader::SWITCHES);
    let shell = |_: &str| None;
    let digest = |env: Vec<(String, String)>| {
        let s = crate::strategy::Strategy {
            name: String::new(),
            env,
        };
        crate::translate::variant(None, &crate::translate::strategy_vars(&s, shell))
            .options
            .digest()
    };
    let base = digest(Vec::new());
    for switch in &space::SWITCHES {
        for value in &switch.values[1..] {
            let set = digest(vec![(switch.name.to_owned(), value.text.to_owned())]);
            assert_ne!(
                set, base,
                "{}={} reads as its default",
                switch.name, value.text
            );
        }
    }
}

#[test]
fn the_synthesised_rules_are_searched_by_family() {
    let switch = space::SWITCHES
        .iter()
        .find(|s| s.name == "LARP_SYNTH_RULES")
        .expect("the switch");
    let values: Vec<&str> = switch.values.iter().map(|v| v.text).collect();
    let last = values.len() - 1;
    assert_eq!((values[0], values[last]), ("off", "all"));
    assert_eq!(values[1..last], larp_shader::emit::SYNTH_FAMILIES[..]);
}

#[test]
fn the_space_is_generated_with_its_dependencies() {
    let exact = Space::new(false, true);
    assert_eq!(exact.points.len(), 4032, "144 × 2 half roundings × 2 exact multiply-add forms × 7 rule sets");
    assert_eq!(exact.points[0], vec![0; exact.dims.len()]);
    assert!(exact.points.iter().all(|p| exact.exact(p)));
    let all = Space::new(true, true);
    assert_eq!(all.points.len(), 40320, "15 legacy forms × 4 multiply-add forms × 48 × 2 half roundings × 7 rule sets");
    for p in &all.points {
        let at = |name: &str| all.value(p, name);
        if at("LARP_FAST_LEGACY_MUL") == "1" {
            assert_eq!(
                (at("LARP_LEGACY_MUL_FORM"), at("LARP_LEGACY_MUL_PROOFS")),
                ("default", "0")
            );
        }
        if ["masked", "fast"].contains(&at("LARP_LEGACY_MUL_FORM")) {
            assert_eq!(at("LARP_LEGACY_MUL_PROOFS"), "0");
            assert_ne!(at("LARP_FAST_LEGACY_MUL"), "guarded");
        }
    }
    assert!(all.points.iter().any(|p| !all.exact(p)));
    let other = Space::new(false, false);
    assert_eq!(other.points.len(), 1344);
    assert!(other.kept.iter().any(|(name, _)| *name == "LARP_AMD_WIDEN"));
    let (space, _, digests) = space_of(&SpaceArgs { inexact: false });
    let distinct: std::collections::BTreeSet<&String> = digests.iter().collect();
    assert_eq!(
        distinct.len(),
        space.points.len(),
        "one options digest a point"
    );
}

/// A program on which `acting` switches each change the output alone and together.
fn acting<'a>(space: &'a Space, acting: &'a [&str]) -> impl Fn(usize) -> Outcome + 'a {
    move |n| {
        let values: Vec<&str> = acting
            .iter()
            .map(|a| space.value(&space.points[n], a))
            .collect();
        ok(&values.join(" "))
    }
}

#[test]
fn strategies_begin_at_base_find_what_acts_and_stop_when_told() {
    let space = Space::new(false, true);
    let outcome = acting(&space, &["LARP_JOIN_EDGES", "LARP_LEGACY_MUL_FORM"]);
    let search = |budget, prune, seed| Search {
        space: &space,
        fidelity: Fidelity::L1,
        budget,
        prune,
        seed,
    };
    let classes = |trail: &super::search::Trail| {
        trail
            .iter()
            .map(|(_, o)| o.class(Fidelity::L1))
            .collect::<std::collections::BTreeSet<_>>()
            .len()
    };
    let pruned = search(usize::MAX, true, 1).run(Strategy::Exhaustive, &mut |n| Some(outcome(n)));
    assert_eq!(pruned[0].0, 0);
    assert_eq!(
        pruned.len(),
        1 + 16 + 2,
        "base, the sixteen single moves, the two pairs of the switches that act"
    );
    assert_eq!(classes(&pruned), 6);
    let full = search(usize::MAX, false, 1).run(Strategy::Exhaustive, &mut |n| Some(outcome(n)));
    assert_eq!(full.len(), 4032);
    for strategy in [Strategy::Random, Strategy::Bandit] {
        let trail = search(usize::MAX, true, 7).run(strategy, &mut |n| Some(outcome(n)));
        let points: std::collections::BTreeSet<usize> = trail.iter().map(|(n, _)| *n).collect();
        assert_eq!(
            (trail[0].0, points.len(), trail.len()),
            (0, 4032, 4032),
            "{strategy:?}"
        );
        let again = search(20, true, 7).run(strategy, &mut |n| Some(outcome(n)));
        assert_eq!(again[..], trail[..20], "{strategy:?}: the seed decides");
        let mut left = 5;
        let stopped = search(usize::MAX, true, 7).run(strategy, &mut |n| {
            left -= 1;
            (left >= 0).then(|| outcome(n))
        });
        assert_eq!(stopped.len(), 5);
    }
}

#[test]
fn the_front_the_margin_and_the_hard_rejections() {
    let space = Space::new(false, true);
    let base_isa = [100.0, 50.0, 64.0, 0.0, 8.0];
    let mut tried = BTreeMap::from([
        (0, ok("b")),
        (1, ok("x")),
        (2, ok("y")),
        (3, ok("z")),
        (4, ok("b")),
        (5, ok("s")),
        (6, ok("i")),
        (7, ok("w")),
    ]);
    tried.insert(
        8,
        Outcome::failed(
            Status::Refused,
            "GFX10 code at 0x10: x is not supported".into(),
            0.0,
        ),
    );
    tried.insert(9, ok("v"));
    let isas = HashMap::from([
        ("b".to_owned(), isa("B", base_isa)),
        ("x".to_owned(), isa("X", [90.0, 50.0, 64.0, 0.0, 8.0])),
        ("y".to_owned(), isa("Y", [91.0, 50.0, 64.0, 0.0, 8.0])),
        ("z".to_owned(), isa("Z", [120.0, 60.0, 80.0, 0.0, 8.0])),
        ("s".to_owned(), isa("S", [80.0, 50.0, 64.0, 64.0, 8.0])),
        ("i".to_owned(), isa("B", base_isa)),
        ("w".to_owned(), isa("W", [80.0, 50.0, 64.0, 0.0, 6.0])),
        ("v".to_owned(), isa("V", [500.0, 50.0, 64.0, 0.0, 8.0])),
    ]);
    let found = rank::candidates(&space, &tried, &isas, 0.02);
    let state = |n: usize| found.iter().find(|c| c.points.contains(&n)).unwrap().state;
    assert_eq!(state(0), State::Base);
    assert_eq!(
        state(4),
        State::Base,
        "the same DXIL as base is base's candidate"
    );
    assert_eq!(state(1), State::Front);
    assert_eq!(state(2), State::Margin, "1 % behind the front, within 2 %");
    assert_eq!(state(3), State::Dominated);
    assert_eq!(
        state(9),
        State::Dominated,
        "worse in one count, equal in the others"
    );
    assert_eq!(state(5), State::Rejected, "more scratch");
    assert_eq!(state(7), State::Rejected, "fewer waves");
    assert_eq!(state(6), State::SameIsa);
    assert_eq!(state(8), State::Infeasible);
    assert!(found.windows(2).all(|w| w[0].state <= w[1].state));
    let strict = rank::candidates(&space, &tried, &isas, 0.0);
    assert_eq!(
        strict.iter().find(|c| c.points.contains(&2)).unwrap().state,
        State::Dominated
    );
    let without = rank::candidates(&space, &tried, &HashMap::new(), 0.02);
    assert!(
        without
            .iter()
            .filter(|c| c.points[0] != 0 && c.translation.feasible())
            .all(|c| c.state == State::Awaiting)
    );

    let to_game = |found: &[rank::Candidate], eta| {
        let kept = super::plan::promoted(found, eta);
        kept.iter().map(|c| c.points[0]).collect::<Vec<_>>()
    };
    assert_eq!(to_game(&found, 1), [1, 2], "the front, then the margin");
    assert_eq!(to_game(&found, 3), [1], "one in three, the first");
    let mut twice = tried.clone();
    twice.insert(10, ok("x2"));
    let mut same = isas.clone();
    same.insert("x2".into(), isa("X", [90.0, 50.0, 64.0, 0.0, 8.0]));
    let found = rank::candidates(&space, &twice, &same, 0.02);
    assert_eq!(to_game(&found, 1), [1, 2], "one ISA is measured once");
    assert_eq!(
        to_game(&without, 1).len(),
        7,
        "no ISA: every distinct DXIL but base's"
    );
}

#[test]
fn near_duplicates_are_held_out_together_and_the_split_stays() {
    let fact = |stage: &str, group: &str, n: u64| Facts {
        stage: stage.into(),
        group: group.into(),
        instructions: n,
    };
    let mut programs: BTreeMap<String, Facts> = (0..40)
        .map(|n| {
            (
                format!("{n:016x}.compute"),
                fact("compute", &format!("g{n}"), 20),
            )
        })
        .collect();
    programs.insert("aaaaaaaaaaaaaaaa.compute".into(), fact("compute", "g7", 20));
    let times = BTreeMap::new();
    let split = holdout::split(&programs, &times, 5);
    let side = |k: &str| split.held_out.contains(k);
    assert_eq!(
        side("aaaaaaaaaaaaaaaa.compute"),
        side(&format!("{:016x}.compute", 7))
    );
    assert!(!split.held_out.is_empty() && split.held_out.len() < programs.len());
    let mut more = programs.clone();
    more.insert("bbbbbbbbbbbbbbbb.pixel".into(), fact("pixel", "gp", 300));
    more.insert("cccccccccccccccc.pixel".into(), fact("pixel", "gq", 300));
    let after = holdout::split(&more, &times, 5);
    for key in programs.keys() {
        assert_eq!(
            after.held_out.contains(key),
            side(key),
            "{key} changed side"
        );
    }
    for (stratum, [n, out]) in &after.strata {
        assert!(*n < 2 || *out > 0, "{stratum}: none held out");
    }
}

#[test]
fn detection_grows_with_the_gain_and_the_rounds() {
    let d = |gain, cv, rounds| budget::detectability(1.0, gain, cv, 0.005, rounds);
    assert!(d(0.05, 0.05, 6) < d(0.10, 0.05, 6));
    assert!(d(0.05, 0.05, 6) < d(0.05, 0.05, 12));
    assert!(d(0.05, 0.10, 6) < d(0.05, 0.05, 6));
    let at_threshold = 1.959964 * 0.05 * (2.0f64 / 6.0).sqrt();
    assert!((d(at_threshold, 0.05, 6) - 0.5).abs() < 1e-3);
    assert_eq!(budget::detectability(0.0, 0.1, 0.05, 0.005, 6), 0.0);
    assert!(
        budget::detectability(0.001, 0.1, 0.0, 0.005, 6) < 0.1,
        "under the log's resolution"
    );
}

#[test]
fn a_refusal_is_an_infeasible_point_recorded_as_such() {
    let dir = scratch("refused");
    let mut programs = dump::programs(&[synthetic_dump(&dir)]).unwrap();
    let mut p = programs.remove(0);
    p.container.truncate(40);
    let (_, variants, _) = space_of(&SpaceArgs { inexact: false });
    let (outcome, dxil) = eval::translate(&p, &variants[0], Fidelity::L1);
    assert_eq!(outcome.status, Status::Refused, "{outcome:?}");
    assert!(outcome.reason.is_some() && dxil.is_empty() && !outcome.feasible());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_run_resumes_from_its_journal_and_never_reuses_another_translators() {
    let dir = scratch("resume");
    let dump = synthetic_dump(&dir);
    let out = dir.join("tune");
    tune(&[
        "run",
        s(&dump),
        "--out",
        s(&out),
        "--max-evals",
        "10",
        "--jobs",
        "2",
    ]);
    let path = out.join(journal::FILE);
    assert_eq!(lines(&path).len(), 10);
    tune(&["run", s(&dump), "--out", s(&out), "--jobs", "2"]);
    let all = lines(&path);
    tune(&["run", s(&dump), "--out", s(&out)]);
    assert_eq!(lines(&path), all, "a complete run evaluates nothing again");
    let keys: std::collections::BTreeSet<String> = all
        .iter()
        .map(|l| Entry::parse(l).unwrap().unwrap().keys.key)
        .collect();
    assert_eq!(keys.len(), all.len(), "no point evaluated twice");
    let loaded = viper_record::store::read(std::slice::from_ref(&path)).unwrap();
    assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    assert_eq!(loaded.runs.len(), all.len());
    for (run, line) in loaded.runs.iter().zip(&all) {
        assert_eq!(run.clone().sealed().run_id, run.run_id);
        assert_eq!(run.bench.id, "offline.shader.dxil");
        assert_eq!(run.toolchain["translator"], larp_shader::SOURCES);
        assert_eq!(Entry::parse(line).unwrap().unwrap().line(), *line);
    }
    let other = all
        .join("\n")
        .replace(larp_shader::SOURCES, &"0".repeat(64));
    std::fs::write(&path, other + "\n").unwrap();
    let journal = Journal::open(&out).unwrap();
    assert_eq!(journal.stale.values().sum::<usize>(), all.len());
    assert!(journal.entries().is_empty());
    assert!(journal.said().unwrap().contains("not reused"));
    let report = std::fs::read_to_string(out.join("tune.md")).unwrap();
    assert!(report.contains("not a verdict"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_isa_hash_leaves_comments_and_addresses_out() {
    let a = "shader main\n  vgpr_count(8)\n  v_add_f32  v1, v2, v3   // 000000000000: 06020702\nlabel_0004:\n  s_endpgm // 000000000004: BFB00000\n";
    let b = "; another header\n\tv_add_f32 v1, v2, v3 // 000000001100: 06020702\n\ts_endpgm\n";
    assert_eq!(eval::normalized(a), eval::normalized(b));
    assert_ne!(
        eval::normalized(a).0,
        eval::normalized(&a.replace("v3", "v4")).0
    );
    assert_eq!(
        eval::normalized(a).1,
        eval::normalized(&a.replace("v3", "v4")).1,
        "the shape keeps the mnemonics alone"
    );
}

/// A stand-in for RGA, NOT RGA: for a blob beginning `fail` it writes nothing and
/// ends with 0, as RGA does when it fails; else a listing of 16 VGPRs that names the
/// blob's size, with as many vector instructions as its size modulo 5 plus one.
#[cfg(unix)]
const STAND_IN: &str = r#"#!/bin/sh
blob=$6
while [ $# -gt 0 ]; do
  case "$1" in
    --isa) isa=$(dirname "$2"); shift ;;
  esac
  shift
done
[ "$(head -c 4 "$blob")" = "fail" ] && { echo "Error: failed"; exit 0; }
size=$(wc -c < "$blob" | tr -d ' ')
{
  printf 'shader main\n  vgpr_count(16)\n'
  n=$((size % 5 + 1))
  while [ $n -gt 0 ]; do printf '  v_mov_b32 v1, %d // 000000000000: 7E020280\n' "$size"; n=$((n - 1)); done
  printf '  s_endpgm // 000000000004: BFB00000\n'
} > "$isa/gfx1031_isa_comp.txt"
"#;

#[cfg(unix)]
fn stand_in(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let tool = dir.join("rga-stand-in.sh");
    std::fs::write(&tool, STAND_IN).unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    tool
}

#[cfg(unix)]
#[test]
fn rga_is_judged_by_the_files_it_leaves() {
    let dir = scratch("rga");
    let tool = stand_in(&dir);
    let compiler = eval::Compiler {
        tool: crate::rga::Tool {
            rga: Some(&tool),
            asic: "gfx1031",
            amdxc: None,
            extra: &[],
        },
        rootsigs: None,
        rs_bin: None,
        jobs: 1,
    };
    let blob = |dxil: &str, bytes: &[u8]| eval::Blob {
        dxil: dxil.repeat(32),
        stage: "compute".into(),
        program: "0123456789abcdef.compute".into(),
        bytes: bytes.to_vec(),
    };
    let made = compiler
        .compile(
            &dir.join("l2"),
            &[
                blob("a", b"DXBC one"),
                blob("b", b"fail here"),
                blob("c", b"DXBC two"),
            ],
        )
        .unwrap();
    assert!(made[0].feasible() && made[0].isa.is_some(), "{:?}", made[0]);
    assert_eq!(made[1].status, Status::Failed);
    assert!(
        made[1].reason.as_deref().unwrap().contains("no listing"),
        "{:?}",
        made[1].reason
    );
    assert_eq!(made[0].isa, made[2].isa, "two DXILs, one listing: one ISA");
    assert_eq!(made[0].counter("vgprs"), Some(16.0));
    assert!(compiler.toolchain().unwrap().contains_key("rga"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A play.log line of the card's times naming `programs` with their milliseconds.
fn card_times(programs: &[(String, f64)]) -> String {
    let draws: Vec<String> = programs
        .iter()
        .map(|(key, ms)| format!("compute {} {ms:.3}", &key[..16]))
        .collect();
    format!(
        "2026-01-01T00:00:00.000000Z  INFO larp_gpu::cardzones: the card's time by what ran (LARP_CARD_TIMES), \
         per frame over 300 frames: graphics queue 26.30 ms in 412 kinds, compute queue 1.20 ms in 3 kinds, \
         0.0 marks not taken (list full); the heaviest as ms a frame (stretches a frame, the longest stretch in \
         ms): between lists 1.250 (9.0, 0.300); the draws of all pipelines by their last stage's program (the \
         pixel program where there is one), the heaviest thirty of 380 as ms a frame: {}\n",
        draws.join("; ")
    )
}

/// The game's runs of plan `plan` as `results import bench` writes them: B 10 % faster
/// on every program, six rounds.
fn game_runs(plan: &str, programs: &[(String, f64)]) -> Vec<Record> {
    let mut records = Vec::new();
    for round in 1..=6 {
        for (side, factor) in [("A", 1.0), ("B", 0.9)] {
            for (n, (key, ms)) in programs.iter().enumerate() {
                let noise = 1.0 + 0.01 * ((round * 7 + n) % 3) as f64;
                let run = Run {
                    run_id: String::new(),
                    plan: Some(PlanRef {
                        id: plan.into(),
                        seed: None,
                        position: None,
                        round: Some(round),
                    }),
                    bench: BenchRef {
                        id: "game.card.program".into(),
                        version: 1,
                        params: BTreeMap::from([("program".to_owned(), key.as_str().into())]),
                    },
                    variant: Variant {
                        name: side.into(),
                        settings: BTreeMap::new(),
                    },
                    provenance: viper_record::Provenance {
                        tool: "Run-Bench.ps1".into(),
                        ..Default::default()
                    },
                    host: Default::default(),
                    toolchain: BTreeMap::new(),
                    conditions: BTreeMap::new(),
                    status: Status::Ok,
                    reason: None,
                    unit: "ms".into(),
                    samples: vec![ms * factor * noise; 3],
                    counters: BTreeMap::new(),
                    summary: None,
                };
                records.push(Record::Run(Box::new(run.sealed())));
            }
        }
    }
    records
}

/// The dump with times in the game for its programs: the dump, the log, the programs.
fn timed_dump(dir: &Path) -> (PathBuf, PathBuf, Vec<(String, f64)>) {
    let dump = synthetic_dump(dir);
    let programs: Vec<(String, f64)> = dump::programs(std::slice::from_ref(&dump))
        .unwrap()
        .iter()
        .enumerate()
        .map(|(n, p)| (p.key.clone(), 0.2 * (n + 1) as f64))
        .collect();
    let log = dir.join("play.log");
    std::fs::write(&log, card_times(&programs)).unwrap();
    (dump, log, programs)
}

/// L2 with a stand-in for RGA: each distinct DXIL compiled once, never again, and the
/// candidates ranked by their ISA.
#[cfg(unix)]
#[test]
fn each_distinct_dxil_goes_through_a_stand_in_rga_once() {
    let dir = scratch("l2");
    let (dump, log, _) = timed_dump(&dir);
    let tool = stand_in(&dir);
    let out = dir.join("tune");
    let run = [
        "run",
        s(&dump),
        "--out",
        s(&out),
        "--fidelity",
        "l2",
        "--rga",
        s(&tool),
        "--card-times",
        s(&log),
    ];
    tune(&run);
    let compiled = |out: &Path| {
        lines(&out.join(journal::FILE))
            .iter()
            .filter(|l| Entry::parse(l).unwrap().unwrap().fidelity() == Some(Fidelity::L2))
            .count()
    };
    let first = compiled(&out);
    let journal = Journal::open(&out).unwrap();
    let dxils: std::collections::BTreeSet<String> = journal
        .entries()
        .iter()
        .filter(|e| e.fidelity() == Some(Fidelity::L1))
        .filter_map(|e| e.keys.dxil.clone())
        .collect();
    assert_eq!(first, dxils.len(), "each distinct DXIL compiled once");
    tune(&run);
    assert_eq!(
        compiled(&out),
        first,
        "a DXIL compiled is not compiled again"
    );
    let report = std::fs::read_to_string(out.join("tune.md")).unwrap();
    assert!(
        report.contains("on the front at L2") || report.contains("same ISA as base"),
        "{report}"
    );
    tune(&["plan", "--out", s(&out), "--card-times", s(&log)]);
    let plan = std::fs::read_to_string(out.join("plan.json")).unwrap();
    assert!(
        !plan.contains("no ISA"),
        "every candidate has its ISA: no prior gain\n{plan}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The plan for the game, the game's runs (made here, as `results import bench`
/// writes them) imported into comparisons, and the report that shows them.
#[test]
fn the_plans_runs_come_back_as_comparisons() {
    let dir = scratch("game");
    let (dump, log, programs) = timed_dump(&dir);
    let out = dir.join("tune");
    tune(&["run", s(&dump), "--out", s(&out), "--card-times", s(&log)]);
    tune(&[
        "plan",
        "--out",
        s(&out),
        "--card-times",
        s(&log),
        "--comparisons",
        "2",
        "--explore",
        "0",
    ]);
    let plan: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("plan.json")).unwrap()).unwrap();
    let comparisons = plan["comparisons"].as_array().unwrap();
    assert!(!comparisons.is_empty() && comparisons.len() <= 2);
    let values: Vec<f64> = comparisons
        .iter()
        .map(|c| c["value"].as_f64().unwrap())
        .collect();
    assert!(values.windows(2).all(|w| w[0] >= w[1]), "{values:?}");
    let id = comparisons[0]["id"].as_str().unwrap();
    let viper = super::record::read_plan(&out.join("plans").join(format!("{id}.json"))).unwrap();
    assert_eq!(
        (viper.rounds, viper.tasks.len(), viper.variants.len()),
        (6, 12, 2)
    );
    let page = std::fs::read_to_string(out.join("plan.md")).unwrap();
    assert!(
        page.contains("Run-Bench.ps1")
            && page.contains(&format!("-Label {id}"))
            && page.contains("LARP_CARD_TIMES = '1'"),
        "{page}"
    );

    let store = dir.join("game.jsonl");
    viper_record::store::append(&store, &game_runs(id, &programs)).unwrap();
    tune(&["import", "--out", s(&out), s(&store)]);
    let made = viper_record::store::read(&[out.join("comparisons.jsonl")]).unwrap();
    assert_eq!(
        made.comparisons.len(),
        programs.len(),
        "every program the side measured"
    );
    assert!(
        made.comparisons
            .iter()
            .all(|c| c.verdict == viper_record::Verdict::Improved && c.ratio.estimate < 0.95)
    );
    let tasks = viper_record::store::read(&[out.join("plans").join(format!("{id}.journal.jsonl"))])
        .unwrap();
    assert_eq!(tasks.journal.len(), 12);
    tune(&["import", "--out", s(&out), s(&store)]);
    assert_eq!(
        viper_record::store::read(&[out.join("comparisons.jsonl")])
            .unwrap()
            .comparisons
            .len(),
        programs.len()
    );

    tune(&["report", "--out", s(&out), "--card-times", s(&log)]);
    let report = std::fs::read_to_string(out.join("tune.md")).unwrap();
    assert!(report.contains("B/A 0.9"), "{report}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn replay_compares_the_strategies_on_the_complete_table() {
    let dir = scratch("replay");
    let dump = synthetic_dump(&dir);
    let out = dir.join("tune");
    tune(&["run", s(&dump), "--out", s(&out), "--full"]);
    tune(&[
        "replay",
        "--out",
        s(&out),
        "--seeds",
        "3",
        "--budgets",
        "1,288",
    ]);
    let doc = crate::json::Json::parse(&std::fs::read_to_string(out.join("replay.json")).unwrap())
        .unwrap();
    let crate::json::Json::Arr(rows) = doc.get("rows") else {
        panic!("no rows")
    };
    let found = |strategy: &str, budget: f64| {
        rows.iter()
            .find(|r| {
                r.get("strategy").str() == Some(strategy) && r.get("budget").num() == Some(budget)
            })
            .and_then(|r| r.get("outputs").num())
            .unwrap()
    };
    for strategy in ["exhaustive", "random", "bandit"] {
        assert_eq!(found(strategy, 288.0), 1.0, "{strategy}");
        assert!(
            found(strategy, 1.0) < 1.0,
            "{strategy}: base alone is one output of several"
        );
    }
    assert!(
        std::fs::read_to_string(out.join("replay.md"))
            .unwrap()
            .contains("The bandit against random")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
