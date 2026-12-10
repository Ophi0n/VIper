//! The register of disagreements (`docs/viper/nuit/desaccords`): one TOML file per open
//! semantic question, its readings, its sources with their root and kind of evidence, the
//! hardware test that would settle it and VIper's choice. The test checks that every file
//! parses and says all of that.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::text;

const STATES: [&str; 4] = ["ouverte", "convergente", "tranchee", "inaccessible"];
const KINDS: [&str; 5] = ["document", "genere-du-document", "modele-de-compilateur", "emulateur", "capture-materielle"];
const WAYS: [&str; 4] = ["D3D12", "D3D12+AGS", "HIP", "aucune"];

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/viper/nuit/desaccords")
}

fn parsed(path: &Path) -> toml::Table {
    let body = std::fs::read_to_string(path).expect("a readable file");
    body.parse().unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every question of the register, by file stem, but the shared roots (`racines.toml`).
fn questions() -> Vec<(String, toml::Table)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder()).expect("the register").map(|e| e.expect("an entry").path()).collect();
    files.sort();
    (files.into_iter())
        .filter(|p| p.extension().is_some_and(|e| e == "toml") && !p.ends_with("racines.toml"))
        .map(|p| (p.file_stem().expect("a stem").to_string_lossy().into_owned(), parsed(&p)))
        .collect()
}

/// The ids of the register's questions.
pub(super) fn ids() -> BTreeSet<String> {
    questions().into_iter().map(|(id, _)| id).collect()
}

fn tables<'a>(t: &'a toml::Table, key: &str) -> Vec<&'a toml::Table> {
    (t.get(key).and_then(toml::Value::as_array).into_iter().flatten()).filter_map(toml::Value::as_table).collect()
}

fn roots() -> BTreeSet<String> {
    tables(&parsed(&folder().join("racines.toml")), "racine").into_iter().map(|r| text(r, "id").to_owned()).collect()
}

/// What is wrong with one question, empty where nothing is.
fn faults(stem: &str, q: &toml::Table, roots: &BTreeSet<String>, vectors: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut need = |ok: bool, what: String| {
        if !ok {
            out.push(what);
        }
    };
    need(text(q, "id") == stem, format!("id is not {stem}"));
    for key in ["question", "independance"] {
        need(!text(q, key).is_empty(), format!("no {key}"));
    }
    need(STATES.contains(&text(q, "etat")), "etat".into());
    let readings: BTreeSet<&str> = tables(q, "lecture").into_iter().map(|l| text(l, "nom")).collect();
    need(readings.len() >= 2 && tables(q, "lecture").iter().all(|l| !text(l, "enonce").is_empty()), "two readings, each stated".into());
    let sources = tables(q, "source");
    need(!sources.is_empty(), "no source".into());
    for s in sources {
        let name = text(s, "nom");
        need(!name.is_empty() && !text(s, "lieu").is_empty(), format!("a source without nom or lieu: {name}"));
        need(roots.contains(text(s, "racine")), format!("{name}: root {}", text(s, "racine")));
        need(KINDS.contains(&text(s, "nature")), format!("{name}: nature {}", text(s, "nature")));
        need((text(s, "nature") == "capture-materielle") == s.contains_key("appareil"), format!("{name}: a device goes with a capture"));
        need(readings.contains(text(s, "lecture")) || text(s, "lecture") == "muet", format!("{name}: reading {}", text(s, "lecture")));
    }
    let test = q.get("test_materiel").and_then(toml::Value::as_table);
    need(test.is_some_and(|t| text(t, "appareil").contains("6700 XT") && WAYS.contains(&text(t, "voie")) && !text(t, "d3d12").is_empty() && !text(t, "protocole").is_empty()), "test_materiel".into());
    let viper = q.get("viper").and_then(toml::Value::as_table);
    need(viper.is_some_and(|v| ["choix", "lieu", "risque"].iter().all(|k| !text(v, k).is_empty())), "viper".into());
    for v in q.get("vecteurs").and_then(toml::Value::as_array).into_iter().flatten() {
        let id = v.as_str().unwrap_or("");
        need(vectors.contains(id), format!("no vector {id} in rocjitsu.toml"));
    }
    out
}

#[test]
fn every_question_of_the_register_says_what_it_must() {
    let (roots, vectors) = (roots(), super::hardware::ids());
    let questions = questions();
    assert!(questions.len() >= 8, "{} questions", questions.len());
    let faults: Vec<String> = (questions.iter())
        .flat_map(|(stem, q)| faults(stem, q, &roots, &vectors).into_iter().map(move |f| format!("{stem}: {f}")))
        .collect();
    assert!(faults.is_empty(), "{faults:#?}");
}

#[test]
fn the_seeded_questions_are_there() {
    let ids = ids();
    for id in ["C1", "C2", "T3-C4", "nan-defaut", "snan-ieee0", "minmax-deux-nan", "omod"] {
        assert!(ids.contains(id), "no question {id}");
    }
}
