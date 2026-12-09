//! Results as `viper.run/1` records (`docs/viper/lab/architecture.md`), one JSON line per
//! (experiment, variant, repetition). Every write and check of the format is here, so
//! that moving to `crates/viper-record` changes this file alone.

use std::collections::BTreeMap;
use std::process::Command;

use crate::lab::json::{self, Json};
use crate::lab::stats::Summary;

pub const SCHEMA: &str = "viper.run/1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Failed,
    Refused,
    Skipped,
    Timeout,
    Invalidated,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Failed => "failed",
            Status::Refused => "refused",
            Status::Skipped => "skipped",
            Status::Timeout => "timeout",
            Status::Invalidated => "invalidated",
        }
    }
}

const STATUSES: [&str; 6] = [
    "ok",
    "failed",
    "refused",
    "skipped",
    "timeout",
    "invalidated",
];

pub type Fields = BTreeMap<String, Json>;

/// What every record of one run of the tool shares.
#[derive(Debug, Clone, Default)]
pub struct Session {
    pub provenance: Fields,
    pub host: Fields,
    pub toolchain: Fields,
    pub conditions: Fields,
}

#[derive(Debug, Clone)]
pub struct Run {
    pub plan: Fields,
    pub bench_id: String,
    pub bench_version: u32,
    pub params: Fields,
    pub variant: String,
    pub settings: Fields,
    pub status: Status,
    pub reason: Option<String>,
    pub unit: String,
    pub samples: Vec<f64>,
    pub counters: Fields,
    pub summary: Fields,
    /// Conditions of this record beyond the session's.
    pub conditions: Fields,
}

pub fn text(s: &str) -> Json {
    Json::Str(s.to_owned())
}

pub fn num(n: impl Into<f64>) -> Json {
    Json::Num(n.into())
}

pub fn object<'a>(fields: impl IntoIterator<Item = (&'a str, Json)>) -> Json {
    Json::Obj(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

pub fn summary(s: &Summary) -> Fields {
    [
        ("n", num(s.n as f64)),
        ("min", num(s.min)),
        ("max", num(s.max)),
        ("median", num(s.median)),
        ("mean", num(s.mean)),
        ("stddev", num(s.stddev)),
        ("mad", num(s.mad)),
        ("q1", num(s.q1)),
        ("q3", num(s.q3)),
        ("ci95", Json::List(vec![num(s.ci95.0), num(s.ci95.1)])),
        ("noise", num(s.noise)),
        ("lag1", num(s.lag1)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

/// FNV-1a, 64 bits: the content's fingerprint, to tell a record seen twice.
pub fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

impl Run {
    fn body(&self, session: &Session) -> Fields {
        let mut conditions = session.conditions.clone();
        conditions.extend(self.conditions.clone());
        let mut status = Fields::from([("kind".to_owned(), text(self.status.word()))]);
        if let Some(reason) = &self.reason {
            status.insert("reason".to_owned(), text(reason));
        }
        let mut body = Fields::new();
        let mut put = |k: &str, v: Json| {
            body.insert(k.to_owned(), v);
        };
        put("schema", text(SCHEMA));
        if !self.plan.is_empty() {
            put("plan", Json::Obj(self.plan.clone()));
        }
        put(
            "bench",
            object([
                ("id", text(&self.bench_id)),
                ("version", num(self.bench_version)),
                ("params", Json::Obj(self.params.clone())),
            ]),
        );
        put(
            "variant",
            object([
                ("name", text(&self.variant)),
                ("settings", Json::Obj(self.settings.clone())),
            ]),
        );
        put("provenance", Json::Obj(session.provenance.clone()));
        put("host", Json::Obj(session.host.clone()));
        put("toolchain", Json::Obj(session.toolchain.clone()));
        put("conditions", Json::Obj(conditions));
        put("status", Json::Obj(status));
        put("unit", text(&self.unit));
        put(
            "samples",
            Json::List(self.samples.iter().map(|&s| num(s)).collect()),
        );
        put("counters", Json::Obj(self.counters.clone()));
        put("summary", Json::Obj(self.summary.clone()));
        body
    }

    /// The record as one line of JSON, its `run_id` the fingerprint of the rest.
    pub fn line(&self, session: &Session) -> String {
        let mut body = self.body(session);
        let id = fingerprint(Json::Obj(body.clone()).write().as_bytes());
        body.insert("run_id".to_owned(), text(&id));
        Json::Obj(body).write()
    }
}

fn field<'a>(record: &'a Json, key: &str) -> Result<&'a Json, String> {
    record.get(key).ok_or(format!("no `{key}`"))
}

fn object_field<'a>(record: &'a Json, key: &str) -> Result<&'a Json, String> {
    let value = field(record, key)?;
    value
        .as_obj()
        .map(|_| value)
        .ok_or(format!("`{key}` is no object"))
}

/// Whether `line` is a well-formed `viper.run/1` record: every field there, of its type;
/// the status one of the six; the samples numbers; the fingerprint that of the content.
pub fn check(line: &str) -> Result<Json, String> {
    let record = json::parse(line)?;
    if field(&record, "schema")?.as_str() != Some(SCHEMA) {
        return Err(format!("the schema is not {SCHEMA}"));
    }
    for key in [
        "provenance",
        "host",
        "toolchain",
        "conditions",
        "counters",
        "summary",
    ] {
        object_field(&record, key)?;
    }
    let bench = object_field(&record, "bench")?;
    field(bench, "id")?
        .as_str()
        .ok_or("`bench.id` is no string")?;
    field(bench, "version")?
        .as_u64()
        .ok_or("`bench.version` is no whole number")?;
    object_field(bench, "params")?;
    let variant = object_field(&record, "variant")?;
    field(variant, "name")?
        .as_str()
        .ok_or("`variant.name` is no string")?;
    object_field(variant, "settings")?;
    let status = object_field(&record, "status")?;
    let kind = field(status, "kind")?.as_str().unwrap_or_default();
    if !STATUSES.contains(&kind) {
        return Err(format!("`{kind}` is no status"));
    }
    if kind != "ok" && field(status, "reason").is_err() {
        return Err(format!("a `{kind}` record gives no reason"));
    }
    field(&record, "unit")?
        .as_str()
        .ok_or("`unit` is no string")?;
    let samples = field(&record, "samples")?
        .as_list()
        .ok_or("`samples` is no list")?;
    if samples.iter().any(|s| s.as_f64().is_none()) {
        return Err("a sample is no number".to_owned());
    }
    let id = field(&record, "run_id")?
        .as_str()
        .ok_or("`run_id` is no string")?;
    let mut rest = record.as_obj().cloned().unwrap_or_default();
    rest.remove("run_id");
    if fingerprint(Json::Obj(rest).write().as_bytes()) != id {
        return Err("`run_id` is not the fingerprint of the record".to_owned());
    }
    Ok(record)
}

fn said(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// Days since 1970-01-01 as a civil date (Howard Hinnant's algorithm).
fn date(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

pub fn utc(unix_seconds: u64) -> String {
    let (days, rest) = ((unix_seconds / 86_400) as i64, unix_seconds % 86_400);
    let (y, m, d) = date(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Where the record comes from: the commit and whether the tree was clean (asked of git
/// where the tool runs), the binary's fingerprint, the command line, when it began.
pub fn provenance(start_unix: u64) -> Fields {
    let binary = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .map_or(Json::Null, |b| text(&fingerprint(&b)));
    let commit = said("git", &["rev-parse", "HEAD"]).map_or(Json::Null, |c| text(&c));
    let dirty = said("git", &["status", "--porcelain", "--untracked-files=no"]).is_some();
    let command: Vec<Json> = std::env::args().map(|a| text(&a)).collect();
    [
        ("commit", commit),
        ("dirty", Json::Bool(dirty)),
        ("binary", binary),
        ("tool", text("viper-probe")),
        ("tool_version", text(env!("CARGO_PKG_VERSION"))),
        ("command", Json::List(command)),
        ("start", text(&utc(start_unix))),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

/// The machine, as far as the environment tells it; the adapter is the caller's.
pub fn host(adapter: Json) -> Fields {
    let env = |k: &str| std::env::var(k).ok().map_or(Json::Null, |v| text(&v));
    let os = if cfg!(windows) {
        said("cmd", &["/c", "ver"])
    } else {
        said("uname", &["-sr"])
    };
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    [
        ("cpu", env("PROCESSOR_IDENTIFIER")),
        ("logical_cores", num(cores as f64)),
        ("os", os.map_or(text(std::env::consts::OS), |o| text(&o))),
        ("machine", env("COMPUTERNAME")),
        ("gpu", adapter),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::stats;

    fn session() -> Session {
        Session {
            provenance: provenance(1_765_238_400),
            host: host(object([("name", text("WARP"))])),
            toolchain: Fields::from([("dxc".to_owned(), text("1.8"))]),
            conditions: Fields::from([("clock".to_owned(), text("normal"))]),
        }
    }

    fn run() -> Run {
        let samples = vec![1000.0, 1010.0, 990.0, 1005.0];
        Run {
            plan: Fields::from([("seed".to_owned(), num(7))]),
            bench_id: "gpu.lab.L2".to_owned(),
            bench_version: 1,
            params: Fields::from([("chains".to_owned(), num(8))]),
            variant: "chains=8".to_owned(),
            settings: Fields::new(),
            status: Status::Ok,
            reason: None,
            unit: "ns".to_owned(),
            summary: summary(&stats::summary(&samples).expect("samples")),
            samples,
            counters: Fields::from([("cs_invocations".to_owned(), num(256))]),
            conditions: Fields::from([("mode".to_owned(), text("chained:8"))]),
        }
    }

    #[test]
    fn a_record_is_well_formed_and_fingerprinted() {
        let line = run().line(&session());
        assert!(!line.contains('\n'));
        let record = check(&line).unwrap_or_else(|why| panic!("{why}: {line}"));
        let conditions = record.get("conditions").expect("conditions");
        assert_eq!(conditions.get("clock"), Some(&text("normal")));
        assert_eq!(conditions.get("mode"), Some(&text("chained:8")));
        assert_eq!(
            record.get("summary").and_then(|s| s.get("n")),
            Some(&num(4))
        );
        assert_eq!(
            line,
            run().line(&session()),
            "the same content, the same line"
        );
    }

    #[test]
    fn an_ill_formed_record_is_named() {
        let line = run().line(&session());
        let tampered = line.replace("\"chains=8\"", "\"chains=16\"");
        assert!(check(&tampered).is_err_and(|e| e.contains("fingerprint")));
        let mut failed = run();
        failed.status = Status::Failed;
        let line = failed.line(&session());
        assert!(check(&line).is_err_and(|e| e.contains("no reason")));
        failed.reason = Some("dword 3 differs".to_owned());
        assert!(check(&failed.line(&session())).is_ok());
        assert!(check(r#"{"schema": "viper.run/2"}"#).is_err_and(|e| e.contains("schema")));
        assert!(check("{}").is_err());
    }

    #[test]
    fn times_are_written_in_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(1_765_238_400), "2025-12-09T00:00:00Z");
        assert_eq!(utc(951_782_400 + 3661), "2000-02-29T01:01:01Z");
        assert_eq!(fingerprint(b""), "cbf29ce484222325");
        assert_eq!(fingerprint(b"a"), "af63dc4c8601ec8c");
    }

    #[test]
    fn the_provenance_names_the_tool_and_the_command() {
        let p = provenance(0);
        assert_eq!(p.get("tool"), Some(&text("viper-probe")));
        assert!(
            p.get("command")
                .and_then(Json::as_list)
                .is_some_and(|c| !c.is_empty())
        );
        assert_eq!(p.get("start"), Some(&text("1970-01-01T00:00:00Z")));
        let h = host(Json::Null);
        assert!(
            h.get("logical_cores")
                .and_then(Json::as_f64)
                .is_some_and(|n| n >= 1.0)
        );
    }
}
