//! The `results` commands on synthetic fixtures: nothing measured, nothing
//! of a title.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde_json::{Value, json};
use viper_record::changepoint::EDivisive;
use viper_record::rng::SplitMix64;
use viper_record::store::{append, read};
use viper_record::{Record, Run, Status, Verdict};

use super::*;

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

fn parse(args: &[&str]) -> Command {
    Cli::try_parse_from([&["results"], args].concat())
        .unwrap()
        .command
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("viper-lab-results-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

fn imported(args: &[&str]) -> Vec<Record> {
    let Command::Import { source } = parse(args) else {
        panic!("not an import");
    };
    import::records(&source).unwrap()
}

fn runs(records: &[Record]) -> Vec<&Run> {
    records
        .iter()
        .filter_map(|r| match r {
            Record::Run(run) => Some(run.as_ref()),
            _ => None,
        })
        .collect()
}

fn find<'a>(runs: &[&'a Run], id: &str, param: Option<&str>) -> Vec<&'a Run> {
    runs.iter()
        .copied()
        .filter(|r| r.bench.id == id)
        .filter(|r| param.is_none_or(|p| r.bench.params.values().any(|v| v == p)))
        .collect()
}

#[test]
fn criterion_samples_become_times_per_iteration() {
    let dir = scratch("criterion");
    let new = dir.join("translate/small/64/new");
    fs::create_dir_all(&new).unwrap();
    fs::create_dir_all(dir.join("translate/small/64/base")).unwrap();
    fs::write(
        new.join("benchmark.json"),
        r#"{"group_id":"translate","function_id":"small","value_str":"64","throughput":{"Elements":64},"full_id":"translate/small/64","directory_name":"translate/small/64","title":"translate/small/64"}"#,
    )
    .unwrap();
    fs::write(
        new.join("sample.json"),
        r#"{"sampling_mode":"Linear","iters":[10.0,20.0,30.0],"times":[1000.0,2100.0,2940.0]}"#,
    )
    .unwrap();
    let store = dir.join("store.jsonl");
    let args = [
        "import",
        "criterion",
        text(&dir),
        "--out",
        text(&store),
        "--no-host-detect",
        "--commit",
        "abc",
    ];
    let records = imported(&args);
    let found = runs(&records);
    assert_eq!(found.len(), 1);
    let run = found[0];
    assert_eq!(run.bench.id, "cpu.translate");
    assert_eq!(run.bench.params["function"], "small");
    assert_eq!(run.bench.params["value"], "64");
    assert_eq!(run.samples, [100.0, 105.0, 98.0]);
    assert_eq!(run.unit, "ns");
    assert_eq!(run.counters["iterations"], 60.0);
    assert_eq!(run.counters["throughput_elements"], 64.0);
    assert_eq!(run.summary.as_ref().unwrap().median, 100.0);
    assert_eq!(run.provenance.commit.as_deref(), Some("abc"));
    let Command::Import { source } = parse(&args) else {
        unreachable!()
    };
    import::run(source).unwrap();
    let Command::Import { source } = parse(&args) else {
        unreachable!()
    };
    import::run(source).unwrap();
    assert_eq!(read(&[store]).unwrap().runs.len(), 1);
}

fn samples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/bench/samples")
}

#[test]
fn the_bench_scripts_samples_import_by_side_and_round() {
    let store = scratch("bench").join("store.jsonl");
    let records = imported(&[
        "import",
        "bench",
        text(&samples_dir()),
        "--out",
        text(&store),
        "--no-host-detect",
        "--condition",
        "cache=warm",
    ]);
    let all = runs(&records);
    let frames = find(&all, "game.frame_ms", None);
    assert_eq!(frames.len(), 4);
    let a1 = frames
        .iter()
        .find(|r| r.variant.name == "A" && r.plan.as_ref().unwrap().round == Some(1))
        .unwrap();
    assert_eq!(a1.samples, [33.3, 31.3, 29.4]);
    assert_eq!(a1.status, Status::Ok);
    assert_eq!(a1.conditions["pipelines"], "settled");
    assert_eq!(a1.conditions["cache"], "warm");
    assert_eq!(a1.plan.as_ref().unwrap().id, "SYNTHETIC-samples");
    assert_eq!(a1.variant.settings["env"]["LARP_CARD_TIMES"], "1");
    assert!(a1.provenance.binary.as_deref().unwrap().starts_with("AAAA"));
    let program = find(&all, import::PROGRAM, Some("39f0e9aeb156a61c.compute"));
    let rounds: Vec<_> = program
        .iter()
        .map(|r| r.plan.as_ref().unwrap().round)
        .collect();
    assert_eq!(rounds, [Some(1), Some(1)]);
    assert_eq!(program[0].samples, [4.0, 4.2, 4.4]);
    let fps = find(&all, "game.fps", None);
    assert!(fps.iter().all(|r| r.summary.is_some()));
    let definitions = records
        .iter()
        .filter(|r| matches!(r, Record::Bench(_)))
        .count();
    assert_eq!(definitions, 15);
    let gaps = find(&all, import::GAP, None);
    assert!(!gaps.is_empty());
    assert!(find(&all, import::ZONE, None).iter().all(|r| {
        let zone = r.bench.params["zone"].as_str().unwrap();
        !zone.starts_with("between lists")
    }));
}

#[test]
fn a_run_with_pipelines_being_made_is_refused() {
    let dir = scratch("backlog");
    let run = dir.join("A-1");
    fs::create_dir_all(&run).unwrap();
    let source = samples_dir().join("A-1");
    fs::copy(source.join("run.json"), run.join("run.json")).unwrap();
    let log = fs::read_to_string(source.join("play.log")).unwrap();
    fs::write(
        run.join("play.log"),
        log.replace("(0 being made)", "(120 being made)"),
    )
    .unwrap();
    let store = dir.join("store.jsonl");
    let records = imported(&[
        "import",
        "bench",
        text(&dir),
        "--out",
        text(&store),
        "--no-host-detect",
    ]);
    let all = runs(&records);
    assert!(all.iter().all(|r| r.status == Status::Refused));
    assert_eq!(all[0].conditions["pipelines"], "backlog");
    assert_eq!(all[0].conditions["pipelines_being_made_max"], 120.0);
}

#[test]
fn every_number_cardtimes_reads_has_a_bench_id() {
    for name in crate::cardtimes::METRICS {
        assert!(
            import::GAME.iter().any(|(known, ..)| *known == name),
            "{name}"
        );
    }
}

fn cardtimes_json(median: f64) -> Value {
    let stats = |median: f64, n: u64| json!({"mean": median, "median": median, "p5": median * 0.9, "p95": median * 1.1, "samples": n});
    let log = json!({
        "frame_lines": 10, "kept": 8, "names_withheld": 0,
        "metrics": {"ms/frame": stats(40.0, 8), "fps": stats(25.0, 8)},
        "programs": {"1111111111111111.pixel": stats(median, 8), "2222222222222222.compute": stats(0.5, 8), "3333333333333333.pixel": stats(0.0, 0)},
        "zones": {"layer: the present's copy": stats(0.4, 8)}
    });
    json!({"kind": "cardtimes", "min_draws": 2000, "logs": [log], "all": {}})
}

#[test]
fn cardtimes_json_imports_summaries_by_program() {
    let dir = scratch("cardtimes");
    let file = dir.join("cardtimes.json");
    fs::write(&file, cardtimes_json(1.5).to_string()).unwrap();
    let store = dir.join("store.jsonl");
    let records = imported(&[
        "import",
        "cardtimes",
        text(&file),
        "--out",
        text(&store),
        "--no-host-detect",
        "--condition",
        "cache=cold",
        "--condition",
        "pipelines=backlog",
        "--host",
        "gpu=synthetic",
    ]);
    let all = runs(&records);
    let program = find(&all, import::PROGRAM, Some("1111111111111111.pixel"));
    assert_eq!(program.len(), 1);
    assert!(program[0].samples.is_empty());
    assert_eq!(program[0].location(), Some(1.5));
    assert_eq!(program[0].summary.as_ref().unwrap().n, 8);
    assert_eq!(program[0].status, Status::Refused);
    assert_eq!(program[0].host.gpu.as_deref(), Some("synthetic"));
    assert!(find(&all, import::PROGRAM, Some("3333333333333333.pixel")).is_empty());
    assert_eq!(find(&all, import::ZONE, None).len(), 1);
    assert_eq!(find(&all, "game.fps", None).len(), 1);
    assert!(fs::write(&file, "{\"kind\": \"report\"}").is_ok());
    let Command::Import { source } =
        parse(&["import", "cardtimes", text(&file), "--out", text(&store)])
    else {
        unreachable!()
    };
    assert!(import::records(&source).is_err());
}

/// Synthetic runs of one bench: `rounds` paired rounds, a run of each
/// variant in each, thirty samples around 100 times the variant's factor.
fn synthetic_runs(rounds: usize, factors: &[(&str, f64)], commit: &str, seed: u64) -> Vec<Record> {
    let mut rng = SplitMix64::new(seed);
    let mut records = Vec::new();
    for round in 1..=rounds {
        for (variant, factor) in factors {
            let samples: Vec<f64> = (0..30)
                .map(|_| 100.0 * factor * (1.0 + 0.01 * rng.normal()))
                .collect();
            let run = Run {
                run_id: String::new(),
                plan: Some(viper_record::PlanRef {
                    id: "p".to_owned(),
                    seed: Some(seed),
                    position: None,
                    round: Some(round),
                }),
                bench: viper_record::BenchRef {
                    id: "cpu.synthetic".to_owned(),
                    version: 1,
                    params: BTreeMap::new(),
                },
                variant: viper_record::Variant {
                    name: (*variant).to_owned(),
                    settings: BTreeMap::new(),
                },
                provenance: viper_record::Provenance {
                    commit: Some(commit.to_owned()),
                    tool: "synthetic".to_owned(),
                    started: Some(format!("2026-12-{:02}T00:00:00Z", round)),
                    ..Default::default()
                },
                host: viper_record::Host::default(),
                toolchain: BTreeMap::new(),
                conditions: BTreeMap::new(),
                status: Status::Ok,
                reason: None,
                unit: "ns".to_owned(),
                summary: viper_record::Summary::of(&samples),
                samples,
                counters: BTreeMap::new(),
            };
            records.push(Record::Run(Box::new(run.sealed())));
        }
    }
    records
}

fn ask(reference: &str, candidate: &str) -> compare::Ask {
    compare::Ask {
        by: compare::By::Variant,
        reference: reference.to_owned(),
        candidate: candidate.to_owned(),
        threshold_pct: None,
        seed: 3,
        resamples: 1000,
    }
}

fn loaded(records: &[Record], name: &str) -> viper_record::store::Loaded {
    let store = scratch(name).join("store.jsonl");
    append(&store, records).unwrap();
    read(&[store]).unwrap()
}

#[test]
fn compare_pairs_rounds_and_writes_comparisons() {
    let records = synthetic_runs(8, &[("A", 1.0), ("B", 1.06)], "c1", 5);
    let loaded = loaded(&records, "compare");
    let (made, md) = compare::comparisons(&loaded, &ask("A", "B"));
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].verdict, Verdict::Regressed);
    assert_eq!(made[0].design, viper_record::schema::Design::Paired);
    assert!(md.contains("**Regressed**"), "{md}");
    let (none, md) = compare::comparisons(&loaded, &ask("A", "C"));
    assert!(none.is_empty());
    assert!(md.contains("only A"), "{md}");
    let Command::Compare { stores, .. } =
        parse(&["compare", "x", "--reference", "A", "--candidate", "B"])
    else {
        unreachable!()
    };
    assert_eq!(stores.len(), 1);
    let out = scratch("compare-out").join("comparisons.jsonl");
    compare::run(&loaded, &ask("A", "B"), Some(&out)).unwrap();
    compare::run(&loaded, &ask("A", "B"), Some(&out)).unwrap();
    assert_eq!(read(&[out]).unwrap().comparisons.len(), 1);
}

#[test]
fn compare_by_commit_keeps_variants_apart() {
    let mut records = synthetic_runs(4, &[("A", 1.0)], "1111aaaa", 1);
    records.extend(synthetic_runs(4, &[("A", 0.9)], "2222bbbb", 2));
    let loaded = loaded(&records, "commits");
    let ask = compare::Ask {
        by: compare::By::Commit,
        ..ask("1111", "2222")
    };
    let (made, _) = compare::comparisons(&loaded, &ask);
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].by, "commit");
    assert_eq!(made[0].verdict, Verdict::Improved);
}

fn stepped(name: &str) -> viper_record::store::Loaded {
    let mut records = synthetic_runs(15, &[("A", 1.0)], "c1", 7);
    let mut later = synthetic_runs(15, &[("A", 1.2)], "c2", 8);
    for record in &mut later {
        let Record::Run(run) = record else { continue };
        let round = run.plan.as_ref().unwrap().round.unwrap();
        run.provenance.started = Some(format!("2027-01-{round:02}T00:00:00Z"));
        **run = run.as_ref().clone().sealed();
    }
    records.extend(later);
    loaded(&records, name)
}

#[test]
fn history_finds_the_step_and_never_mixes_environments() {
    let mut loaded = stepped("history");
    let mut elsewhere = loaded.runs[0].clone();
    elsewhere.host.gpu = Some("another card".to_owned());
    loaded.runs.push(elsewhere.sealed());
    let config = EDivisive {
        seed: 4,
        ..EDivisive::default()
    };
    let all = history::series(&loaded, &config);
    assert_eq!(all.len(), 2);
    let long = all.iter().find(|s| s.points.len() == 30).unwrap();
    assert_eq!(long.changes.len(), 1);
    assert_eq!(long.changes[0].index, 15);
    assert!((long.changes[0].change_pct - 20.0).abs() < 2.0);
    let short = all.iter().find(|s| s.points.len() == 1).unwrap();
    assert!(short.note.is_some());
}

#[test]
fn the_dashboard_is_one_file_without_scripts_and_the_same_each_time() {
    let loaded = stepped("dashboard");
    let config = EDivisive::default();
    let all = history::series(&loaded, &config);
    let html = dashboard::page(&all, &config);
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(!html.contains("<script") && !html.contains("http") && !html.contains("<link"));
    assert_eq!(html.matches("<svg").count(), 1);
    assert_eq!(html.matches("class=\"dot\"").count(), 30);
    assert_eq!(html.matches("class=\"change\"").count(), 1);
    assert_eq!(
        html,
        dashboard::page(&history::series(&loaded, &config), &config)
    );
    let out = scratch("dashboard").join("page/dashboard.html");
    dashboard::run(&loaded, &config, &out).unwrap();
    assert!(out.is_file());
}

#[test]
fn the_report_ranks_by_measured_cost_and_labels_estimates() {
    let dir = scratch("report");
    let file = dir.join("cardtimes.json");
    fs::write(&file, cardtimes_json(1.5).to_string()).unwrap();
    let store = dir.join("store.jsonl");
    let args = [
        "import",
        "cardtimes",
        text(&file),
        "--out",
        text(&store),
        "--no-host-detect",
    ];
    let Command::Import { source } = parse(&args) else {
        unreachable!()
    };
    import::run(source).unwrap();
    let factors = dir.join("report.json");
    let potential =
        |factor: f64, basis: &str| json!({"potential": {"factor": factor, "basis": basis}});
    let programs = json!({
        "1111111111111111.pixel": potential(3.0, "isa"),
        "2222222222222222.compute": potential(0.8, "dxil"),
    });
    fs::write(
        &factors,
        json!({"kind": "report", "programs": programs}).to_string(),
    )
    .unwrap();
    let loaded = read(&[store]).unwrap();
    let benches = ["game.card.program".to_owned(), "game.card.zone".to_owned()];
    let out = dir.join("out");
    report::run(&loaded, &benches, Some(&factors), 10, Some(&out)).unwrap();
    let text = fs::read_to_string(out.join("report.json")).unwrap();
    let json: Value = serde_json::from_str(&text).unwrap();
    let components = json["groups"][0]["components"].as_array().unwrap();
    let names: Vec<&str> = components
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "1111111111111111.pixel",
            "2222222222222222.compute",
            "layer: the present's copy"
        ]
    );
    assert_eq!(components[0]["estimate"]["saving_ms"], 1.0);
    assert_eq!(components[1]["estimate"]["saving_ms"], 0.0);
    assert_eq!(components[0]["share_pct"], 100.0 * 1.5 / 40.0);
    assert!(json["estimates"].as_str().unwrap().starts_with("estimate"));
    let md = fs::read_to_string(out.join("report.md")).unwrap();
    assert!(md.contains("saving (estimate)"));
    let csv = fs::read_to_string(out.join("report.csv")).unwrap();
    assert_eq!(csv.lines().count(), 4);
}

#[test]
fn a_plan_is_made_followed_and_resumed() {
    let dir = scratch("plan");
    let spec = dir.join("spec.json");
    let instance = json!({"id": "game.frame_ms", "version": 1, "params": {"scene": "synthetic"}});
    let variants = json!([{"name": "A"}, {"name": "B", "settings": {"LARP_LOOP_EXIT": "0"}}]);
    let body = |rounds: usize| {
        json!({"id": "loop-exit", "kind": "game", "rounds": rounds, "instances": [instance], "variants": variants})
            .to_string()
    };
    fs::write(&spec, body(6)).unwrap();
    let plan_path = dir.join("plan.json");
    let made = |args: &[&str]| {
        let Command::Plan(args) = parse(args) else {
            unreachable!()
        };
        plan::run(args)
    };
    made(&[
        "plan",
        text(&spec),
        "--out",
        text(&plan_path),
        "--seed",
        "11",
    ])
    .unwrap();
    assert!(made(&["plan", text(&spec), "--out", text(&plan_path)]).is_err());
    let plan = plan::read_plan(&plan_path).unwrap();
    assert_eq!(plan.seed, 11);
    assert_eq!(plan.tasks.len(), 12);
    made(&["plan", "mark", text(&plan_path), "1"]).unwrap();
    made(&[
        "plan",
        "mark",
        text(&plan_path),
        "2",
        "--status",
        "refused",
        "--reason",
        "pipelines",
    ])
    .unwrap();
    assert!(made(&["plan", "mark", text(&plan_path), "13"]).is_err());
    assert!(
        made(&[
            "plan",
            "mark",
            text(&plan_path),
            "3",
            "--status",
            "finished"
        ])
        .is_err()
    );
    made(&["plan", "status", text(&plan_path)]).unwrap();
    let journal = read(&[dir.join("plan.journal.jsonl")]).unwrap().journal;
    assert_eq!(journal.len(), 2);
    assert!(journal[0].at.as_deref().unwrap().ends_with('Z'));
    let page = plan::status_page(&plan, &journal);
    assert!(page.contains("1 of 12 tasks done, 11 remaining"), "{page}");
    assert!(page.contains("Next: task 2"), "{page}");
    let short = dir.join("short.json");
    fs::write(&short, body(5)).unwrap();
    let short_plan = dir.join("short-plan.json");
    assert!(made(&["plan", text(&short), "--out", text(&short_plan)]).is_err());
}
