//! The experiments that come with the tool (`apps/viper-probe/lab/*.json`), by name.

use std::path::Path;

use crate::lab::spec::Spec;

pub const SPECS: [(&str, &str); 14] = [
    ("L0-timer", include_str!("../../lab/L0-timer.json")),
    ("L1-clock", include_str!("../../lab/L1-clock.json")),
    (
        "L2-valu-throughput",
        include_str!("../../lab/L2-valu-throughput.json"),
    ),
    (
        "L3-valu-latency",
        include_str!("../../lab/L3-valu-latency.json"),
    ),
    (
        "L4-forms-throughput",
        include_str!("../../lab/L4-forms-throughput.json"),
    ),
    (
        "L4-forms-latency",
        include_str!("../../lab/L4-forms-latency.json"),
    ),
    ("L5-occupancy", include_str!("../../lab/L5-occupancy.json")),
    ("L6-spill", include_str!("../../lab/L6-spill.json")),
    ("L7-codesize", include_str!("../../lab/L7-codesize.json")),
    ("L8-memory", include_str!("../../lab/L8-memory.json")),
    (
        "L9-divergence",
        include_str!("../../lab/L9-divergence.json"),
    ),
    (
        "L10-group-barriers",
        include_str!("../../lab/L10-group-barriers.json"),
    ),
    (
        "L10-dispatch-barriers",
        include_str!("../../lab/L10-dispatch-barriers.json"),
    ),
    ("L11-fp16", include_str!("../../lab/L11-fp16.json")),
];

pub fn names() -> Vec<&'static str> {
    SPECS.iter().map(|(name, _)| *name).collect()
}

/// The spec a file holds, else the built-in one of that name or prefix (`L2`).
pub fn text(given: &str) -> Result<String, String> {
    let path = Path::new(given);
    if path.is_file() {
        let bytes = std::fs::read(path).map_err(|e| format!("{given}: {e}"))?;
        return Ok(crate::text::decode(&bytes));
    }
    let found: Vec<&(&str, &str)> = SPECS
        .iter()
        .filter(|(name, _)| {
            *name == given || name.strip_prefix(given).is_some_and(|r| r.starts_with('-'))
        })
        .collect();
    match found[..] {
        [(_, text)] => Ok((*text).to_owned()),
        [] => Err(format!(
            "`{given}` is no spec file and no experiment: {}",
            names().join(", ")
        )),
        _ => Err(format!(
            "`{given}` names several experiments: {}",
            found.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
        )),
    }
}

pub fn load(given: &str, smoke: bool) -> Result<Spec, String> {
    let spec = Spec::parse(&text(given)?).map_err(|e| format!("{given}: {e}"))?;
    if smoke {
        return spec.smoke().map_err(|e| format!("{given}: {e}"));
    }
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::kernels;
    use crate::lab::plan;

    /// The work a smoke run asks of a software adapter: threads times iterations times
    /// operations, every variant.
    fn cost(spec: &Spec) -> u64 {
        plan::variants(spec)
            .iter()
            .map(|v| {
                let w = kernels::workload(&spec.workload, &v.params).expect("a workload");
                let int = |k: &str| v.params.get(k).and_then(|j| j.as_u64()).unwrap_or(1);
                let threads = int("groups") * u64::from(w.kernel().group);
                threads * int("iterations") * w.ops().max(1)
            })
            .sum()
    }

    #[test]
    fn every_built_in_spec_is_read_and_makes_its_workloads() {
        let mut ids = Vec::new();
        for (name, _) in SPECS {
            for smoke in [false, true] {
                let spec = load(name, smoke).unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(spec.name, name);
                assert!(!spec.hypothesis.is_empty(), "{name}");
                let variants = plan::variants(&spec);
                assert!(!variants.is_empty(), "{name}");
                for v in &variants {
                    kernels::workload(&spec.workload, &v.params)
                        .unwrap_or_else(|e| panic!("{name} {}: {e}", v.name));
                }
                if !smoke {
                    ids.push(spec.id.clone());
                }
            }
        }
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count, "every experiment has an id of its own");
    }

    #[test]
    fn a_smoke_run_is_small_enough_for_a_software_adapter() {
        for (name, _) in SPECS {
            let spec = load(name, true).expect("a smoke spec");
            assert!(cost(&spec) <= 1 << 23, "{name}: {}", cost(&spec));
            assert!(plan::variants(&spec).len() <= 16, "{name}");
            for v in plan::variants(&spec) {
                let footprint = v
                    .params
                    .get("footprint_kib")
                    .and_then(|j| j.as_u64())
                    .unwrap_or(0);
                assert!(footprint <= 64, "{name}: {footprint} KiB");
                let wave = v.params.get("wave").and_then(|j| j.as_u64()).unwrap_or(0);
                assert_eq!(wave, 0, "{name}: a software adapter's waves are its own");
            }
        }
    }

    #[test]
    fn experiments_are_found_by_name_or_prefix() {
        assert!(text("L2").is_ok_and(|t| t.contains("L2-valu-throughput")));
        assert!(text("L2-valu-throughput").is_ok());
        assert!(text("L4").is_err_and(|e| e.contains("several")));
        assert!(text("L1").is_ok_and(|t| t.contains("L1-clock")));
        assert!(text("L12").is_err_and(|e| e.contains("no experiment")));
        assert_eq!(names().len(), SPECS.len());
    }
}
