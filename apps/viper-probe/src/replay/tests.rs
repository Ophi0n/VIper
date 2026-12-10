use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use clap::Parser;
use larp_shader::emit::{HostModel, Options, ROOT_CBV_SPACE};
use viper_capture::synthetic::{self, Layout, Synthetic, Written};
use viper_capture::{Output, Package, Verdict, shader};

use super::*;
use crate::lab::json::Json;
use crate::lab::record::Status;
use crate::lab::spec::Mode;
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

fn parsed(words: &[&str]) -> Replay {
    match cli::Cli::try_parse_from(words).map(|c| c.command) {
        Ok(cli::Command::Replay(replay)) => replay,
        other => panic!("{words:?}: {other:?}"),
    }
}

fn args(line: &str) -> Replay {
    parsed(&line.split(' ').collect::<Vec<_>>())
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
    assert!(!r.aa && r.variants_file.is_none());
    let r = args("viper-probe replay pkg --aa --variants-file variants.txt");
    assert!(r.aa);
    assert_eq!(r.variants_file, Some("variants.txt".into()));
}

#[test]
fn a_variants_file_is_a_change_a_line() {
    let text = "# viper-lab autolab variants\n\nLARP_JOIN_EDGES=0\n  LARP_LOOP_EXIT=0,LARP_WAVE_FLOW=proven  \n# LARP_FMA_FORM=fast\n";
    assert_eq!(
        variants_file(text),
        [
            "LARP_JOIN_EDGES=0",
            "LARP_LOOP_EXIT=0,LARP_WAVE_FLOW=proven"
        ]
    );
    assert!(variants_file("# nothing\n\n").is_empty());
}

#[test]
fn translation_changes_are_read() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("changes", &cases[0], fixtures::WAVE_FAITHFUL);
    let captured = shader::options(&p.manifest.translation.settings);
    let same = options_with(&p, "as-captured").map(|o| o.digest());
    assert_eq!(same, Ok(captured.digest()));
    let both = options_with(&p, "LARP_SHADER_OPT=0, LARP_FMA_FORM=fast").unwrap();
    let canonical = both.canonical();
    assert!(
        canonical.contains("LARP_SHADER_OPT=0\n") && canonical.contains("LARP_FMA_FORM=fast\n")
    );
    let refused = |text: &str, why: &str| {
        let found = options_with(&p, text);
        assert!(
            found.as_ref().is_err_and(|e| e.contains(why)),
            "{text}: {found:?}"
        );
    };
    refused("LARP_SHADER_OPT", "NAME=VALUE");
    refused("=1", "names no setting");
    refused("LARP_NO_SUCH_SWITCH=1", "no setting of the translator");
}

#[test]
fn both_forms_of_a_program_keep_the_packages_bindings() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("forms", &cases[0], fixtures::WAVE_FAITHFUL);
    let base = base(&p, false).expect("its DXIL");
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
    let dir = p.dir.display().to_string();
    let other = other.display().to_string();
    let all = variants(
        &p,
        &parsed(&["viper-probe", "replay", &dir, "--dxil", &other]),
    )
    .unwrap();
    assert_eq!(
        all.iter().map(|v| v.refused.is_none()).collect::<Vec<_>>(),
        [true, true]
    );
    assert!(all[1].name.ends_with("per-lane.dxil"));
    assert_eq!(
        (all[0].settings.as_deref(), all[1].settings.as_deref()),
        (Some("as-captured"), None)
    );
    let translate = parsed(&["viper-probe", "replay", &dir, "--translate", "as-captured"]);
    assert!(variants(&p, &translate).is_err_and(|e| e.contains("no console program")));
    let twin = variants(&p, &parsed(&["viper-probe", "replay", &dir, "--aa"])).unwrap();
    assert_eq!(
        twin.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(),
        ["base", "aa:base"]
    );
    assert_eq!(twin[1].dxil, twin[0].dxil);
    assert_eq!(twin[1].settings_digest, twin[0].settings_digest);
    let listed = p.dir.join("variants.txt");
    std::fs::write(&listed, "# a comment\nLARP_JOIN_EDGES=0\n").unwrap();
    let listed = listed.display().to_string();
    let from_file = parsed(&["viper-probe", "replay", &dir, "--variants-file", &listed]);
    assert!(variants(&p, &from_file).is_err_and(|e| e.contains("no console program")));
    let missing = parsed(&[
        "viper-probe",
        "replay",
        &dir,
        "--variants-file",
        "/no/such/file",
    ]);
    assert!(variants(&p, &missing).is_err_and(|e| e.contains("/no/such/file")));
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
    assert_eq!(
        options_with(&p, "as-captured").unwrap().digest(),
        captured.digest()
    );
    let changed = options_with(&p, "LARP_SHADER_OPT=0").unwrap();
    assert!(changed.canonical().contains("LARP_SHADER_OPT=0\n"));
    assert_ne!(changed.digest(), captured.digest());
    let unset = options_with(&p, "LARP_FMA_FORM=").unwrap();
    assert!(unset.canonical().contains("LARP_FMA_FORM=fmad\n"));
}

#[test]
fn a_translation_that_widens_every_program_is_refused_unless_asked_for() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let mut p = fixture_package("widen", &cases[6], fixtures::WAVE_FAITHFUL);
    for (text, widens) in [
        ("LARP_AMD_WIDEN=all", true),
        ("LARP_AMD_WIDEN=1", true),
        ("LARP_AMD_WIDEN=off", false),
        ("LARP_AMD_WIDEN=", false),
        ("as-captured", false),
    ] {
        let options = options_with(&p, text).unwrap();
        let why = forbidden(&options, false);
        assert_eq!(why.is_some(), widens, "{text}");
        assert!(why.is_none_or(|w| w.contains("LARP_AMD_WIDEN=all")));
        assert_eq!(forbidden(&options, true), None, "{text}, asked for");
    }
    assert_eq!(base(&p, false).unwrap().forbidden, None);
    p.manifest
        .translation
        .settings
        .insert("LARP_AMD_WIDEN".to_owned(), "all".to_owned());
    let refused = base(&p, false).unwrap();
    assert!(refused.forbidden.is_some());
    assert_eq!(base(&p, true).unwrap().forbidden, None);
    let r = record(
        &p,
        &refused,
        "WARP",
        Verdict::Refused,
        refused.forbidden.clone(),
        &[],
    );
    assert_eq!(line(&r).split(" (").next(), Some("base: refused"));
    let o = outcome(&p, &refused, &r, Mode::Isolated, true);
    assert_eq!(o.status, Status::Refused);
    assert!(
        o.reason
            .is_some_and(|w| w.starts_with("refused: LARP_AMD_WIDEN=all"))
    );
    assert!(args("viper-probe replay pkg --allow-widen-all").allow_widen_all);
    assert!(!args("viper-probe replay pkg").allow_widen_all);
}

#[test]
fn runs_are_judged_and_recorded() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("judged", &cases[3], fixtures::WAVE_FAITHFUL);
    let v = base(&p, false).unwrap();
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
    assert_eq!(r.settings.as_deref(), Some("as-captured"));
    assert_eq!(r.dxil, viper_capture::hash(&v.dxil));
}

#[test]
fn a_mismatch_counts_the_dwords_it_differs_by_from_an_ok_base() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("differs", &cases[3], fixtures::WAVE_FAITHFUL);
    let expected = bytes(&cases[3].expect);
    assert_eq!(
        hashes(&p, std::slice::from_ref(&expected)),
        p.manifest.outputs,
        "the outputs' bytes hash as the capture's"
    );
    let mut other = expected.clone();
    other[0] ^= 1;
    other[9] ^= 0x80;
    other[10] ^= 0x80;
    let (captured, wrote) = (vec![expected.clone()], vec![other]);
    assert_eq!(differing_dwords(&captured, &wrote), 2);
    assert_eq!(differing_dwords(&captured, &captured), 0);
    assert_eq!(differing_dwords(&[vec![0; 8]], &[vec![0; 14]]), 2);
    let v = base(&p, false).unwrap();
    let judged = |verdict| record(&p, &v, "WARP", verdict, None, &[]);
    let mismatch = judged(Verdict::OutputMismatch);
    assert_eq!(differs(&mismatch, Some(&captured), &wrote), Some(2));
    assert_eq!(differs(&mismatch, None, &wrote), None, "no ok base");
    for other in [Verdict::Ok, Verdict::Nondeterministic, Verdict::Failed] {
        assert_eq!(differs(&judged(other), Some(&captured), &wrote), None);
    }
}

#[test]
fn the_timing_options_are_read() {
    let r = args("viper-probe replay pkg");
    assert_eq!(
        (r.time, r.mode, r.seed, r.smoke, r.clock.as_str()),
        (false, Mode::Isolated, 1, false, "normal")
    );
    let r = args(
        "viper-probe replay pkg --time --mode chained-barrier:4 --seed 9 --smoke --clock dev-stable --records out --card-times c.json",
    );
    assert_eq!(
        (r.time, r.mode, r.seed, r.smoke),
        (
            true,
            Mode::Chained {
                n: 4,
                barrier: true
            },
            9,
            true
        )
    );
    assert_eq!(
        (r.records, r.card_times),
        (Some("out".into()), Some("c.json".into()))
    );
    let refused =
        cli::Cli::try_parse_from(["viper-probe", "replay", "pkg", "--mode", "shader-clock"]);
    assert!(refused.is_err_and(|e| e.to_string().contains("not implemented")));
}

#[test]
fn the_timing_is_a_lab_plan_with_its_seed() {
    let chained = Mode::Chained {
        n: 8,
        barrier: false,
    };
    let spec = timing("0123456789abcdef", chained, 42, false).unwrap();
    assert_eq!(
        (spec.id.as_str(), spec.name.as_str()),
        ("gpu.replay", "replay-0123456789abcdef")
    );
    assert_eq!((spec.rounds.seed, spec.mode), (42, chained));
    let smoke = timing("0123456789abcdef", Mode::Isolated, 42, true).unwrap();
    assert_eq!((smoke.rounds.seed, smoke.rounds.max_rounds), (42, 4));
    assert!(smoke.rounds.max_rounds < spec.rounds.max_rounds);
}

#[test]
fn only_an_ok_verdict_is_timed() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("gate", &cases[4], fixtures::WAVE_FAITHFUL);
    let v = base(&p, false).unwrap();
    let judged = |verdict, reason: Option<&str>| {
        record(&p, &v, "WARP", verdict, reason.map(str::to_owned), &[])
    };
    let ok = outcome(&p, &v, &judged(Verdict::Ok, None), Mode::Isolated, false);
    assert_eq!(ok.status, Status::Ok);
    assert_eq!(
        ok.params.get("program"),
        Some(&Json::Str("vir-eligible".into()))
    );
    assert!(ok.settings.contains_key("dxil"));
    assert_eq!(
        ok.settings.get("settings"),
        Some(&Json::Str("as-captured".into()))
    );
    let mismatch = judged(Verdict::OutputMismatch, Some("resources [1]"));
    let wrong = outcome(&p, &v, &mismatch, Mode::Isolated, false);
    assert_eq!(wrong.status, Status::Refused);
    assert!(
        wrong
            .reason
            .is_some_and(|r| r.starts_with("output-mismatch"))
    );
    let failed = outcome(
        &p,
        &v,
        &judged(Verdict::Failed, Some("removed")),
        Mode::Isolated,
        false,
    );
    assert_eq!(failed.status, Status::Failed);
    let unstable = outcome(
        &p,
        &v,
        &judged(Verdict::Nondeterministic, None),
        Mode::Isolated,
        false,
    );
    assert_eq!(unstable.status, Status::Refused);
}

#[test]
fn a_differing_output_is_timed_when_asked_for_and_marked() {
    assert!(!args("viper-probe replay pkg --time").time_differing);
    assert!(args("viper-probe replay pkg --time --time-differing").time_differing);
    let alone = cli::Cli::try_parse_from(["viper-probe", "replay", "pkg", "--time-differing"]);
    assert!(alone.is_err_and(|e| e.to_string().contains("--time")));
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let p = fixture_package("differing", &cases[4], fixtures::WAVE_FAITHFUL);
    let v = base(&p, false).unwrap();
    let judged = |verdict, dwords| Replayed {
        differing_dwords: dwords,
        ..record(&p, &v, "WARP", verdict, Some("fabricated".to_owned()), &[])
    };
    let mismatch = judged(Verdict::OutputMismatch, Some(5));
    let timed = outcome(&p, &v, &mismatch, Mode::Isolated, true);
    assert_eq!((timed.status, timed.reason), (Status::Ok, None));
    assert_eq!(
        timed.conditions.get("output"),
        Some(&Json::Str("differs".into()))
    );
    assert_eq!(
        timed.conditions.get("differing_dwords"),
        Some(&Json::Num(5.0))
    );
    let unasked = outcome(&p, &v, &mismatch, Mode::Isolated, false);
    assert_eq!(unasked.status, Status::Refused);
    assert!(!unasked.conditions.contains_key("output"));
    let uncounted = judged(Verdict::OutputMismatch, None);
    let without_base = outcome(&p, &v, &uncounted, Mode::Isolated, true);
    assert_eq!(without_base.status, Status::Refused, "no ok base");
    for (verdict, status) in [
        (Verdict::IncompatibleBinding, Status::Refused),
        (Verdict::Nondeterministic, Status::Refused),
        (Verdict::Refused, Status::Refused),
        (Verdict::Failed, Status::Failed),
    ] {
        let o = outcome(&p, &v, &judged(verdict, Some(5)), Mode::Isolated, true);
        assert_eq!(o.status, status, "{verdict}");
        assert!(!o.conditions.contains_key("output"), "{verdict}");
    }
    let ok = outcome(&p, &v, &judged(Verdict::Ok, None), Mode::Isolated, true);
    assert!(!ok.conditions.contains_key("output"));
}

#[test]
fn an_indirect_dispatchs_records_say_so() {
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let mut p = fixture_package("indirect", &cases[4], fixtures::WAVE_FAITHFUL);
    let v = base(&p, false).unwrap();
    let r = record(&p, &v, "WARP", Verdict::Ok, None, &[]);
    let direct = outcome(&p, &v, &r, Mode::Isolated, false);
    assert!(!direct.conditions.contains_key("call"));
    p.manifest
        .capture
        .insert("indirect".to_owned(), "true".to_owned());
    assert!(p.manifest.indirect());
    let indirect = outcome(&p, &v, &r, Mode::Isolated, false);
    assert_eq!(
        indirect.conditions.get("call"),
        Some(&Json::Str("indirect".into()))
    );
    assert_eq!(
        indirect.params.get("dispatch"),
        direct.params.get("dispatch"),
        "replayed with the groups its record held"
    );
}

#[test]
fn the_replay_is_set_beside_the_games_time() {
    let doc = serde_json::json!({ "all": { "programs": {
        "0123456789abcdef.compute": { "median": 0.25, "mean": 0.3 },
        "0123456789abcdef.compute (compute queue)": { "median": 0.05 },
        "fedcba9876543210.compute": { "median": 1.0 },
    } } });
    assert_eq!(card_time(&doc, "0123456789abcdef"), Some(0.3));
    assert_eq!(card_time(&doc, "1111111111111111"), None);
    let c = calibration(0.3, 4.0, 150_000.0);
    assert_eq!(
        c[2],
        ("calibration.game_ns_per_dispatch".to_owned(), 75_000.0)
    );
    assert_eq!(c[3], ("calibration.ratio".to_owned(), 2.0));
    let cases = text::cases(fixtures::CASES).expect("the cases");
    let mut p = fixture_package("calibration", &cases[5], fixtures::WAVE_FAITHFUL);
    assert_eq!(p.manifest.calls_in_frame(), None);
    p.manifest
        .capture
        .insert("dispatches_in_frame".to_owned(), "12".to_owned());
    assert_eq!(p.manifest.calls_in_frame(), Some(12.0));
}
