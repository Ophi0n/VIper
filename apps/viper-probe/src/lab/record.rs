//! Results as `viper.run/1` records of `crates/viper-record`, one JSON line per
//! (experiment, variant, repetition). This is the one place the laboratory meets the
//! format: the rest of the crate speaks `lab::json`.

use std::collections::BTreeMap;
use std::process::Command;

use serde_json::Value;
use viper_record::{BenchRef, Host, PlanRef, Provenance, Record, Summary, Variant};

pub use viper_record::Status;

use crate::lab::json::Json;

pub type Fields = BTreeMap<String, Json>;
pub type Counters = BTreeMap<String, f64>;

pub fn word(status: Status) -> &'static str {
    match status {
        Status::Ok => "ok",
        Status::Failed => "failed",
        Status::Refused => "refused",
        Status::Skipped => "skipped",
        Status::Timeout => "timeout",
        Status::Invalidated => "invalidated",
    }
}

/// What every record of one run of the tool shares.
#[derive(Debug, Clone)]
pub struct Session {
    pub provenance: Provenance,
    pub host: Host,
    pub toolchain: BTreeMap<String, String>,
    pub conditions: Fields,
}

#[derive(Debug, Clone)]
pub struct Run {
    pub plan: Option<(String, u64, usize)>,
    pub bench_id: String,
    pub bench_version: u32,
    pub params: Fields,
    pub variant: String,
    pub settings: Fields,
    pub status: Status,
    pub reason: Option<String>,
    pub unit: String,
    pub samples: Vec<f64>,
    pub counters: Counters,
    pub summary: Option<Summary>,
    /// Conditions of this record beyond the session's.
    pub conditions: Fields,
}

pub fn text(s: &str) -> Json {
    Json::Str(s.to_owned())
}

pub fn num(n: impl Into<f64>) -> Json {
    Json::Num(n.into())
}

pub fn value(j: &Json) -> Value {
    match j {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Num(n) if n.fract() == 0.0 && n.abs() < 9e15 => Value::from(*n as i64),
        Json::Num(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
        Json::Str(s) => Value::String(s.clone()),
        Json::List(items) => Value::Array(items.iter().map(value).collect()),
        Json::Obj(fields) => {
            Value::Object(fields.iter().map(|(k, v)| (k.clone(), value(v))).collect())
        }
    }
}

fn values(fields: &Fields) -> BTreeMap<String, Value> {
    fields.iter().map(|(k, v)| (k.clone(), value(v))).collect()
}

impl Run {
    pub fn record(&self, session: &Session) -> viper_record::Run {
        let mut conditions = session.conditions.clone();
        conditions.extend(self.conditions.clone());
        viper_record::Run {
            run_id: String::new(),
            plan: self.plan.as_ref().map(|(id, seed, position)| PlanRef {
                id: id.clone(),
                seed: Some(*seed),
                position: Some(*position),
                round: None,
            }),
            bench: BenchRef {
                id: self.bench_id.clone(),
                version: self.bench_version,
                params: values(&self.params),
            },
            variant: Variant {
                name: self.variant.clone(),
                settings: values(&self.settings),
            },
            provenance: session.provenance.clone(),
            host: session.host.clone(),
            toolchain: session.toolchain.clone(),
            conditions: values(&conditions),
            status: self.status,
            reason: self.reason.clone(),
            unit: self.unit.clone(),
            samples: self.samples.clone(),
            counters: self.counters.clone(),
            summary: self.summary.clone(),
        }
        .sealed()
    }

    /// The record as one line of JSON, its `run_id` the digest of the rest.
    pub fn line(&self, session: &Session) -> String {
        Record::Run(Box::new(self.record(session))).line()
    }
}

/// The run `line` holds, if it is a well-formed `viper.run/1` record whose `run_id` is
/// the digest of its content and that gives a reason unless it is `ok`.
#[cfg(test)]
pub fn check(line: &str) -> Result<viper_record::Run, String> {
    let Record::Run(run) = Record::parse(line).map_err(|e| format!("{e:#}"))? else {
        return Err("a record of another schema than viper.run/1".to_owned());
    };
    if run.clone().sealed().run_id != run.run_id {
        return Err("`run_id` is not the digest of the record".to_owned());
    }
    if run.status != Status::Ok && run.reason.is_none() {
        return Err(format!("a `{}` record gives no reason", word(run.status)));
    }
    if run.samples.iter().any(|s| !s.is_finite()) {
        return Err("a sample is no finite number".to_owned());
    }
    Ok(*run)
}

/// FNV-1a, 64 bits: a fingerprint of the binary that ran.
pub fn fingerprint(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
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

/// Where the records come from: the commit and whether the tree was clean (asked of git
/// where the tool runs), the binary's fingerprint, the command line, when it began.
pub fn provenance(start_unix: u64, duration_s: f64) -> Provenance {
    let binary = std::env::current_exe()
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| fingerprint(&b));
    Provenance {
        commit: said("git", &["rev-parse", "HEAD"]),
        dirty: Some(said("git", &["status", "--porcelain", "--untracked-files=no"]).is_some()),
        binary,
        tool: "viper-probe".to_owned(),
        tool_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        command: Some(std::env::args().collect::<Vec<_>>().join(" ")),
        started: Some(utc(start_unix)),
        duration_s: Some(duration_s),
        source: None,
    }
}

/// The machine as `viper-record` detects it, and the adapter, which it does not.
pub fn host(gpu: &str, driver: Option<&str>) -> Host {
    Host {
        gpu: Some(gpu.to_owned()),
        driver: driver.map(str::to_owned),
        ..Host::detect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        Session {
            provenance: provenance(1_765_238_400, 1.5),
            host: host("Microsoft Basic Render Driver", None),
            toolchain: BTreeMap::from([("dxc".to_owned(), "1.8".to_owned())]),
            conditions: Fields::from([("clocks".to_owned(), text("normal"))]),
        }
    }

    fn run() -> Run {
        let samples = vec![1000.0, 1010.0, 990.0, 1005.0, 1001.0, 999.0];
        Run {
            plan: Some(("L2".to_owned(), 7, 3)),
            bench_id: "gpu.lab.L2".to_owned(),
            bench_version: 1,
            params: Fields::from([
                ("chains".to_owned(), num(8)),
                ("op".to_owned(), text("fma")),
            ]),
            variant: "chains=8".to_owned(),
            settings: Fields::new(),
            status: Status::Ok,
            reason: None,
            unit: "ns".to_owned(),
            summary: Summary::of(&samples),
            samples,
            counters: Counters::from([("cs_invocations".to_owned(), 256.0)]),
            conditions: Fields::from([("mode".to_owned(), text("chained:8"))]),
        }
    }

    #[test]
    fn a_record_is_well_formed_and_sealed() {
        let line = run().line(&session());
        assert!(!line.contains('\n'));
        let record = check(&line).unwrap_or_else(|why| panic!("{why}: {line}"));
        assert_eq!(
            record.conditions.get("clocks"),
            Some(&Value::from("normal"))
        );
        assert_eq!(
            record.conditions.get("mode"),
            Some(&Value::from("chained:8"))
        );
        assert_eq!(record.bench.params.get("chains"), Some(&Value::from(8)));
        assert_eq!(record.summary.as_ref().map(|s| s.n), Some(6));
        assert_eq!(
            record.host.gpu.as_deref(),
            Some("Microsoft Basic Render Driver")
        );
        assert_eq!(record.plan.as_ref().and_then(|p| p.position), Some(3));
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
        assert!(check(&tampered).is_err_and(|e| e.contains("digest")));
        let mut failed = run();
        failed.status = Status::Failed;
        assert!(check(&failed.line(&session())).is_err_and(|e| e.contains("no reason")));
        failed.reason = Some("dword 3 differs".to_owned());
        assert!(check(&failed.line(&session())).is_ok());
        assert!(check(r#"{"schema": "viper.run/2"}"#).is_err());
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
        let p = provenance(0, 2.0);
        assert_eq!(p.tool, "viper-probe");
        assert!(p.command.is_some_and(|c| !c.is_empty()));
        assert_eq!(p.started.as_deref(), Some("1970-01-01T00:00:00Z"));
        assert_eq!(p.duration_s, Some(2.0));
        assert!(host("x", Some("1.2")).threads.is_some_and(|n| n >= 1));
    }

    #[test]
    fn values_keep_their_kind() {
        assert_eq!(value(&num(8)), Value::from(8));
        assert_eq!(value(&num(0.5)), Value::from(0.5));
        assert_eq!(value(&num(f64::NAN)), Value::Null);
        assert_eq!(
            value(&Json::List(vec![text("a"), Json::Bool(true)])),
            serde_json::json!(["a", true])
        );
    }
}
