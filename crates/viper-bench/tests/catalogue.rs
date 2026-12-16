//! Every crate's bench catalogue (`crates/*/benches/catalogue.json`, `viper.bench/1`
//! definitions) against its benches: every definition is well formed and names a bench
//! file that has its id, every bench file has a definition, and every id a bench file
//! names is defined. Check the source files even on platforms that cannot run the benches.
//!
//! The fields `viper-record`'s strict reader requires are required here too (`kind`,
//! `metric` with a `mode` of `latency` or `throughput` where there is one, `protocol` with
//! `warmup_s`, `processes`, `samples_per_process` and `order`). A Criterion bench's axes
//! are `function` and `value`, the parameters `viper-lab results import criterion` gives
//! its runs, their values the strings Criterion names them by.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

const MODES: [&str; 2] = ["latency", "throughput"];
const HARNESSES: [&str; 3] = ["criterion", "gungraun", "count"];
const CRITERION_AXES: [&str; 2] = ["function", "value"];

fn bench_directories() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates folder");
    let mut found: Vec<PathBuf> = std::fs::read_dir(crates)
        .expect("the crates folder")
        .map(|e| e.expect("a crate").path().join("benches"))
        .filter(|benches| benches.is_dir())
        .collect();
    found.sort();
    found
}

/// The bench files of a `benches` folder, by target name.
fn bench_files(benches: &Path) -> BTreeMap<String, String> {
    std::fs::read_dir(benches)
        .expect("a benches folder")
        .map(|e| e.expect("a bench file").path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect()
}

/// The bench ids a source names: words `cpu.` and on, in quotes or backticks.
fn named_ids(source: &str) -> BTreeSet<String> {
    let id_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.';
    source
        .match_indices("cpu.")
        .filter(|&(at, _)| source[..at].ends_with(['"', '`']))
        .map(|(at, _)| {
            source[at..]
                .chars()
                .take_while(|&c| id_char(c))
                .collect::<String>()
                .trim_end_matches('.')
                .to_owned()
        })
        .collect()
}

fn text<'a>(def: &'a Value, field: &str) -> &'a str {
    def[field]
        .as_str()
        .unwrap_or_else(|| panic!("{}: no text `{field}`", def["id"]))
}

/// What one definition must hold, whatever its bench.
fn check(def: &Value) {
    let id = text(def, "id");
    assert_eq!(text(def, "schema"), "viper.bench/1", "{id}");
    assert!(
        id.starts_with("cpu.") && id.split('.').count() >= 3,
        "{id}: not cpu.<area>.<name>"
    );
    assert!(
        def["version"].as_u64().is_some_and(|v| v >= 1),
        "{id}: version"
    );
    assert!(!text(def, "description").is_empty(), "{id}: description");
    assert_eq!(text(def, "kind"), "cpu", "{id}");
    assert!(HARNESSES.contains(&text(def, "harness")), "{id}: harness");
    let metric = &def["metric"];
    assert!(
        ["name", "unit"]
            .iter()
            .all(|f| metric[f].as_str().is_some_and(|s| !s.is_empty())),
        "{id}: metric"
    );
    assert!(
        ["lower", "higher"].contains(&text(metric, "better")),
        "{id}: better"
    );
    assert!(
        metric["mode"].is_null() || MODES.contains(&text(metric, "mode")),
        "{id}: mode"
    );
    assert!(
        def["ops_per_iteration"].as_u64().is_some_and(|n| n >= 1),
        "{id}: ops_per_iteration"
    );
    let params = def["params"]
        .as_object()
        .unwrap_or_else(|| panic!("{id}: params"));
    assert!(
        params
            .values()
            .all(|axis| axis.as_array().is_some_and(|a| !a.is_empty())),
        "{id}: an empty axis"
    );
    if text(def, "harness") == "criterion" {
        assert!(
            params.keys().all(|k| CRITERION_AXES.contains(&k.as_str())),
            "{id}: axes other than function and value"
        );
        assert!(
            params
                .values()
                .flat_map(|a| a.as_array().unwrap())
                .all(Value::is_string),
            "{id}: a value that is no string"
        );
    }
    let protocol = &def["protocol"];
    assert!(
        protocol["warmup_s"].is_number() && protocol["order"].is_string(),
        "{id}: protocol"
    );
    assert!(
        ["processes", "samples_per_process"]
            .iter()
            .all(|f| protocol[f].as_u64().is_some_and(|n| n >= 1)),
        "{id}: protocol"
    );
    assert!(
        def["threshold_pct"].as_f64().is_some_and(|t| t > 0.0),
        "{id}: threshold_pct"
    );
    assert!(
        def["floor"].as_f64().is_some_and(|f| f > 0.0),
        "{id}: floor"
    );
    assert!(def["deterministic"].is_boolean(), "{id}: deterministic");
    assert!(
        def["asm_hash"].is_null() || def["asm_hash"].is_string(),
        "{id}: asm_hash"
    );
    assert!(
        def["platforms"].as_array().is_some_and(|p| !p.is_empty()),
        "{id}: platforms"
    );
}

#[test]
fn every_bench_has_a_definition_and_every_definition_a_bench() {
    let mut all_ids = BTreeSet::new();
    let found = bench_directories();
    assert!(found.contains(&Path::new(env!("CARGO_MANIFEST_DIR")).join("benches")));
    for benches in found {
        let files = bench_files(&benches);
        let catalogue = benches.join("catalogue.json");
        if files.is_empty() && !catalogue.exists() {
            continue;
        }
        let text_of = std::fs::read_to_string(&catalogue)
            .unwrap_or_else(|e| panic!("{}: {e}", catalogue.display()));
        let defs: Vec<Value> =
            serde_json::from_str(&text_of).unwrap_or_else(|e| panic!("{}: {e}", benches.display()));
        let mut defined: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for def in &defs {
            check(def);
            let (id, bench) = (text(def, "id"), text(def, "bench"));
            assert!(all_ids.insert(id.to_owned()), "{id}: defined twice");
            let source = files
                .get(bench)
                .unwrap_or_else(|| panic!("{id}: no bench {bench} in {}", benches.display()));
            assert!(
                named_ids(source).contains(id),
                "{id}: benches/{bench}.rs does not name it"
            );
            defined
                .entry(bench.to_owned())
                .or_default()
                .insert(id.to_owned());
        }
        for (bench, source) in &files {
            let ids = defined.get(bench).unwrap_or_else(|| {
                panic!("benches/{bench}.rs of {}: no definition", benches.display())
            });
            let unknown: Vec<_> = named_ids(source).difference(ids).cloned().collect();
            assert!(
                unknown.is_empty(),
                "benches/{bench}.rs names ids its catalogue does not define for it: {unknown:?}"
            );
        }
    }
}

#[test]
fn ids_are_read_whole_from_quotes_and_backticks() {
    let source =
        "group(\"cpu.shader.translate\"); /// `cpu.shader.passes`: see cpu.not.this. \"cpu.a.b.\"";
    let ids: Vec<String> = named_ids(source).into_iter().collect();
    assert_eq!(
        ids,
        ["cpu.a.b", "cpu.shader.passes", "cpu.shader.translate"]
    );
}
