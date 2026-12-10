//! An experiment's description: the workload, its axes and variants, how it is timed and
//! when it stops. A small JSON document (`docs/viper/lab/laboratoire-gpu.md`).

use std::collections::BTreeMap;

use crate::lab::json::{self, Json};
use crate::lab::stats::StopRule;

pub type Params = BTreeMap<String, Json>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// UAV barrier, timestamp, dispatch, timestamp: one dispatch's latency, fixed cost
    /// included.
    Isolated,
    /// N separately timed dispatches, each starting from restored inputs.
    Restored { n: u32 },
    /// Timestamp, N dispatches, timestamp: throughput, overlap included; with `barrier`
    /// a UAV barrier between dispatches.
    Chained { n: u32, barrier: bool },
    /// AGS's clock read inside the shader: designed, not implemented.
    ShaderClock,
}

impl Mode {
    pub fn parse(text: &str) -> Result<Mode, String> {
        let count = |n: &str| {
            n.parse::<u32>()
                .ok()
                .filter(|n| (1..=4096).contains(n))
                .ok_or(format!("`{text}`: N is from 1 to 4096"))
        };
        match text.split_once(':') {
            None if text == "isolated" => Ok(Mode::Isolated),
            None if text == "shader-clock" => Ok(Mode::ShaderClock),
            Some(("restored", n)) => {
                let n = count(n)?;
                if !(2..=16).contains(&n) {
                    return Err("restored:N requires 2 to 16 dispatches".to_owned());
                }
                Ok(Mode::Restored { n })
            }
            Some(("chained", n)) => Ok(Mode::Chained {
                n: count(n)?,
                barrier: false,
            }),
            Some(("chained-barrier", n)) => Ok(Mode::Chained {
                n: count(n)?,
                barrier: true,
            }),
            _ => Err(format!(
                "`{text}` is no timing mode: isolated, restored:N, chained:N, chained-barrier:N or shader-clock"
            )),
        }
    }

    pub fn name(self) -> String {
        match self {
            Mode::Isolated => "isolated".to_owned(),
            Mode::Restored { n } => format!("restored:{n}"),
            Mode::Chained { n, barrier: false } => format!("chained:{n}"),
            Mode::Chained { n, barrier: true } => format!("chained-barrier:{n}"),
            Mode::ShaderClock => "shader-clock".to_owned(),
        }
    }

    /// Dispatches grouped into one sample.
    pub fn dispatches(self) -> u32 {
        match self {
            Mode::Chained { n, .. } | Mode::Restored { n } => n,
            _ => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Warmup {
    pub runs: u32,
    pub ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rounds {
    pub seed: u64,
    /// What one command list of samples should take, well under the 2 s TDR limit.
    pub block_ms: f64,
    pub max_block: u32,
    pub max_rounds: u32,
}

/// The reduced run whose output is held against the CPU reference.
#[derive(Debug, Clone, PartialEq)]
pub struct Validate {
    pub iterations: u32,
    pub groups: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub axis: String,
    pub values: Vec<Json>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub hypothesis: String,
    pub workload: String,
    pub mode: Mode,
    pub fixed: Params,
    /// Parameters over every variant's own: the smoke spec's.
    pub overrides: Params,
    pub variants: Vec<(String, Params)>,
    pub axes: Vec<(String, Vec<Json>)>,
    pub work: Option<Work>,
    pub skip: Vec<Params>,
    pub repetitions: u32,
    pub warmup: Warmup,
    pub stop: StopRule,
    pub rounds: Rounds,
    pub validate: Validate,
    smoke: Option<Json>,
}

/// The longest a list may be planned to take: a tenth of Windows' 2 s TDR limit.
pub const MAX_BLOCK_MS: f64 = 200.0;

const KEYS: [&str; 17] = [
    "id",
    "version",
    "name",
    "hypothesis",
    "workload",
    "mode",
    "fixed",
    "variants",
    "axes",
    "work",
    "skip",
    "repetitions",
    "warmup",
    "stop",
    "rounds",
    "validate",
    "smoke",
];

fn object<'a>(doc: &'a Json, key: &str) -> Result<Option<&'a BTreeMap<String, Json>>, String> {
    match doc.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(value) => value
            .as_obj()
            .map(Some)
            .ok_or(format!("`{key}` is no object")),
    }
}

fn text(doc: &Json, key: &str) -> Result<Option<String>, String> {
    match doc.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(|s| Some(s.to_owned()))
            .ok_or(format!("`{key}` is no string")),
    }
}

fn whole(doc: &Json, key: &str, default: u64) -> Result<u64, String> {
    match doc.get(key) {
        None => Ok(default),
        Some(value) => value.as_u64().ok_or(format!("`{key}` is no whole number")),
    }
}

fn real(doc: &Json, key: &str, default: f64) -> Result<f64, String> {
    match doc.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_f64()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or(format!("`{key}` is no number of zero or more")),
    }
}

fn params(fields: Option<&BTreeMap<String, Json>>) -> Params {
    fields.cloned().unwrap_or_default()
}

fn values(key: &str, value: &Json) -> Result<Vec<Json>, String> {
    let list = value.as_list().ok_or(format!("axis `{key}` is no list"))?;
    if list.is_empty() {
        return Err(format!("axis `{key}` has no value"));
    }
    Ok(list.to_vec())
}

fn axes(fields: Option<&BTreeMap<String, Json>>) -> Result<Vec<(String, Vec<Json>)>, String> {
    let Some(fields) = fields else {
        return Ok(Vec::new());
    };
    fields
        .iter()
        .map(|(key, value)| Ok((key.clone(), values(key, value)?)))
        .collect()
}

fn variants(doc: &Json) -> Result<Vec<(String, Params)>, String> {
    let Some(list) = doc.get("variants") else {
        return Ok(Vec::new());
    };
    let list = list.as_list().ok_or("`variants` is no list")?;
    list.iter()
        .enumerate()
        .map(|(n, v)| {
            let name = text(v, "name")?.unwrap_or_else(|| format!("v{n}"));
            Ok((name, params(object(v, "params")?)))
        })
        .collect()
}

fn work(doc: &Json) -> Result<Option<Work>, String> {
    let Some(work) = doc.get("work") else {
        return Ok(None);
    };
    let axis = text(work, "axis")?.ok_or("`work` names no `axis`")?;
    let values = values(&axis, work.get("values").ok_or("`work` has no `values`")?)?;
    if values.iter().any(|v| v.as_f64().is_none()) {
        return Err(format!("the work axis `{axis}` takes numbers only"));
    }
    Ok(Some(Work { axis, values }))
}

impl Spec {
    pub fn parse(text_of_spec: &str) -> Result<Spec, String> {
        let doc = json::parse(text_of_spec)?;
        let fields = doc.as_obj().ok_or("a spec is a JSON object")?;
        if let Some(unknown) = fields.keys().find(|k| !KEYS.contains(&k.as_str())) {
            return Err(format!(
                "`{unknown}` is no key of a spec: {}",
                KEYS.join(", ")
            ));
        }
        let workload = text(&doc, "workload")?.ok_or("a spec names its `workload`")?;
        let name = text(&doc, "name")?.unwrap_or_else(|| workload.clone());
        let warmup = doc.get("warmup").unwrap_or(&Json::Null);
        let stop = doc.get("stop").unwrap_or(&Json::Null);
        let rounds = doc.get("rounds").unwrap_or(&Json::Null);
        let validate = doc.get("validate").unwrap_or(&Json::Null);
        let default = StopRule::default();
        let spec = Spec {
            id: text(&doc, "id")?.unwrap_or_else(|| format!("gpu.lab.{name}")),
            version: whole(&doc, "version", 1)? as u32,
            name,
            hypothesis: text(&doc, "hypothesis")?.unwrap_or_default(),
            mode: Mode::parse(&text(&doc, "mode")?.unwrap_or("isolated".to_owned()))?,
            fixed: params(object(&doc, "fixed")?),
            overrides: Params::new(),
            variants: variants(&doc)?,
            axes: axes(object(&doc, "axes")?)?,
            work: work(&doc)?,
            skip: match doc.get("skip") {
                None => Vec::new(),
                Some(list) => (list.as_list().ok_or("`skip` is no list")?.iter())
                    .map(|s| s.as_obj().cloned().ok_or("a `skip` entry is no object"))
                    .collect::<Result<_, _>>()?,
            },
            repetitions: whole(&doc, "repetitions", 1)?.max(1) as u32,
            warmup: Warmup {
                runs: whole(warmup, "runs", 3)? as u32,
                ms: real(warmup, "ms", 200.0)?,
            },
            stop: StopRule {
                noise: real(stop, "noise", default.noise)?,
                min_samples: whole(stop, "min_samples", default.min_samples as u64)? as usize,
                min_time_s: real(stop, "min_time_s", default.min_time_s)?,
                timeout_s: real(stop, "timeout_s", default.timeout_s)?,
            },
            rounds: Rounds {
                seed: whole(rounds, "seed", 1)?,
                block_ms: real(rounds, "block_ms", 50.0)?.clamp(0.1, MAX_BLOCK_MS),
                max_block: whole(rounds, "max_block", 64)?.clamp(1, 1024) as u32,
                max_rounds: whole(rounds, "max_rounds", 1000)?.max(1) as u32,
            },
            validate: Validate {
                iterations: whole(validate, "iterations", 2)?.max(1) as u32,
                groups: whole(validate, "groups", 2)?.max(1) as u32,
            },
            workload,
            smoke: doc.get("smoke").cloned().filter(|s| *s != Json::Null),
        };
        spec.check_names()?;
        Ok(spec)
    }

    fn check_names(&self) -> Result<(), String> {
        let mut names: Vec<&str> = self.axes.iter().map(|(k, _)| k.as_str()).collect();
        names.extend(self.work.as_ref().map(|w| w.axis.as_str()));
        names.sort_unstable();
        if let Some(pair) = names.windows(2).find(|p| p[0] == p[1]) {
            return Err(format!("`{}` is an axis twice", pair[0]));
        }
        if let Some(Json::Str(mode)) = self.fixed.get("mode") {
            Mode::parse(mode)?;
        }
        Ok(())
    }

    /// The spec made tiny for a software adapter: two values an axis at most, the
    /// smoke section's own values where it gives them, a few samples, no warm-up time.
    /// Plumbing only: nothing it measures means anything.
    pub fn smoke(&self) -> Result<Spec, String> {
        let smoke = self.smoke.clone().unwrap_or(Json::Obj(BTreeMap::new()));
        let mut spec = self.clone();
        spec.overrides = params(object(&smoke, "fixed")?);
        let own = axes(object(&smoke, "axes")?)?;
        for (key, values) in &mut spec.axes {
            match own.iter().find(|(k, _)| k == key) {
                Some((_, given)) => *values = given.clone(),
                None => values.truncate(2),
            }
        }
        if let Some(work) = &mut spec.work {
            match smoke.get("work") {
                Some(given) => work.values = values(&work.axis, given)?,
                None => work.values.truncate(2),
            }
        }
        spec.repetitions = 1;
        spec.warmup = Warmup { runs: 1, ms: 0.0 };
        spec.stop = StopRule {
            noise: 1.0,
            min_samples: 4,
            min_time_s: 0.0,
            timeout_s: 20.0,
        };
        spec.rounds.block_ms = 20.0;
        spec.rounds.max_block = 2;
        spec.rounds.max_rounds = 4;
        spec.validate.groups = spec.validate.groups.min(2);
        spec.smoke = None;
        Ok(spec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const L2: &str = r#"{
        "id": "gpu.lab.L2", "name": "L2", "workload": "valu", "mode": "chained:8",
        "hypothesis": "one v_fmac_f32 a cycle a SIMD once chains x waves >= 5",
        "fixed": {"unroll": 8, "group": 256, "groups": 160},
        "axes": {"op": ["fma", "add", "rcp"], "chains": [1, 2, 4, 8, 16]},
        "work": {"axis": "iterations", "values": [256, 512, 1024]},
        "skip": [{"op": "rcp", "chains": 16}],
        "warmup": {"runs": 5, "ms": 100},
        "stop": {"noise": 0.01, "min_samples": 12, "min_time_s": 0.25, "timeout_s": 10},
        "rounds": {"seed": 7, "block_ms": 40, "max_block": 32},
        "smoke": {"fixed": {"groups": 2}, "axes": {"op": ["fma"]}, "work": [4, 8]}
    }"#;

    #[test]
    fn a_spec_is_read_with_every_field() {
        let spec = Spec::parse(L2).expect("a spec");
        assert_eq!(
            (spec.id.as_str(), spec.workload.as_str()),
            ("gpu.lab.L2", "valu")
        );
        assert_eq!(
            spec.mode,
            Mode::Chained {
                n: 8,
                barrier: false
            }
        );
        assert_eq!(spec.axes[0].0, "chains");
        assert_eq!(spec.axes[1].1.len(), 3);
        assert_eq!(spec.work.as_ref().map(|w| w.values.len()), Some(3));
        assert_eq!(spec.skip.len(), 1);
        assert_eq!(spec.warmup, Warmup { runs: 5, ms: 100.0 });
        assert_eq!(spec.stop.min_samples, 12);
        assert_eq!(
            (
                spec.rounds.seed,
                spec.rounds.block_ms,
                spec.rounds.max_block
            ),
            (7, 40.0, 32)
        );
        assert_eq!(
            spec.validate,
            Validate {
                iterations: 2,
                groups: 2
            }
        );
    }

    #[test]
    fn defaults_fill_what_a_spec_leaves_out() {
        let spec = Spec::parse(r#"{"workload": "empty"}"#).expect("a spec");
        assert_eq!(
            (spec.name.as_str(), spec.id.as_str()),
            ("empty", "gpu.lab.empty")
        );
        assert_eq!(
            (spec.mode, spec.version, spec.repetitions),
            (Mode::Isolated, 1, 1)
        );
        assert_eq!(spec.stop, StopRule::default());
        assert_eq!(spec.rounds.block_ms, 50.0);
        assert!(spec.axes.is_empty() && spec.work.is_none() && spec.variants.is_empty());
    }

    #[test]
    fn a_block_is_never_planned_past_a_tenth_of_the_tdr_limit() {
        let spec =
            Spec::parse(r#"{"workload": "empty", "rounds": {"block_ms": 5000}}"#).expect("a spec");
        assert_eq!(spec.rounds.block_ms, MAX_BLOCK_MS);
    }

    #[test]
    fn a_wrong_spec_is_refused_with_its_reason() {
        for (text, why) in [
            (r#"{"mode": "isolated"}"#, "names its `workload`"),
            (r#"{"workload": "valu", "axis": {}}"#, "`axis` is no key"),
            (
                r#"{"workload": "valu", "mode": "chained"}"#,
                "no timing mode",
            ),
            (
                r#"{"workload": "valu", "mode": "chained:0"}"#,
                "from 1 to 4096",
            ),
            (
                r#"{"workload": "valu", "axes": {"op": []}}"#,
                "has no value",
            ),
            (
                r#"{"workload": "valu", "axes": {"op": "fma"}}"#,
                "is no list",
            ),
            (
                r#"{"workload": "valu", "work": {"axis": "iterations", "values": ["a"]}}"#,
                "numbers only",
            ),
            (
                r#"{"workload": "valu", "axes": {"iterations": [1]}, "work": {"axis": "iterations", "values": [2]}}"#,
                "an axis twice",
            ),
            (
                r#"{"workload": "valu", "stop": {"noise": -1}}"#,
                "zero or more",
            ),
            (
                r#"{"workload": "valu", "fixed": {"mode": "fast"}}"#,
                "no timing mode",
            ),
            (r#"[1]"#, "JSON object"),
        ] {
            assert!(Spec::parse(text).is_err_and(|e| e.contains(why)), "{text}");
        }
    }

    #[test]
    fn modes_are_named_as_they_are_written() {
        for name in [
            "isolated",
            "chained:16",
            "chained-barrier:4",
            "shader-clock",
        ] {
            assert_eq!(Mode::parse(name).map(Mode::name), Ok(name.to_owned()));
        }
        assert_eq!(Mode::parse("chained:16").map(Mode::dispatches), Ok(16));
        assert_eq!(Mode::Isolated.dispatches(), 1);
    }

    #[test]
    fn the_smoke_spec_is_tiny_and_takes_its_own_values() {
        let smoke = Spec::parse(L2)
            .and_then(|s| s.smoke())
            .expect("a smoke spec");
        assert_eq!(smoke.overrides.get("groups"), Some(&Json::Num(2.0)));
        assert_eq!(smoke.axes[0].1.len(), 2);
        assert_eq!(smoke.axes[1].1, vec![Json::Str("fma".into())]);
        assert_eq!(
            smoke.work.map(|w| w.values),
            Some(vec![Json::Num(4.0), Json::Num(8.0)])
        );
        assert_eq!((smoke.stop.min_samples, smoke.rounds.max_block), (4, 2));
        assert!(smoke.rounds.block_ms <= 20.0);
    }
}
