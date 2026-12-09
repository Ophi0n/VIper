use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use clap::Parser;
use larp_shader::emit::{HostModel, Options, ROOT_CBV_SPACE};
use viper_capture::synthetic::{self, Layout, Synthetic, Written};
use viper_capture::{Output, Package, Verdict, shader};

use super::*;
use crate::{cli, fixtures, text};

/// A fresh folder outside any repository, for one test.
pub fn folder(test: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir()
        .join(format!("viper-probe-replay-{}", std::process::id()))
        .join(format!("{test}-{}", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn bytes(dwords: &[u32]) -> Vec<u8> {
    dwords.iter().flat_map(|d| d.to_le_bytes()).collect()
}

/// A package of the proof of concept's program, one of its forms (`container`), on
/// `case`: the bindings `gpu::Pipeline` gives a container of the translator, and what the
/// console interpreter stores as the expected output.
pub fn fixture_package(test: &str, case: &text::Case, container: &[u8]) -> Package {
    let dir = folder(test);
    synthetic::write(
        &dir,
        &Synthetic {
            program: "vir-eligible",
            dxil: container,
            layout: Layout::RootViews {
                space: ROOT_CBV_SPACE,
            },
            constants: case.constants.to_vec(),
            inputs: vec![bytes(&case.input)],
            outputs: vec![Written {
                initial: vec![0; 4 * case.expect.len()],
                expected: bytes(&case.expect),
            }],
            dispatch: [1, 1, 1],
        },
    )
    .expect("the package is written");
    Package::open(&dir).expect("the package is read")
}

fn args(line: &str) -> Replay {
    match cli::Cli::try_parse_from(line.split(' ')).map(|c| c.command) {
        Ok(cli::Command::Replay(replay)) => replay,
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn a_replay_is_read_from_the_command_line() {
    let r = args("viper-probe replay pkg");
    assert_eq!(
        (r.package, r.adapter, r.out),
        ("pkg".into(), cli::Choice::Hardware, None)
    );
    assert!(r.dxil.is_empty() && r.translate.is_empty());
    let r = args(
        "viper-probe replay pkg --adapter warp --dxil a.dxil --dxil b.dxil --translate LARP_SHADER_OPT=0 --translate as-captured --out r.jsonl",
    );
    assert_eq!(r.adapter, cli::Choice::Warp);
    assert_eq!(r.dxil, [PathBuf::from("a.dxil"), PathBuf::from("b.dxil")]);
    assert_eq!(r.translate, ["LARP_SHADER_OPT=0", "as-captured"]);
    assert_eq!(r.out, Some("r.jsonl".into()));
}

#[test]
fn translation_changes_are_read() {
    assert_eq!(changes("as-captured"), Ok(Vec::new()));
    assert_eq!(
        changes("LARP_SHADER_OPT=0, LARP_FMA_FORM=fast"),
        Ok(vec![
            ("LARP_SHADER_OPT".into(), "0".into()),
            ("LARP_FMA_FORM".into(), "fast".into())
        ])
    );
    assert!(changes("LARP_SHADER_OPT").is_err_and(|e| e.contains("NAME=VALUE")));
    assert!(changes("=1").is_err_and(|e| e.contains("names no setting")));
}

#[test]
fn both_forms_of_a_program_keep_the_packages_bindings() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("forms", &cases[0], fixtures::WAVE_FAITHFUL);
    let base = base(&p).expect("its DXIL");
    assert_eq!(base.refused, None);
    assert_eq!(base.dxil, fixtures::WAVE_FAITHFUL);
    assert_eq!(refusal(&p, fixtures::PER_LANE), None);
    let mut in_a_table = p.manifest.clone();
    in_a_table.root = synthetic::write(
        &folder("table"),
        &Synthetic {
            program: "table",
            dxil: fixtures::PER_LANE,
            layout: Layout::Table,
            constants: vec![0; 4],
            inputs: vec![vec![0; 16]],
            outputs: vec![Written {
                initial: vec![0; 16],
                expected: vec![0; 16],
            }],
            dispatch: [1, 1, 1],
        },
    )
    .expect("written")
    .root;
    let elsewhere = Package {
        dir: p.dir.clone(),
        manifest: in_a_table,
    };
    assert!(refusal(&elsewhere, fixtures::PER_LANE).is_some_and(|why| why.contains("space1")));
}

#[test]
fn variants_are_the_base_then_each_one_asked_for() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("variants", &cases[1], fixtures::WAVE_FAITHFUL);
    let other = p.dir.join("per-lane.dxil");
    std::fs::write(&other, fixtures::PER_LANE).unwrap();
    let line = format!(
        "viper-probe replay {} --dxil {}",
        p.dir.display(),
        other.display()
    );
    let all = variants(
        &p,
        &Replay {
            package: p.dir.clone(),
            adapter: cli::Choice::Warp,
            dxil: vec![other],
            translate: Vec::new(),
            out: None,
        },
    )
    .unwrap();
    assert_eq!(
        all.iter().map(|v| v.refused.is_none()).collect::<Vec<_>>(),
        [true, true],
        "{line}"
    );
    assert!(all[1].name.ends_with("per-lane.dxil"));
    let translate = Replay {
        package: p.dir.clone(),
        adapter: cli::Choice::Warp,
        dxil: Vec::new(),
        translate: vec!["as-captured".into()],
        out: None,
    };
    assert!(variants(&p, &translate).is_err_and(|e| e.contains("no console program")));
}

#[test]
fn a_packages_settings_translate_under_the_same_options() {
    let host = HostModel {
        amd: true,
        rdna2: true,
        max_wave: 64,
        view_heap_limit: 1 << 20,
        view_title_limit: 900_000,
        native_half: true,
        ..HostModel::default()
    };
    let captured = Options::from_vars(
        |name| (name == "LARP_FMA_FORM").then(|| "fast".to_owned()),
        host,
    );
    let settings = shader::settings(&captured);
    assert_eq!(shader::options(&settings).digest(), captured.digest());
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let mut p = fixture_package("settings", &cases[2], fixtures::WAVE_FAITHFUL);
    p.manifest.translation.settings = settings;
    let changed = settings_with(&p, &changes("LARP_SHADER_OPT=0").unwrap());
    assert_eq!(changed["LARP_SHADER_OPT"], "0");
    assert_ne!(shader::options(&changed).digest(), captured.digest());
    let unset = settings_with(&p, &changes("LARP_FMA_FORM=").unwrap());
    assert!(!unset.contains_key("LARP_FMA_FORM"));
}

#[test]
fn runs_are_judged_and_recorded() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("judged", &cases[3], fixtures::WAVE_FAITHFUL);
    let v = base(&p).unwrap();
    let right = p.manifest.outputs.clone();
    let wrong = vec![Output {
        resource: right[0].resource,
        hash: viper_capture::hash(b"other"),
    }];
    assert_eq!(
        verdict(&p, &Ok(vec![right.clone(), right.clone()])).0,
        Verdict::Ok
    );
    assert_eq!(
        verdict(&p, &Ok(vec![wrong.clone(), wrong.clone()])).0,
        Verdict::OutputMismatch
    );
    assert_eq!(
        verdict(&p, &Ok(vec![right.clone(), wrong.clone()])).0,
        Verdict::Nondeterministic
    );
    assert_eq!(
        verdict(&p, &Err("the device was removed".into())).0,
        Verdict::Failed
    );
    let r = record(&p, &v, "WARP", Verdict::Ok, None, &[right.clone(), right]);
    assert_eq!(
        (
            r.program.as_str(),
            r.variant.as_str(),
            r.outputs[0].runs.len()
        ),
        ("vir-eligible", "base", 2)
    );
    assert!(!r.json().contains('\n'));
    assert_eq!(viper_capture::Replayed::parse(&r.json()), Ok(r.clone()));
    assert_eq!(line(&r), "base: ok");
}
