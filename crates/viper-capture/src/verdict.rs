//! What a replay of a package under a translation comes to, and the record that says it.

use serde::{Deserialize, Serialize};

use crate::manifest::{Output, Resource};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// Two runs agree with each other and with the expected hashes, bit for bit.
    Ok,
    /// Two runs agree with each other, not with the expected hashes.
    OutputMismatch,
    /// The variant binds what the package's root signature does not declare, or declares
    /// another host interface: it was not run, and gets no time.
    IncompatibleBinding,
    /// Two runs of the same translation disagree: compare with a tolerance, if at all.
    Nondeterministic,
    /// It could not be run (pipeline refused, device removed, package damaged).
    Failed,
    /// A rule forbids making its pipeline on a card (`LARP_AMD_WIDEN=all`): it was not run.
    Refused,
}

impl std::fmt::Display for Verdict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let word = match self {
            Verdict::Ok => "ok",
            Verdict::OutputMismatch => "output-mismatch",
            Verdict::IncompatibleBinding => "incompatible-binding",
            Verdict::Nondeterministic => "nondeterministic",
            Verdict::Failed => "failed",
            Verdict::Refused => "refused",
        };
        f.write_str(word)
    }
}

/// The BLAKE3 of an output's bytes: its parts one after the other (a buffer's regions, a
/// texture's subresources without row padding), in hex.
pub fn output_hash<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut hasher = blake3::Hasher::new();
    for part in parts {
        hasher.update(part);
    }
    hasher.finalize().to_hex().to_string()
}

/// The byte ranges of a buffer whose contents an output hash covers: its ranges, or the
/// whole buffer if it has none.
pub fn regions(resource: &Resource) -> Vec<(u64, u64)> {
    match resource {
        Resource::Buffer { ranges, .. } if !ranges.is_empty() => {
            ranges.iter().map(|s| (s.offset, s.bytes)).collect()
        }
        Resource::Buffer { bytes, .. } => vec![(0, *bytes)],
        Resource::Texture { .. } => Vec::new(),
    }
}

/// The verdict of two runs whose output hashes are `first` and `second`, against
/// `expected` (all in the same order), and what differs.
pub fn judge(
    expected: &[Output],
    first: &[Output],
    second: &[Output],
) -> (Verdict, Option<String>) {
    let differ = |a: &[Output], b: &[Output]| -> Vec<u32> {
        a.iter()
            .zip(b)
            .filter(|(x, y)| x.hash != y.hash)
            .map(|(x, _)| x.resource)
            .collect()
    };
    if first.len() != expected.len() || second.len() != expected.len() {
        return (
            Verdict::Failed,
            Some(format!(
                "{} and {} outputs read for {}",
                first.len(),
                second.len(),
                expected.len()
            )),
        );
    }
    let unstable = differ(first, second);
    if !unstable.is_empty() {
        return (
            Verdict::Nondeterministic,
            Some(format!("resources {unstable:?} differ between two runs")),
        );
    }
    let wrong = differ(first, expected);
    if !wrong.is_empty() {
        return (
            Verdict::OutputMismatch,
            Some(format!(
                "resources {wrong:?} differ from the expected hashes"
            )),
        );
    }
    (Verdict::Ok, None)
}

pub const REPLAY_SCHEMA: &str = "viper.replay/1";

/// One variant's replay of one package, untimed (times go into `viper.run/1`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replayed {
    pub schema: String,
    pub package: String,
    pub program: String,
    /// `base` for the package's own DXIL, else what the variant was made from.
    pub variant: String,
    /// BLAKE3 of the DXIL run.
    pub dxil: String,
    /// `Options::digest` of a retranslation's settings.
    pub settings_digest: Option<String>,
    /// The `--translate` changes it was translated under, `as-captured` for the package's
    /// own DXIL; none for another DXIL file.
    #[serde(default)]
    pub settings: Option<String>,
    pub adapter: String,
    pub verdict: Verdict,
    pub reason: Option<String>,
    /// Per output: the expected hash and the hashes of the two runs.
    pub outputs: Vec<OutputRuns>,
    /// For an `output-mismatch` replayed beside an `ok` base: the dwords its outputs differ
    /// by from the base's, which are the capture's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub differing_dwords: Option<u64>,
}

impl Replayed {
    /// The record as one line of JSON.
    pub fn json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// A record from its line, unknown fields and schemas refused.
    pub fn parse(text: &str) -> Result<Replayed, String> {
        let r: Replayed = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if r.schema != REPLAY_SCHEMA {
            return Err(format!(
                "schema {:?}: this reader knows {REPLAY_SCHEMA:?} only",
                r.schema
            ));
        }
        Ok(r)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputRuns {
    pub resource: u32,
    pub expected: String,
    pub runs: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outs(hashes: &[&str]) -> Vec<Output> {
        hashes
            .iter()
            .enumerate()
            .map(|(i, h)| Output {
                resource: i as u32,
                hash: (*h).to_owned(),
            })
            .collect()
    }

    #[test]
    fn two_runs_are_judged_against_each_other_then_against_the_expectation() {
        let expected = outs(&["a", "b"]);
        assert_eq!(
            judge(&expected, &outs(&["a", "b"]), &outs(&["a", "b"])).0,
            Verdict::Ok
        );
        let (verdict, why) = judge(&expected, &outs(&["a", "c"]), &outs(&["a", "c"]));
        assert_eq!(verdict, Verdict::OutputMismatch);
        assert!(why.is_some_and(|w| w.contains("[1]")));
        let (verdict, why) = judge(&expected, &outs(&["x", "b"]), &outs(&["a", "b"]));
        assert_eq!(verdict, Verdict::Nondeterministic);
        assert!(why.is_some_and(|w| w.contains("[0]")));
        assert_eq!(
            judge(&expected, &outs(&["a"]), &outs(&["a"])).0,
            Verdict::Failed
        );
    }

    #[test]
    fn verdicts_are_written_in_kebab_case() {
        for (v, text) in [
            (Verdict::Ok, "ok"),
            (Verdict::OutputMismatch, "output-mismatch"),
            (Verdict::IncompatibleBinding, "incompatible-binding"),
            (Verdict::Nondeterministic, "nondeterministic"),
            (Verdict::Failed, "failed"),
            (Verdict::Refused, "refused"),
        ] {
            assert_eq!(serde_json::to_string(&v).unwrap(), format!("\"{text}\""));
            assert_eq!(v.to_string(), text);
        }
    }

    #[test]
    fn a_record_keeps_its_settings_and_one_without_them_is_still_read() {
        let r = Replayed {
            schema: REPLAY_SCHEMA.to_owned(),
            package: "p".to_owned(),
            program: "0123456789abcdef".to_owned(),
            variant: "translate:LARP_JOIN_EDGES=0".to_owned(),
            dxil: "d".to_owned(),
            settings_digest: Some("s".to_owned()),
            settings: Some("LARP_JOIN_EDGES=0".to_owned()),
            adapter: "WARP".to_owned(),
            verdict: Verdict::Ok,
            reason: None,
            outputs: Vec::new(),
            differing_dwords: None,
        };
        assert_eq!(Replayed::parse(&r.json()), Ok(r.clone()));
        assert!(!r.json().contains("differing_dwords"));
        let older = r.json().replace(",\"settings\":\"LARP_JOIN_EDGES=0\"", "");
        assert!(!older.contains("\"settings\""));
        assert_eq!(Replayed::parse(&older).map(|r| r.settings), Ok(None));
        let differs = Replayed {
            verdict: Verdict::OutputMismatch,
            differing_dwords: Some(3),
            ..r
        };
        assert!(differs.json().contains("\"differing_dwords\":3"));
        assert_eq!(Replayed::parse(&differs.json()), Ok(differs));
    }

    #[test]
    fn an_output_hash_is_that_of_its_parts_end_to_end() {
        assert_eq!(
            output_hash([&b"ab"[..], &b"c"[..]]),
            output_hash([&b"abc"[..]])
        );
        assert_eq!(
            output_hash([&b"abc"[..]]),
            blake3::hash(b"abc").to_hex().to_string()
        );
    }
}
