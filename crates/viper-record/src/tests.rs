//! The formats and the store, on synthetic records.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde_json::json;

use crate::store::{append, append_new, read};
use crate::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("viper-record-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(variant: &str, samples: Vec<f64>) -> Run {
    Run {
        run_id: String::new(),
        plan: None,
        bench: BenchRef {
            id: "cpu.shader.translate".to_owned(),
            version: 1,
            params: BTreeMap::from([("size".to_owned(), json!(64))]),
        },
        variant: Variant {
            name: variant.to_owned(),
            settings: BTreeMap::from([("LARP_LOOP_EXIT".to_owned(), json!("0"))]),
        },
        provenance: Provenance {
            commit: Some("40c99c8".to_owned()),
            tool: "synthetic".to_owned(),
            ..Provenance::default()
        },
        host: Host::default(),
        toolchain: BTreeMap::from([("rustc".to_owned(), "1.98.1".to_owned())]),
        conditions: BTreeMap::new(),
        status: Status::Ok,
        reason: None,
        unit: "ns".to_owned(),
        summary: Summary::of(&samples),
        samples,
        counters: BTreeMap::new(),
    }
    .sealed()
}

#[test]
fn the_bench_definition_of_the_architecture_reads() {
    let line = r#"{"schema": "viper.bench/1", "id": "cpu.shader.translate", "version": 1,
        "description": "Traduction complète d'un programme synthétique", "kind": "cpu",
        "metric": {"name": "time_per_op", "unit": "ns", "better": "lower", "mode": "latency"},
        "ops_per_iteration": 1, "params": {"size": [64, 512, 4096], "threads": [1, 4, 8]},
        "protocol": {"warmup_s": 1.0, "processes": 5, "samples_per_process": 50, "order": "random"},
        "threshold_pct": 2.0, "floor": 0.5, "asm_hash": null}"#;
    let Record::Bench(bench) = Record::parse(&line.replace('\n', " ")).unwrap() else {
        panic!("not a bench");
    };
    assert_eq!(bench.metric.better, Better::Lower);
    assert_eq!(bench.params["size"].len(), 3);
    assert_eq!(bench.floor, Some(0.5));
    assert_eq!(
        Record::parse(&Record::Bench(bench.clone()).line()).unwrap(),
        Record::Bench(bench)
    );
}

#[test]
fn a_run_reads_back_as_written_and_its_id_is_its_content() {
    let written = run("base", vec![10.0, 11.0, 12.0, 10.5, 11.5, 10.8]);
    let line = Record::Run(Box::new(written.clone())).line();
    assert!(line.starts_with(r#"{"schema":"viper.run/1","#));
    assert_eq!(
        Record::parse(&line).unwrap(),
        Record::Run(Box::new(written.clone()))
    );
    assert_eq!(written.clone().sealed().run_id, written.run_id);
    let mut changed = written.clone();
    changed.samples[0] = 10.1;
    assert_ne!(changed.sealed().run_id, written.run_id);
}

#[test]
fn unknown_schemas_are_refused_and_unknown_fields_ignored() {
    let line = Record::Run(Box::new(run("base", vec![1.0]))).line();
    let newer = line.replace("viper.run/1", "viper.run/2");
    let error = format!("{:#}", Record::parse(&newer).unwrap_err());
    assert!(error.contains("viper.run/2"), "{error}");
    let untagged = line.replace(r#""schema":"viper.run/1","#, "");
    assert!(Record::parse(&untagged).is_err());
    let extra = line.replacen('{', r#"{"added_later":true,"#, 1);
    assert!(Record::parse(&extra).is_ok());
}

#[test]
fn a_summary_without_samples_is_kept_and_stands_for_the_run() {
    let mut imported = run("base", vec![]);
    imported.summary = Some(Summary {
        n: 46,
        median: 1.034,
        min: None,
        mean: Some(1.038),
        mad: None,
        p5: Some(1.008),
        p95: Some(1.062),
        ci95_median: None,
        lag1: None,
    });
    assert_eq!(imported.location(), Some(1.034));
    assert_eq!(imported.values(), [1.034]);
}

#[test]
fn the_store_reads_folders_dedups_runs_and_reports_bad_lines() {
    let dir = scratch("store");
    let (a, b) = (run("a", vec![1.0, 2.0]), run("b", vec![3.0]));
    let first = dir.join("a-first.jsonl");
    append(&first, &[Record::Run(Box::new(a.clone()))]).unwrap();
    append(&first, &[Record::Run(Box::new(a.clone()))]).unwrap();
    let nested = dir.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fs::write(
        nested.join("two.jsonl"),
        format!(
            "\u{feff}{}\n\nnot json\n{{\"schema\":\"viper.run/9\"}}\n",
            Record::Run(Box::new(b.clone())).line()
        ),
    )
    .unwrap();
    fs::write(dir.join("notes.txt"), "not read").unwrap();
    let loaded = read(std::slice::from_ref(&dir)).unwrap();
    assert_eq!(loaded.runs, [a, b]);
    assert_eq!(loaded.duplicates, 1);
    let problems: Vec<(String, usize)> = loaded
        .problems
        .iter()
        .map(|p| {
            (
                p.file.file_name().unwrap().to_string_lossy().into_owned(),
                p.line,
            )
        })
        .collect();
    assert_eq!(
        problems,
        [("two.jsonl".to_owned(), 3), ("two.jsonl".to_owned(), 4)]
    );
}

#[test]
fn append_new_skips_what_the_file_holds_and_a_changed_bench_is_a_problem() {
    let dir = scratch("append");
    let store = dir.join("runs.jsonl");
    let a = Record::Run(Box::new(run("a", vec![1.0])));
    let b = Record::Run(Box::new(run("b", vec![2.0])));
    assert_eq!(append_new(&store, std::slice::from_ref(&a)).unwrap(), 1);
    assert_eq!(append_new(&store, &[a, b]).unwrap(), 1);
    let bench = |threshold_pct| {
        Record::Bench(Bench {
            id: "game.frame_ms".to_owned(),
            version: 1,
            description: String::new(),
            kind: Kind::Game,
            metric: schema::Metric {
                name: "frame time".to_owned(),
                unit: "ms".to_owned(),
                better: Better::Lower,
                mode: None,
            },
            ops_per_iteration: 1.0,
            params: BTreeMap::new(),
            protocol: None,
            threshold_pct,
            floor: None,
            asm_hash: None,
        })
    };
    assert_eq!(append_new(&store, &[bench(3.0)]).unwrap(), 1);
    assert_eq!(append_new(&store, &[bench(3.0)]).unwrap(), 0);
    append(&store, &[bench(5.0)]).unwrap();
    let loaded = read(&[store]).unwrap();
    assert_eq!(loaded.runs.len(), 2);
    assert_eq!(loaded.benches.len(), 1);
    assert_eq!(loaded.problems.len(), 1);
    assert!(loaded.problems[0].error.contains("new version"));
}
