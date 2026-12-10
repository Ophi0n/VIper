//! The executor: an action becomes a process of the laboratory's own tools (this
//! `viper-lab`, or `cargo test` of larp-shader's ignored campaigns), with its output in a
//! log, a timeout after which the process and every process under it are killed, and its
//! result read back from the files the tool writes. A crash is the action's alone. Verified
//! artefacts go where the tools keep them only with `install`: new registry records, a
//! verdicts file whose verdicts changed, counterexample programs that are new; never a
//! default of the translator.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::facts;
use super::item::{Action, Item, Kind};
use super::journal::Status;

pub struct Ctx {
    pub root: PathBuf,
    /// Where actions write: logs, campaign folders, the catalogue.
    pub work: PathBuf,
    pub session: String,
    pub exe: PathBuf,
    pub z3_cap: usize,
    pub install: bool,
    pub usage: Option<PathBuf>,
    pub cost: Option<PathBuf>,
}

impl Ctx {
    pub fn registry(&self) -> PathBuf {
        self.root.join("docs/viper/nuit/synth/rules.jsonl")
    }

    pub fn verdicts(&self) -> PathBuf {
        self.root.join("docs/viper/nuit/tv/verdicts.json")
    }

    pub fn catalogue(&self) -> PathBuf {
        self.work.join("catalogue/catalogue.json")
    }

    fn session_dir(&self) -> PathBuf {
        self.work.join("sessions").join(&self.session)
    }

    fn synth_dir(&self, action: &Action) -> PathBuf {
        let text = serde_json::to_string(action).unwrap_or_default();
        self.work
            .join("synth")
            .join(&blake3::hash(text.as_bytes()).to_hex()[..12])
    }

    fn summary(&self, action: &Action) -> PathBuf {
        let text = serde_json::to_string(action).unwrap_or_default();
        let name = format!("{}.json", &blake3::hash(text.as_bytes()).to_hex()[..12]);
        self.session_dir().join("fuzz").join(name)
    }
}

/// What an action gave.
#[derive(Debug, Clone)]
pub struct Ran {
    pub status: Status,
    pub seconds: f64,
    pub calls: u64,
    /// What paid: `rule:<problem>`, `decided:<problem>`, `verdict:<form>`, `gate`, `finding`.
    pub tokens: BTreeSet<String>,
    pub found: Vec<String>,
    pub artefacts: Vec<String>,
    pub note: String,
}

impl Ran {
    pub fn new(status: Status, seconds: f64, note: impl Into<String>) -> Ran {
        Ran {
            status,
            seconds,
            calls: 0,
            tokens: BTreeSet::new(),
            found: Vec::new(),
            artefacts: Vec::new(),
            note: note.into(),
        }
    }
}

/// Whether an item found what its kind looks for.
pub fn paid(item: &Item, ran: &Ran) -> bool {
    if !matches!(ran.status, Status::Done | Status::Failed) {
        return false;
    }
    let has = |t: &str| ran.tokens.contains(t);
    let any = |prefix: &str| ran.tokens.iter().any(|t| t.starts_with(prefix));
    match item.kind {
        Kind::SynthExact | Kind::SynthCheaper => any("rule:"),
        Kind::SynthDecide => any("decided:"),
        Kind::TvExtend => has(&format!("verdict:{}", item.subject)),
        Kind::FuzzGate => has("gate") || has("finding"),
        Kind::FuzzExplore => has("finding"),
        _ => true,
    }
}

pub(super) struct Job {
    pub(super) program: PathBuf,
    pub(super) args: Vec<String>,
    pub(super) env: Vec<(String, String)>,
}

fn cargo_test(filter: &str, ignored: bool, env: Vec<(String, String)>) -> Job {
    let mut args: Vec<String> = [
        "test",
        "-p",
        "larp-shader",
        "--release",
        "--lib",
        filter,
        "--",
        "--nocapture",
    ]
    .map(str::to_owned)
    .to_vec();
    if ignored {
        args.push("--ignored".to_owned());
    }
    Job {
        program: PathBuf::from("cargo"),
        args,
        env,
    }
}

fn env(pairs: &[(&str, String)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn job(ctx: &Ctx, action: &Action, timeout: Duration) -> Option<Job> {
    let own = |args: Vec<String>| Job {
        program: ctx.exe.clone(),
        args,
        env: Vec::new(),
    };
    let path = |p: &Path| p.display().to_string();
    let threads = ctx.z3_cap.to_string();
    Some(match action {
        Action::Catalogue => {
            let mut args = vec![
                "verify".to_owned(),
                "catalog".to_owned(),
                "--out".to_owned(),
                path(&ctx.work.join("catalogue")),
                "--tv".to_owned(),
                path(&ctx.verdicts()),
            ];
            if let Some(u) = &ctx.usage {
                args.extend(["--usage".to_owned(), path(u)]);
            }
            if let Some(c) = &ctx.cost {
                args.extend(["--cost".to_owned(), path(c)]);
            }
            own(args)
        }
        Action::Build => Job {
            program: PathBuf::from("cargo"),
            args: [
                "test",
                "-p",
                "larp-shader",
                "--release",
                "--lib",
                "--no-run",
            ]
            .map(str::to_owned)
            .to_vec(),
            env: Vec::new(),
        },
        Action::Synth {
            problems,
            per_problem_s,
            smt_ms,
        } => {
            let budget = timeout.as_secs().saturating_sub(20).max(10);
            let mut args = vec!["synth", "run", "--set", "all", "--out"]
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>();
            args.push(path(&ctx.synth_dir(action)));
            for p in problems {
                args.extend(["--problem".to_owned(), p.clone()]);
            }
            args.extend([
                "--budget".to_owned(),
                budget.to_string(),
                "--per-problem".to_owned(),
                per_problem_s.to_string(),
                "--smt-ms".to_owned(),
                smt_ms.to_string(),
            ]);
            own(args)
        }
        Action::TvSweep => {
            let dir = ctx.session_dir().join("tv");
            cargo_test(
                "vir::smt_forms::every_form",
                true,
                env(&[
                    ("LARP_TV_JSON", path(&dir.join("verdicts.json"))),
                    ("LARP_TV_CORPUS", path(&dir.join("corpus"))),
                    ("LARP_TV_THREADS", threads),
                    ("LARP_SMT_REQUIRED", "1".to_owned()),
                ]),
            )
        }
        Action::RuleProofs => cargo_test(
            "vir::synth_rules::each_rule_is_proved_on_the_dxil_it_makes",
            false,
            env(&[
                ("LARP_TV_THREADS", threads),
                ("LARP_SMT_REQUIRED", "1".to_owned()),
            ]),
        ),
        Action::Properties => cargo_test(
            "every_finding_is_decided",
            true,
            env(&[
                ("LARP_TV_THREADS", threads),
                ("LARP_SMT_REQUIRED", "1".to_owned()),
                ("LARP_SMT_TIMEOUT_MS", "120000".to_owned()),
            ]),
        ),
        Action::Fuzz { start, seeds, gate } => {
            let mut vars = env(&[
                ("LARP_FUZZ_GEN", "spec".to_owned()),
                ("LARP_FUZZ_START", format!("{start:#x}")),
                ("LARP_FUZZ_SEEDS", seeds.to_string()),
                ("LARP_FUZZ_PASSES", "default".to_owned()),
                ("LARP_FUZZ_SUMMARY", path(&ctx.summary(action))),
                ("LARP_FUZZ_REDUCE", "0".to_owned()),
            ]);
            if let Some(g) = gate {
                vars.push(("LARP_FUZZ_GATE".to_owned(), g.clone()));
            }
            cargo_test("fuzz::campaign", true, vars)
        }
        #[cfg(test)]
        Action::Fake { ms, exit, .. } => Job {
            program: PathBuf::from("sh"),
            args: vec![
                "-c".to_owned(),
                format!("sleep {}; exit {exit}", *ms as f64 / 1000.0),
            ],
            env: Vec::new(),
        },
        Action::Codex { .. } | Action::Human => return None,
    })
}

/// How a process ended.
pub struct Exit {
    pub code: Option<i32>,
    pub timed_out: bool,
    pub seconds: f64,
    pub log: String,
}

/// Kills a process and every process under it.
#[cfg(unix)]
fn kill_tree(pid: u32) {
    let mut all = vec![pid];
    let mut at = 0;
    while at < all.len() {
        if let Ok(out) = Command::new("pgrep")
            .args(["-P", &all[at].to_string()])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            all.extend(
                text.split_whitespace()
                    .filter_map(|p| p.parse::<u32>().ok()),
            );
        }
        at += 1;
    }
    for p in all {
        let _ = Command::new("kill")
            .args(["-KILL", &p.to_string()])
            .stderr(Stdio::null())
            .status();
    }
}

#[cfg(windows)]
fn kill_tree(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .status();
}

fn tail(path: &Path) -> String {
    let bytes = std::fs::read(path).unwrap_or_default();
    let from = bytes.len().saturating_sub(64 * 1024);
    String::from_utf8_lossy(&bytes[from..]).into_owned()
}

pub(super) fn run_job(
    ctx: &Ctx,
    job: &Job,
    timeout: Duration,
    log: &Path,
) -> std::io::Result<Exit> {
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let out = std::fs::File::create(log)?;
    let start = Instant::now();
    let mut child = Command::new(&job.program)
        .args(&job.args)
        .envs(job.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .current_dir(&ctx.root)
        .stdin(Stdio::null())
        .stdout(Stdio::from(out.try_clone()?))
        .stderr(Stdio::from(out))
        .spawn()?;
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if start.elapsed() >= timeout {
            timed_out = true;
            kill_tree(child.id());
            break child.wait()?;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    Ok(Exit {
        code: status.code(),
        timed_out,
        seconds: start.elapsed().as_secs_f64(),
        log: tail(log),
    })
}

/// What a run of an action wrote before it ran: lines already in its campaign's files.
#[derive(Default)]
struct Before {
    journal: usize,
    rules: usize,
}

fn lines(path: &Path) -> usize {
    std::fs::read_to_string(path).map_or(0, |t| t.lines().count())
}

fn new_lines(path: &Path, skip: usize) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .skip(skip)
        .map(str::to_owned)
        .collect()
}

/// Runs an action within `timeout`; `expected_calls` stands for the solver calls where its
/// tool does not count them.
pub fn execute(ctx: &Ctx, action: &Action, timeout: Duration, expected_calls: u64) -> Ran {
    let Some(job) = job(ctx, action, timeout) else {
        return Ran::new(Status::Error, 0.0, "not an action of the loop");
    };
    let dir = ctx.synth_dir(action);
    let before = Before {
        journal: lines(&dir.join("journal.jsonl")),
        rules: lines(&dir.join("rules.jsonl")),
    };
    let name = serde_json::to_value(action)
        .ok()
        .and_then(|v| v["action"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let log = ctx
        .session_dir()
        .join("logs")
        .join(format!("{}-{name}.log", journal_stamp()));
    let exit = match run_job(ctx, &job, timeout, &log) {
        Ok(exit) => exit,
        Err(e) => {
            return Ran::new(
                Status::Error,
                0.0,
                format!("{}: {e}", job.program.display()),
            );
        }
    };
    let mut ran = interpret(ctx, action, &exit, &before, expected_calls);
    ran.artefacts.push(log.display().to_string());
    ran
}

fn journal_stamp() -> String {
    super::journal::now().replace(':', "-")
}

pub(super) fn status_of(exit: &Exit) -> Status {
    match (exit.timed_out, exit.code) {
        (true, _) => Status::Timeout,
        (false, Some(0)) => Status::Done,
        (false, None) => Status::Crashed,
        (false, Some(_)) if exit.log.contains("panicked") => Status::Failed,
        (false, Some(_)) => Status::Error,
    }
}

fn first_panic(log: &str) -> String {
    log.lines()
        .skip_while(|l| !l.contains("panicked"))
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

fn interpret(ctx: &Ctx, action: &Action, exit: &Exit, before: &Before, expected_calls: u64) -> Ran {
    let status = status_of(exit);
    let mut ran = Ran::new(status, exit.seconds, "");
    match action {
        Action::Catalogue if !ctx.catalogue().exists() => ran.status = Status::Error,
        Action::Synth { problems, .. } => synth(ctx, action, problems, before, &mut ran),
        Action::TvSweep => sweep(ctx, &mut ran),
        Action::RuleProofs | Action::Properties => {
            ran.calls = expected_calls;
            if status == Status::Failed {
                ran.found
                    .push(format!("refuted or undecided: {}", first_panic(&exit.log)));
            }
        }
        Action::Fuzz { gate, .. } => fuzz(ctx, action, gate.as_deref(), &mut ran),
        #[cfg(test)]
        Action::Fake { .. } if status == Status::Done => {
            ran.tokens
                .extend(["finding", "gate", "rule:fake", "decided:fake"].map(str::to_owned));
        }
        _ => {}
    }
    if ran.status == Status::Error && ran.note.is_empty() {
        ran.note = exit
            .log
            .lines()
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .join(" | ");
    }
    ran
}

fn synth(ctx: &Ctx, action: &Action, problems: &[String], before: &Before, ran: &mut Ran) {
    let dir = ctx.synth_dir(action);
    for line in new_lines(&dir.join("journal.jsonl"), before.journal) {
        let entry: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        ran.calls += entry["outcome"]["stats"]["verifications"]
            .as_u64()
            .unwrap_or(0);
    }
    let fresh: Vec<serde_json::Value> = new_lines(&dir.join("rules.jsonl"), before.rules)
        .iter()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let known: BTreeMap<String, String> = facts::registry(&ctx.registry())
        .unwrap_or_default()
        .iter()
        .map(|r| (facts::text_of(r, "id"), facts::text_of(r, "status")))
        .collect();
    for r in fresh
        .iter()
        .filter(|r| problems.contains(&facts::text_of(r, "problem")))
    {
        let (id, problem, status) = (
            facts::text_of(r, "id"),
            facts::text_of(r, "problem"),
            facts::text_of(r, "status"),
        );
        let kind = facts::text_of(r, "kind");
        if kind == "rule" && status == "proved" && !known.contains_key(&id) {
            ran.tokens.insert(format!("rule:{problem}"));
            ran.found.push(format!(
                "{problem}: rule {id} proved, {} (cost dxil {})",
                facts::text_of(r, "target"),
                r["cost"]["dxil"]
            ));
        }
        let decided = status == "proved" || status == "refuted";
        if decided && known.get(&id).is_some_and(|s| s == "unknown") {
            ran.tokens.insert(format!("decided:{problem}"));
            ran.found
                .push(format!("{problem}: {kind} {id} now {status}"));
        }
    }
    if !ctx.install || fresh.is_empty() {
        return;
    }
    let records: Vec<viper_synth::registry::Rule> =
        new_lines(&dir.join("rules.jsonl"), before.rules)
            .iter()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
    match viper_synth::registry::append(&ctx.registry(), &records) {
        Ok(0) => {}
        Ok(n) => ran
            .artefacts
            .push(format!("docs/viper/nuit/synth/rules.jsonl: {n} records")),
        Err(e) => ran.note = format!("registry not written: {e}"),
    }
}

/// The verdicts of each form of the default translation, combined as the catalogue does.
fn by_form(verdicts: &[facts::Verdict]) -> BTreeMap<String, String> {
    let rank = |v: &str| match v {
        "refuted" => 4,
        "host_freedom" => 3,
        "unknown" => 2,
        "out_of_domain" => 1,
        _ => 0,
    };
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for v in verdicts.iter().filter(|v| !v.variant) {
        let key = format!("{}/{}", v.opcode, v.form);
        let worse = out.get(&key).is_none_or(|w| rank(&v.verdict) > rank(w));
        if worse {
            out.insert(key, v.verdict.clone());
        }
    }
    out
}

fn sweep(ctx: &Ctx, ran: &mut Ran) {
    let dir = ctx.session_dir().join("tv");
    let made = dir.join("verdicts.json");
    let Ok(now) = facts::verdicts(&made) else {
        if ran.status == Status::Done {
            ran.status = Status::Error;
            ran.note = "the sweep wrote no verdicts".to_owned();
        }
        return;
    };
    let doc: serde_json::Value = std::fs::read_to_string(&made)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    ran.calls = doc["verdicts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|r| r["runs"].as_array().map_or(0, Vec::len) as u64)
        .sum();
    let was = by_form(&facts::verdicts(&ctx.verdicts()).unwrap_or_default());
    let now = by_form(&now);
    for (form, verdict) in &now {
        ran.tokens.insert(format!("verdict:{form}"));
        match was.get(form) {
            None => ran.found.push(format!("{form}: {verdict} (new)")),
            Some(old) if old != verdict => ran.found.push(format!("{form}: {old} -> {verdict}")),
            _ => {}
        }
    }
    let lost: Vec<&String> = was.keys().filter(|f| !now.contains_key(*f)).collect();
    if !lost.is_empty() {
        ran.found
            .push(format!("{} forms lost their verdict", lost.len()));
    }
    if ran.found.is_empty() {
        ran.note = format!(
            "{} forms validated again, every verdict as before",
            now.len()
        );
    }
    if !ctx.install || ran.found.is_empty() || ran.status != Status::Done {
        return;
    }
    match std::fs::copy(&made, ctx.verdicts()) {
        Ok(_) => ran
            .artefacts
            .push("docs/viper/nuit/tv/verdicts.json".to_owned()),
        Err(e) => ran.note = format!("verdicts not written: {e}"),
    }
    let corpus = ctx.root.join("crates/larp-shader/difftest/corpus/tv");
    for entry in std::fs::read_dir(dir.join("corpus"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let to = corpus.join(entry.file_name());
        if !to.exists() && std::fs::copy(entry.path(), &to).is_ok() {
            ran.artefacts.push(
                to.strip_prefix(&ctx.root)
                    .unwrap_or(&to)
                    .display()
                    .to_string(),
            );
        }
    }
}

/// Seeds as the campaign writes them: a list, or lists by kind of verdict.
pub(super) fn seeds_of(v: &serde_json::Value) -> Vec<String> {
    let lists: Vec<&serde_json::Value> = match v {
        serde_json::Value::Object(by_kind) => by_kind.values().collect(),
        other => vec![other],
    };
    lists
        .into_iter()
        .filter_map(serde_json::Value::as_array)
        .flatten()
        .filter_map(|s| s.as_str().map(str::to_owned))
        .collect()
}

/// The first seeds of a list, as the fuzzer prints them (the summary has them all).
fn first_seeds(seeds: &[String]) -> String {
    let shown = seeds.iter().take(12).cloned().collect::<Vec<_>>().join(" ");
    match seeds.len() {
        n if n > 12 => format!("{shown} …"),
        _ => shown,
    }
}

/// The command that judges one seed again, as the campaign did.
fn reproduce(seed: &str, gate: Option<&str>) -> String {
    let gate = gate.map_or(String::new(), |g| format!(" LARP_FUZZ_GATE={g}"));
    format!(
        "LARP_FUZZ_GEN=spec LARP_FUZZ_START={seed} LARP_FUZZ_SEEDS=1 LARP_FUZZ_PASSES=default{gate} cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture"
    )
}

/// A campaign's summary. Its findings are reported with their seeds and the command that
/// reproduces them; reducing and keeping them in the fuzzer's corpus is a person's step,
/// once their cause is classified.
fn fuzz(ctx: &Ctx, action: &Action, gate: Option<&str>, ran: &mut Ran) {
    let Ok(text) = std::fs::read_to_string(ctx.summary(action)) else {
        if !matches!(ran.status, Status::Timeout | Status::Crashed) {
            ran.status = Status::Error;
            ran.note = "the campaign wrote no summary".to_owned();
        }
        return;
    };
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let set = &doc["sets"][0]["account"];
    let programs = set["programs"].as_u64().unwrap_or(0);
    let disagreed = seeds_of(&set["compared"]["disagreed"]);
    if let Some(first) = disagreed.first() {
        ran.tokens.insert("finding".to_owned());
        ran.found.push(format!(
            "{} programs disagree with the console under the default settings: {}; reproduce: {}",
            disagreed.len(),
            first_seeds(&disagreed),
            reproduce(first, None)
        ));
    }
    let Some(gate) = gate else {
        ran.note = format!("{programs} programs judged");
        return;
    };
    let changed = doc["gate"]["translations_changed"].as_u64().unwrap_or(0);
    let added = seeds_of(&doc["gate"]["findings_added"]);
    ran.status = Status::Done;
    if let Some(first) = added.first() {
        ran.status = Status::Failed;
        ran.tokens.insert("finding".to_owned());
        ran.found.push(format!(
            "gate {gate} rejected: {} of {programs} programs disagree with it and not without ({}); reproduce: {}",
            added.len(),
            first_seeds(&added),
            reproduce(first, Some(gate))
        ));
    } else if changed == 0 {
        ran.note =
            format!("gate {gate}: no translation of {programs} programs changed, nothing tested");
    } else {
        ran.tokens.insert("gate".to_owned());
        ran.found.push(format!(
            "gate {gate} accepted: {programs} programs, {changed} translations changed, no finding added"
        ));
    }
}
