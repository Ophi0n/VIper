//! The loop over fabricated inputs: a catalogue, verdicts, a registry, a register and a
//! journal made here, and actions that only sleep. No z3, no cargo, no title's data.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use super::engine::{Caps, Engine};
use super::execute::{Ctx, Ran};
use super::facts::{self, Facts, Form, Problem, Question, Verdict};
use super::find;
use super::inputs;
use super::item::{Action, Item, Kind, dedup};
use super::journal::{self, Event, Journal, Outcome, Status};
use super::schedule::{self, Group, Learned, Room};
use super::session::{self, Settings};

fn scratch(test: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("viper-lab-research-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn base() -> BTreeMap<String, String> {
    let groups = [
        "translator",
        "vir",
        "fuzzer",
        "synth",
        "registry",
        "verdicts",
        "register",
        "lab",
        "usage",
        "tools",
        "hardware",
    ];
    groups
        .iter()
        .map(|g| ((*g).to_owned(), format!("{g}-1")))
        .collect()
}

fn form(id: &str, levels: &[&str], smt: Option<&str>, table: bool, share: f64) -> Form {
    Form {
        id: id.to_owned(),
        levels: levels.iter().map(|l| (*l).to_owned()).collect(),
        smt: smt.map(str::to_owned),
        table,
        share,
        cost_share: None,
    }
}

fn verdict(opcode: &str, enc: &str, v: &str, class: Option<&str>) -> Verdict {
    Verdict {
        opcode: opcode.to_owned(),
        form: enc.to_owned(),
        verdict: v.to_owned(),
        class: class.map(str::to_owned),
        variant: false,
    }
}

fn problem(id: &str, family: &str, opcode: &str) -> Problem {
    Problem {
        id: id.to_owned(),
        family: family.to_owned(),
        opcode: Some(opcode.to_owned()),
    }
}

/// Two refuted forms a problem states, a refutation that is a question of the spec, a used
/// form without a spec, a form with a spec and no verdict, and an open question.
fn fabricated() -> Facts {
    const REFUTED: &str = "refute_par_contre_exemple";
    Facts {
        forms: vec![
            form(
                "v_mul_legacy_f32/VOP2",
                &[REFUTED],
                Some("refuted"),
                true,
                0.10,
            ),
            form("v_bfe_u32/VOP3", &[REFUTED], Some("refuted"), true, 0.001),
            form("v_frob_f32/VOP1", &[REFUTED], Some("refuted"), true, 0.05),
            form(
                "s_mystery_b32/SOP1",
                &["implemente_non_verifie"],
                None,
                false,
                0.02,
            ),
            form("v_known_f32/VOP1", &["verifie_par_tests"], None, true, 0.03),
            form(
                "v_unused_f32/VOP1",
                &["implemente_non_verifie"],
                None,
                false,
                0.0,
            ),
        ],
        verdicts: vec![
            verdict(
                "v_mul_legacy_f32",
                "VOP2",
                "refuted",
                Some("translator suspect X9: rounds twice"),
            ),
            verdict("v_bfe_u32", "VOP3", "refuted", None),
            verdict(
                "v_frob_f32",
                "VOP1",
                "refuted",
                Some("spec question F9: the text says 1.0 (probe P7)"),
            ),
        ],
        problems: vec![
            problem("legacy-mul/kept", "legacy-mul", "v_mul_legacy_f32"),
            problem("int/bfe-u32", "int", "v_bfe_u32"),
        ],
        register: vec![Question {
            id: "nan-priorite".to_owned(),
            question: "which NaN?".to_owned(),
            open: true,
            way: "HIP".to_owned(),
            protocol: "v_add_f32 of two NaNs".to_owned(),
            device: "RX 6700 XT".to_owned(),
            tags: vec!["N7".to_owned()],
        }],
        levers: vec![
            "LARP_FMA_FORM=exact".to_owned(),
            "LARP_HALF_ROUND=add".to_owned(),
        ],
        ..Facts::default()
    }
}

fn of(items: &[Item], kind: Kind) -> Vec<&Item> {
    items.iter().filter(|i| i.kind == kind).collect()
}

#[test]
fn the_finder_types_its_items_and_never_guesses_a_spec() {
    let items = find::find(&fabricated(), find::SPEC_FIRST);
    let synth: Vec<&str> = of(&items, Kind::SynthExact)
        .iter()
        .map(|i| i.subject.as_str())
        .collect();
    assert_eq!(synth, ["v_bfe_u32", "v_mul_legacy_f32"]);
    let question: Vec<&str> = of(&items, Kind::NeedsQuestion)
        .iter()
        .map(|i| i.subject.as_str())
        .collect();
    assert_eq!(
        question,
        ["F9"],
        "a spec question goes to the register, the probe's name aside"
    );
    assert!(
        items
            .iter()
            .all(|i| !i.subject.contains("v_frob_f32") || i.kind != Kind::SynthExact)
    );
    let spec: Vec<&str> = of(&items, Kind::NeedsSpec)
        .iter()
        .map(|i| i.subject.as_str())
        .collect();
    assert_eq!(
        spec,
        ["s_mystery_b32/SOP1"],
        "a used form with no spec is a person's, an unused one nobody's"
    );
    let extend: Vec<&str> = of(&items, Kind::TvExtend)
        .iter()
        .map(|i| i.subject.as_str())
        .collect();
    assert_eq!(extend, ["v_known_f32/VOP1"]);
    assert_eq!(of(&items, Kind::Probe).len(), 1);
    assert_eq!(of(&items, Kind::FuzzGate).len(), 2);
    assert_eq!(of(&items, Kind::FuzzExplore).len(), 1);
    assert!(
        of(&items, Kind::Probe)[0]
            .why
            .iter()
            .any(|w| w.contains("HIP"))
    );
}

#[test]
fn a_heavier_and_cheaper_item_ranks_first() {
    let items: Vec<Item> = find::find(&fabricated(), find::SPEC_FIRST)
        .into_iter()
        .filter(|i| i.kind == Kind::SynthExact)
        .map(|i| i.keyed(&base()))
        .collect();
    let groups = schedule::groups(&items, &[]);
    let l = Learned::default();
    let room = Room {
        seconds: 1e6,
        calls: 1e6,
        free: super::item::Needs { z3: 4, heavy: 1 },
        z3_cap: 4,
        built: true,
    };
    let first = schedule::pick(&l, &groups, &room).unwrap();
    assert_eq!(groups[first].items[0].subject, "v_mul_legacy_f32");
    let costly = Group {
        action: Action::Synth {
            problems: vec!["a".into(), "b".into(), "c".into(), "d".into()],
            per_problem_s: 120,
            smt_ms: 10_000,
        },
        ..groups[first].clone()
    };
    let (cheap, dear) = (
        schedule::score(&l, &groups[first]),
        schedule::score(&l, &costly),
    );
    assert_eq!(cheap.value, dear.value);
    assert!(dear.rate < cheap.rate / 3.0, "{} {}", dear.rate, cheap.rate);
}

fn outcome(item: &Item, status: Status, paid: bool, seconds: f64) -> Outcome {
    Outcome {
        session: "s".into(),
        item: item.id.clone(),
        key: item.key.clone(),
        kind: item.kind,
        family: item.family.clone(),
        subject: item.subject.clone(),
        inputs: item.inputs.clone(),
        status,
        paid,
        seconds,
        units: item.action.units(),
        solver_calls: 10,
        found: Vec::new(),
        artefacts: Vec::new(),
        note: String::new(),
        at: journal::now(),
    }
}

fn synth_item(family: &str, subject: &str, weight: f64) -> Item {
    Item::new(
        Kind::SynthExact,
        family,
        subject,
        weight,
        Action::Synth {
            problems: vec![subject.to_owned()],
            per_problem_s: 120,
            smt_ms: 10_000,
        },
    )
    .keyed(&base())
}

#[test]
fn the_priors_move_with_the_outcomes() {
    let int = synth_item("int", "int/a", 0.1);
    let fma = synth_item("fma", "fma/a", 0.1);
    let fresh = Learned::default();
    assert!((fresh.p_kind(Kind::SynthExact) - 0.3).abs() < 1e-12);
    let failures: Vec<Outcome> = (0..4)
        .map(|_| outcome(&int, Status::Done, false, 10.0))
        .collect();
    let l = Learned::from(&failures);
    assert!(
        (l.p_kind(Kind::SynthExact) - 0.1).abs() < 1e-12,
        "(2 × 0.3 + 0) / (2 + 4)"
    );
    assert!(
        l.p(Kind::SynthExact, "int") < l.p(Kind::SynthExact, "fma"),
        "the family that failed is below its kind"
    );
    assert!(
        (l.p(Kind::SynthExact, "fma") - 0.1).abs() < 1e-12,
        "an untried family takes its kind's mean"
    );
    assert!(
        (l.seconds(Kind::SynthExact) - 32.0).abs() < 1e-9,
        "(120 + 4 × 10) / (1 + 4)"
    );
    assert!(l.bonus(Kind::SynthExact) < Learned::default().bonus(Kind::SynthExact) + 1.0);
    let mut paid = Learned::from(&failures);
    for _ in 0..6 {
        paid.add(&outcome(&fma, Status::Done, true, 10.0));
    }
    assert!(paid.p_kind(Kind::SynthExact) > fresh.p_kind(Kind::SynthExact));
    assert!(paid.p(Kind::SynthExact, "fma") > paid.p(Kind::SynthExact, "int"));
    let mut errors = Learned::default();
    errors.add(&outcome(&int, Status::Error, false, 10.0));
    errors.add(&outcome(&int, Status::Planned, false, 0.0));
    assert_eq!(errors.total, 0, "an error or a plan teaches nothing");
}

#[test]
fn what_failed_falls_behind_what_paid() {
    let kept = Item::new(
        Kind::FuzzGate,
        "A",
        "A=1",
        0.1,
        Action::Fake {
            name: "a".into(),
            ms: 0,
            exit: 0,
        },
    )
    .keyed(&base());
    let other = Item::new(
        Kind::FuzzExplore,
        "B",
        "B=1",
        0.1,
        Action::Fake {
            name: "b".into(),
            ms: 0,
            exit: 0,
        },
    )
    .keyed(&base());
    let groups = schedule::groups(&[kept.clone(), other.clone()], &[]);
    let room = Room {
        seconds: 1e6,
        calls: 1e6,
        free: super::item::Needs { z3: 4, heavy: 1 },
        z3_cap: 4,
        built: true,
    };
    let mut l = Learned::default();
    l.add(&outcome(&other, Status::Done, false, 15.0));
    let pick = |l: &Learned| groups[schedule::pick(l, &groups, &room).unwrap()].items[0].kind;
    assert_eq!(
        pick(&l),
        Kind::FuzzGate,
        "the warm-up tries the kind never tried"
    );
    for _ in 0..8 {
        l.add(&outcome(&kept, Status::Done, false, 15.0));
        l.add(&outcome(&other, Status::Done, true, 15.0));
    }
    assert_eq!(pick(&l), Kind::FuzzExplore, "then the kind that pays");
}

#[test]
fn a_result_stands_only_under_its_inputs() {
    let dir = scratch("invalidation");
    let mut j = Journal::open(&dir).unwrap();
    let item = Item::new(Kind::TvRecheck, "tv", "every-form", 0.5, Action::TvSweep).keyed(&base());
    j.append(Event::Outcome(outcome(&item, Status::Done, true, 100.0)))
        .unwrap();
    let same = Item::new(Kind::TvRecheck, "tv", "every-form", 0.5, Action::TvSweep).keyed(&base());
    assert!(j.settled(&same.key).is_some());
    let mut unrelated = base();
    unrelated.insert("synth".into(), "synth-2".into());
    let kept =
        Item::new(Kind::TvRecheck, "tv", "every-form", 0.5, Action::TvSweep).keyed(&unrelated);
    assert_eq!(
        kept.key, item.key,
        "the synthesis engine is not an input of the validation"
    );
    let mut changed = base();
    changed.insert("translator".into(), "translator-2".into());
    let now = Item::new(Kind::TvRecheck, "tv", "every-form", 0.5, Action::TvSweep).keyed(&changed);
    assert!(
        j.settled(&now.key).is_none(),
        "never reused across a change"
    );
    let gone = journal::invalidated(&j, std::slice::from_ref(&now));
    assert_eq!(gone.len(), 1);
    assert_eq!(gone[0].changed, ["translator"]);
    let reopened = Journal::open(&dir).unwrap();
    assert!(
        reopened.settled(&item.key).is_some(),
        "the journal is read back"
    );
}

#[test]
fn a_file_changed_changes_its_group_alone() {
    let root = scratch("digests");
    std::fs::create_dir_all(root.join("crates/larp-shader/src")).unwrap();
    std::fs::write(root.join("crates/larp-shader/src/lib.rs"), "fn a() {}").unwrap();
    let before = inputs::gather(&root, None, "card");
    std::fs::write(root.join("crates/larp-shader/src/lib.rs"), "fn b() {}").unwrap();
    let after = inputs::gather(&root, None, "card");
    assert_eq!(
        inputs::changed(&before.digests, &after.digests),
        ["translator"]
    );
    let other_card = inputs::gather(&root, None, "another card");
    assert_eq!(
        inputs::changed(&after.digests, &other_card.digests),
        ["hardware"]
    );
}

#[test]
fn equal_items_are_one_item_and_one_execution() {
    let a = Item::new(Kind::TvExtend, "VOP1", "v_a/VOP1", 0.01, Action::TvSweep)
        .because("from the catalogue");
    let b = Item::new(Kind::TvExtend, "VOP1", "v_a/VOP1", 0.03, Action::TvSweep)
        .because("from the verdicts");
    let merged = dedup(vec![a, b]);
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].weight, 0.03);
    assert_eq!(merged[0].why.len(), 2);
    let items: Vec<Item> = ["v_a/VOP1", "v_b/VOP1", "v_c/VOP2"]
        .iter()
        .map(|s| Item::new(Kind::TvExtend, "VOP1", s, 0.01, Action::TvSweep).keyed(&base()))
        .chain([
            Item::new(Kind::TvRecheck, "tv", "every-form", 0.5, Action::TvSweep).keyed(&base()),
        ])
        .collect();
    let groups = schedule::groups(&items, &[]);
    assert_eq!(groups.len(), 1);
    let calls = AtomicUsize::new(0);
    let runner = |_: &Action, _: Duration, _: u64| {
        calls.fetch_add(1, Ordering::SeqCst);
        let mut ran = Ran::new(Status::Done, 1.0, "");
        ran.tokens.insert("verdict:v_b/VOP1".into());
        ran
    };
    let dir = scratch("dedup");
    let mut j = Journal::open(&dir).unwrap();
    let mut e = engine(&mut j, &runner, 1e4, 1e6, 1);
    e.built = Some(true);
    e.run(groups).unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let paid: Vec<(String, bool)> = j.outcomes().map(|o| (o.subject.clone(), o.paid)).collect();
    assert_eq!(paid.len(), 4);
    assert!(paid.contains(&("v_b/VOP1".into(), true)));
    assert!(paid.contains(&("v_a/VOP1".into(), false)));
    assert!(paid.contains(&("every-form".into(), true)));
}

fn engine<'a>(
    j: &'a mut Journal,
    runner: super::engine::Runner<'a>,
    seconds: f64,
    calls: f64,
    jobs: usize,
) -> Engine<'a> {
    Engine {
        runner,
        journal: j,
        learned: Learned::default(),
        session: "test".into(),
        deadline: Instant::now() + Duration::from_secs_f64(seconds),
        calls,
        caps: Caps {
            z3: 4,
            heavy: 1,
            jobs,
        },
        built: None,
        build: None,
        done: Vec::new(),
    }
}

fn fake(kind: Kind, name: &str, ms: u64) -> Item {
    Item::new(
        kind,
        "fake",
        name,
        0.1,
        Action::Fake {
            name: name.into(),
            ms,
            exit: 0,
        },
    )
    .keyed(&base())
}

/// A runner that sleeps as its fake action says and counts how many run at once.
struct Counting {
    now: AtomicUsize,
    most: AtomicUsize,
    order: Mutex<Vec<String>>,
}

impl Counting {
    fn new() -> Counting {
        Counting {
            now: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
            order: Mutex::new(Vec::new()),
        }
    }

    fn run(&self, action: &Action, calls: u64) -> Ran {
        let Action::Fake { name, ms, .. } = action else {
            panic!("not fake")
        };
        self.order.lock().unwrap().push(name.clone());
        let n = self.now.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(n, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(*ms));
        self.now.fetch_sub(1, Ordering::SeqCst);
        let mut ran = Ran::new(Status::Done, *ms as f64 / 1000.0, "");
        ran.calls = calls;
        ran
    }
}

#[test]
fn an_interrupted_item_runs_first_and_is_closed() {
    let dir = scratch("resume");
    let late = fake(Kind::FuzzExplore, "late", 0);
    let best = Item {
        weight: 0.9,
        ..fake(Kind::FuzzExplore, "best", 0)
    };
    {
        let mut j = Journal::open(&dir).unwrap();
        j.append(Event::Start {
            session: "stopped".into(),
            item: late.id.clone(),
            key: late.key.clone(),
            at: journal::now(),
        })
        .unwrap();
    }
    let mut j = Journal::open(&dir).unwrap();
    let interrupted: Vec<String> = j.interrupted().into_iter().collect();
    assert_eq!(interrupted, std::slice::from_ref(&late.id));
    let counting = Counting::new();
    let runner = |a: &Action, _: Duration, c: u64| counting.run(a, c);
    let groups = schedule::groups(&[best, late], &interrupted);
    let mut e = engine(&mut j, &runner, 1e4, 1e6, 1);
    e.run(groups).unwrap();
    assert_eq!(*counting.order.lock().unwrap(), ["late", "best"]);
    assert!(Journal::open(&dir).unwrap().interrupted().is_empty());
}

#[test]
fn the_caps_hold_four_z3_and_one_heavy_process() {
    let dir = scratch("caps");
    let mut j = Journal::open(&dir).unwrap();
    let counting = Counting::new();
    let runner = |a: &Action, _: Duration, c: u64| counting.run(a, c);
    let items: Vec<Item> = (0..7)
        .map(|n| fake(Kind::FuzzExplore, &format!("z3-{n}"), 150))
        .collect();
    let mut e = engine(&mut j, &runner, 1e4, 1e6, 8);
    let left = e.run(schedule::groups(&items, &[])).unwrap();
    assert!(left.is_empty());
    assert_eq!(counting.most.load(Ordering::SeqCst), 4);
    let heavy = Counting::new();
    let runner = |a: &Action, _: Duration, c: u64| heavy.run(a, c);
    let items: Vec<Item> = (0..3)
        .map(|n| fake(Kind::FuzzExplore, &format!("heavy-{n}"), 100))
        .collect();
    let mut e = engine(&mut j, &runner, 1e4, 1e6, 8);
    e.run(schedule::groups(&items, &[])).unwrap();
    assert_eq!(heavy.most.load(Ordering::SeqCst), 1);
}

#[test]
fn the_budget_bounds_time_and_solver_calls() {
    let dir = scratch("budget");
    let mut j = Journal::open(&dir).unwrap();
    let counting = Counting::new();
    let within = |a: &Action, t: Duration, c: u64| {
        assert!(t <= Duration::from_secs(100), "never past the budget's end");
        counting.run(a, c)
    };
    let item = fake(Kind::FuzzExplore, "slow", 0);
    let mut e = engine(&mut j, &within, 10.0, 1e6, 1);
    let left = e
        .run(schedule::groups(std::slice::from_ref(&item), &[]))
        .unwrap();
    assert_eq!(left.len(), 1, "15 s expected do not fit in 10");
    let mut e = engine(&mut j, &within, 100.0, 1e6, 1);
    assert!(e.run(schedule::groups(&[item], &[])).unwrap().is_empty());
    let spent = |a: &Action, _: Duration, _: u64| counting.run(a, 50);
    let calls: Vec<Item> = (0..3)
        .map(|n| fake(Kind::SynthDecide, &format!("calls-{n}"), 0))
        .collect();
    let mut e = engine(&mut j, &spent, 1e4, 130.0, 1);
    let left = e.run(schedule::groups(&calls, &[])).unwrap();
    assert_eq!(
        left.len(),
        1,
        "60 calls expected each: after two that spent 50, 30 are left"
    );
    assert_eq!(e.calls, 30.0);
}

#[cfg(unix)]
#[test]
fn a_process_past_its_time_is_killed_with_its_children() {
    use super::execute::{Job, run_job, status_of};
    let dir = scratch("timeout");
    let ctx = Ctx {
        root: dir.clone(),
        work: dir.clone(),
        session: "t".into(),
        exe: PathBuf::from("sh"),
        z3_cap: 4,
        install: false,
        usage: None,
        cost: None,
    };
    let sh = |script: &str| Job {
        program: PathBuf::from("sh"),
        args: vec!["-c".into(), script.into()],
        env: Vec::new(),
    };
    let start = Instant::now();
    let exit = run_job(
        &ctx,
        &sh("sleep 30 & echo $! > child; wait"),
        Duration::from_secs(1),
        &dir.join("a.log"),
    )
    .unwrap();
    assert!(exit.timed_out && start.elapsed() < Duration::from_secs(10));
    assert_eq!(status_of(&exit), Status::Timeout);
    let child = std::fs::read_to_string(dir.join("child")).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let alive = std::process::Command::new("kill")
        .args(["-0", child.trim()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(!alive.success(), "the child is gone");
    let crashed = run_job(
        &ctx,
        &sh("kill -9 $$"),
        Duration::from_secs(10),
        &dir.join("b.log"),
    )
    .unwrap();
    assert_eq!(status_of(&crashed), Status::Crashed);
    let failed = run_job(
        &ctx,
        &sh("echo 'thread panicked at x'; exit 101"),
        Duration::from_secs(10),
        &dir.join("c.log"),
    )
    .unwrap();
    assert_eq!(status_of(&failed), Status::Failed);
    let error = run_job(
        &ctx,
        &sh("exit 3"),
        Duration::from_secs(10),
        &dir.join("d.log"),
    )
    .unwrap();
    assert_eq!(status_of(&error), Status::Error);
}

#[test]
fn the_register_and_the_fuzzer_are_read_as_their_files_write_them() {
    let dir = scratch("register");
    std::fs::write(
        dir.join("q.toml"),
        "id = \"minmax\"\nquestion = \"src0 ou src1 ?\"\netat = \"ouverte\"\nindependance = \"La sonde N2 (R1)\"\n\n[test_materiel]\nappareil = \"RX\"\nvoie = \"D3D12\"\nprotocole = \"min(a, b)\"\n",
    )
    .unwrap();
    std::fs::write(dir.join("racines.toml"), "[[racine]]\nid = \"R1\"\n").unwrap();
    let q = facts::register(&dir).unwrap();
    assert_eq!(q.len(), 1);
    assert!(q[0].open);
    assert_eq!(
        (q[0].way.as_str(), q[0].protocol.as_str()),
        ("D3D12", "min(a, b)")
    );
    assert_eq!(q[0].tags, ["N2"]);
    let fuzz = "const TWO_NANS: &str = \"the minimum of two NaNs (N2)\";\nconst ZEROS: &str = \"which zero (the host's)\";\nconst SEVERAL: &str = \"at once (O1, F3)\";\n";
    let areas = facts::areas(fuzz);
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].tag, "N2");
    let props = facts::properties(
        "Property { name: \"H1: a\", form: form(\"v_cvt_f32_f16\", x), verdict: \"proved\" },\nProperty {\n name: \"H2: b\",\n form: form(\"v_fma_mix_f32\", y),\n verdict: \"refuted\",\n}",
    );
    assert_eq!(
        props.iter().map(|p| p.opcode.as_str()).collect::<Vec<_>>(),
        ["v_cvt_f32_f16", "v_fma_mix_f32"]
    );
    assert_eq!(
        facts::problem_opcode("v_bfe_u32 with run-time offset", "int").as_deref(),
        Some("v_bfe_u32")
    );
    assert_eq!(
        facts::problem_opcode("v_mul_legacy_f32, console kept", "legacy-mul").as_deref(),
        Some("v_mul_legacy_f32")
    );
    assert_eq!(
        facts::problem_opcode("v_mul_u32_u24 v1, 12, v0; v_add", "sequence"),
        None
    );
}

fn write(root: &Path, path: &str, text: &str) {
    let p = root.join(path);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

/// A repository of fabricated files: a catalogue, verdicts, a registry and a register.
fn repository(test: &str) -> PathBuf {
    let root = scratch(test);
    write(
        &root,
        "work/catalogue/catalogue.json",
        r#"{"forms": [
{"id": "v_mul_legacy_f32/VOP2", "levels": [{"level": "refute_par_contre_exemple"}], "layers": {"smt": {"verdict": "refuted"}, "vir_table": {"line": 1}}, "usage": {"count": 10, "share_pct": 12.0}},
{"id": "v_known_f32/VOP1", "levels": [{"level": "verifie_par_tests"}], "layers": {"smt": {"verdict": null}, "vir_table": {"line": 2}}, "usage": {"count": 5, "share_pct": 3.0}},
{"id": "s_mystery_b32/SOP1", "levels": [{"level": "implemente_non_verifie"}], "layers": {"smt": {"verdict": null}, "vir_table": null}, "usage": {"count": 2, "share_pct": 1.0}}
]}"#,
    );
    write(
        &root,
        "docs/viper/nuit/tv/verdicts.json",
        r#"{"schema": "viper.tv/1", "verdicts": [{"opcode": "v_mul_legacy_f32", "form": "VOP2", "verdict": "refuted", "class": "translator suspect X9", "runs": [{}]}]}"#,
    );
    write(&root, "docs/viper/nuit/synth/rules.jsonl", "");
    write(&root, "docs/viper/nuit/synth/selection.txt", "");
    write(
        &root,
        "docs/viper/nuit/desaccords/q.toml",
        "id = \"q\"\nquestion = \"?\"\netat = \"ouverte\"\n[test_materiel]\nvoie = \"D3D12\"\nprotocole = \"p\"\n",
    );
    root
}

fn settings(root: &Path) -> Settings {
    Settings {
        root: root.to_owned(),
        state: root.join("state"),
        work: root.join("work"),
        minutes: 1000.0,
        solver_calls: 1_000_000,
        z3: 4,
        jobs: 2,
        install: false,
        usage: None,
        cost: None,
        autolab: None,
        hardware: "card".into(),
        dry_run: false,
    }
}

fn ctx(s: &Settings, session: &str) -> Ctx {
    Ctx {
        root: s.root.clone(),
        work: s.work.clone(),
        session: session.into(),
        exe: PathBuf::from("viper-lab"),
        z3_cap: 4,
        install: false,
        usage: None,
        cost: None,
    }
}

#[test]
fn a_session_reuses_what_stands_and_runs_again_what_changed() {
    let root = repository("session");
    let s = settings(&root);
    let ran: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let runner = |a: &Action, _: Duration, _: u64| {
        let name = serde_json::to_value(a).unwrap()["action"]
            .as_str()
            .unwrap()
            .to_owned();
        ran.lock().unwrap().push(name);
        let mut r = Ran::new(Status::Done, 2.0, "");
        r.tokens.insert("gate".into());
        r
    };
    let first = session::run(
        &s,
        &inputs::gather(&root, None, "card"),
        &ctx(&s, "one"),
        &runner,
    )
    .unwrap();
    let once: Vec<String> = std::mem::take(&mut *ran.lock().unwrap());
    for action in ["catalogue", "build", "tv-sweep", "rule-proofs", "fuzz"] {
        assert!(once.iter().any(|a| a == action), "{action} in {once:?}");
    }
    assert!(first.dir.join("report.md").exists() && first.dir.join("report.json").exists());
    assert!(first.dir.join("codex/codex.md").exists());
    assert!(!first.report.plans.is_empty());
    let human = &first.report.human;
    assert!(human.contains_key("needs-spec") && human.contains_key("needs-problem"));

    let second = session::run(
        &s,
        &inputs::gather(&root, None, "card"),
        &ctx(&s, "two"),
        &runner,
    )
    .unwrap();
    let twice: Vec<String> = std::mem::take(&mut *ran.lock().unwrap());
    assert!(
        !twice.iter().any(|a| a == "tv-sweep" || a == "rule-proofs"),
        "{twice:?}"
    );
    assert_eq!(second.report.previous.as_deref(), Some("one"));
    assert!(second.report.invalidated.is_empty());
    assert!(second.report.reused.contains_key("tv-recheck"));

    write(
        &root,
        "docs/viper/nuit/synth/rules.jsonl",
        "{\"id\": \"r-1\"}\n",
    );
    let third = session::run(
        &s,
        &inputs::gather(&root, None, "card"),
        &ctx(&s, "three"),
        &runner,
    )
    .unwrap();
    let thrice: Vec<String> = std::mem::take(&mut *ran.lock().unwrap());
    assert!(
        thrice.iter().any(|a| a == "rule-proofs"),
        "the registry changed: {thrice:?}"
    );
    assert!(
        !thrice.iter().any(|a| a == "tv-sweep"),
        "the sweep does not read the registry: {thrice:?}"
    );
    assert_eq!(third.report.changed_since_previous, ["registry"]);
    assert!(
        third
            .report
            .invalidated
            .iter()
            .any(|i| i.item == "rules-recheck:exported" && i.changed == ["registry"])
    );

    let j = Journal::open(&s.state).unwrap();
    let in_session = |session: &str, f: &dyn Fn(&Outcome) -> bool| {
        j.outcomes()
            .filter(|o| o.session == session && f(o))
            .count()
    };
    let single_gate = |o: &Outcome| o.kind == Kind::FuzzGate && !o.subject.contains(',');
    assert!(in_session("one", &single_gate) > 0);
    assert_eq!(
        in_session("two", &single_gate),
        0,
        "an accepted gate stands"
    );
    let pair = |o: &Outcome| o.kind == Kind::FuzzGate && o.subject.contains(',');
    assert!(
        in_session("one", &pair) > 0,
        "pairs of accepted gates follow in a later round"
    );
    assert_eq!(in_session("two", &pair), 0, "and stand too");
    let explored = in_session("one", &|o| o.kind == Kind::FuzzExplore);
    assert!(explored > 1, "each round fuzzes new seeds: {explored}");
    let planned = |item: &str| {
        j.outcomes()
            .filter(|o| o.status == Status::Planned && o.item == item)
            .count()
    };
    assert_eq!(
        planned("probe:q"),
        1,
        "handed to Codex once while its inputs stand"
    );
    assert_eq!(
        planned("measure:LARP_SYNTH_RULES=bfe"),
        2,
        "again after the registry changed"
    );
    assert!(j.interrupted().is_empty());
    let ends = j
        .events
        .iter()
        .filter(|e| matches!(e, Event::End { .. }))
        .count();
    assert_eq!(ends, 3);
}

#[test]
fn a_campaign_summary_gives_its_seeds_by_kind_or_as_a_list() {
    let seeds = super::execute::seeds_of;
    let by_kind =
        serde_json::json!({"stores": ["0x300000004", "0x300000005"], "undefined": ["0x30000000a"]});
    assert_eq!(
        seeds(&by_kind),
        ["0x300000004", "0x300000005", "0x30000000a"]
    );
    assert_eq!(seeds(&serde_json::json!(["0x300000004"])), ["0x300000004"]);
    assert!(seeds(&serde_json::json!({})).is_empty());
}
