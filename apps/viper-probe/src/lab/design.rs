//! An experiment made ready to run: its spec, each variant with its workload, timing
//! mode and dispatch, and the distinct kernels they need. What `experiment --plan-only`
//! writes on any system, and what the D3D12 session then runs.

use std::path::Path;

use crate::lab::json::Json;
use crate::lab::kernels::{self, Kernel, Workload};
use crate::lab::plan::{self, Variant};
use crate::lab::record::{num, text};
use crate::lab::spec::{Mode, Params, Spec};

/// One variant and what the session needs of it.
pub struct Planned {
    pub variant: Variant,
    /// The workload, or why there is none.
    pub workload: Result<Box<dyn Workload>, String>,
    pub mode: Result<Mode, String>,
    pub groups: u32,
    pub iterations: u32,
    pub idle_ms: u32,
    /// Whether the sample dispatches at all (a pair of timestamps alone otherwise).
    pub dispatch: bool,
    /// Its kernel, in [`Design::kernels`].
    pub kernel: Option<usize>,
}

pub struct Design {
    pub spec: Spec,
    pub planned: Vec<Planned>,
    pub kernels: Vec<Kernel>,
}

fn whole(params: &Params, key: &str, default: u32, most: u32) -> Result<u32, String> {
    match params.get(key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .filter(|&n| n <= u64::from(most))
            .map(|n| n as u32)
            .ok_or(format!("`{key}` is no whole number up to {most}")),
    }
}

fn mode(spec: &Spec, params: &Params) -> Result<Mode, String> {
    match params.get("mode") {
        None => Ok(spec.mode),
        Some(Json::Str(text)) => Mode::parse(text),
        Some(_) => Err("`mode` is no string".to_owned()),
    }
}

/// The kernel's file name: `k<index>`.
pub fn kernel_name(index: usize) -> String {
    format!("k{index:03}")
}

fn ready(spec: &Spec, variant: Variant) -> Result<Planned, String> {
    let p = &variant.params;
    let groups = whole(p, "groups", 1, 65_535)?.max(1);
    let iterations = whole(p, "iterations", 1, u32::MAX - 1)?;
    let idle_ms = whole(p, "idle_ms", 0, 10_000)?;
    let dispatch = match p.get("dispatch") {
        None => true,
        Some(v) => v.as_bool().ok_or("`dispatch` is no boolean")?,
    };
    Ok(Planned {
        workload: kernels::workload(&spec.workload, p),
        mode: mode(spec, p),
        variant,
        groups,
        iterations,
        idle_ms,
        dispatch,
        kernel: None,
    })
}

/// The design of `spec`: every variant planned, kernels shared where their source and
/// arguments are the same (variants that differ only by `iterations` or `groups`).
pub fn design(spec: Spec) -> Result<Design, String> {
    let mut kernels: Vec<Kernel> = Vec::new();
    let mut planned = Vec::new();
    for variant in plan::variants(&spec) {
        let name = variant.name.clone();
        let mut p = ready(&spec, variant).map_err(|e| format!("{name}: {e}"))?;
        if let Ok(w) = &p.workload {
            let k = w.kernel();
            let same =
                |o: &Kernel| o.source == k.source && o.args == k.args && o.profile == k.profile;
            p.kernel = Some(kernels.iter().position(same).unwrap_or_else(|| {
                kernels.push(k);
                kernels.len() - 1
            }));
        }
        planned.push(p);
    }
    Ok(Design {
        spec,
        planned,
        kernels,
    })
}

impl Design {
    /// `plan.json`: the experiment, its seed and every variant with its kernel; and each
    /// kernel's HLSL under `kernels/`.
    pub fn write(&self, out: &Path) -> Result<(), String> {
        let kernels = out.join("kernels");
        std::fs::create_dir_all(&kernels).map_err(|e| format!("{}: {e}", kernels.display()))?;
        for (n, k) in self.kernels.iter().enumerate() {
            let path = kernels.join(format!("{}.hlsl", kernel_name(n)));
            std::fs::write(&path, &k.source).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let variants = self.planned.iter().map(|p| {
            let mut fields = vec![
                ("index", num(p.variant.index as f64)),
                ("name", text(&p.variant.name)),
                ("params", Json::Obj(p.variant.params.clone())),
                ("groups", num(p.groups)),
                ("iterations", num(p.iterations)),
            ];
            fields.push(match &p.mode {
                Ok(m) => ("mode", text(&m.name())),
                Err(why) => ("refused", text(why)),
            });
            match (&p.workload, p.kernel) {
                (Err(why), _) => fields.push(("refused", text(why))),
                (_, Some(k)) => fields.push(("kernel", text(&kernel_name(k)))),
                _ => {}
            }
            Json::Obj(fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
        });
        let doc = Json::Obj(
            [
                ("experiment", text(&self.spec.name)),
                ("id", text(&self.spec.id)),
                ("version", num(self.spec.version)),
                ("hypothesis", text(&self.spec.hypothesis)),
                ("workload", text(&self.spec.workload)),
                ("seed", num(self.spec.rounds.seed as f64)),
                ("variants", Json::List(variants.collect())),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
        );
        let path = out.join("plan.json");
        std::fs::write(&path, doc.write() + "\n").map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// `experiment --plan-only`: the plan and the kernels in `out`, nothing run.
pub fn plan_only(spec: Spec, out: &Path) -> Result<(), String> {
    let design = design(spec)?;
    design.write(out)?;
    let refused = design
        .planned
        .iter()
        .filter(|p| p.workload.is_err() || p.mode.is_err())
        .count();
    println!(
        "{}: {} variants, {} kernels, {refused} refused; written to {}",
        design.spec.name,
        design.planned.len(),
        design.kernels.len(),
        out.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lab::builtin;

    #[test]
    fn variants_that_differ_by_their_work_share_a_kernel() {
        let spec = builtin::load("L2", false).expect("L2");
        let d = design(spec).expect("a design");
        assert_eq!(d.planned.len(), 6 * 6 * 2 * 3);
        assert_eq!(d.kernels.len(), 6 * 6 * 2);
        let first = &d.planned[0];
        assert_eq!(
            (first.groups, first.iterations, first.dispatch),
            (2560, 32, true)
        );
        assert_eq!(
            first.mode,
            Ok(Mode::Chained {
                n: 4,
                barrier: false
            })
        );
        assert_eq!(d.planned[1].kernel, first.kernel);
    }

    #[test]
    fn session_parameters_are_read_from_each_variant() {
        let d = design(builtin::load("L0", false).expect("L0")).expect("a design");
        let stamps = d
            .planned
            .iter()
            .find(|p| p.variant.name.starts_with("stamps"))
            .expect("stamps");
        assert!(!stamps.dispatch);
        let idle = d
            .planned
            .iter()
            .find(|p| p.variant.name.starts_with("idle"))
            .expect("idle");
        assert_eq!((idle.idle_ms, idle.groups), (100, 1));
        let chained = d
            .planned
            .iter()
            .find(|p| p.variant.name.starts_with("chained-barrier"))
            .expect("chained");
        assert_eq!(
            chained.mode,
            Ok(Mode::Chained {
                n: 16,
                barrier: true
            })
        );
        let bad =
            Spec::parse(r#"{"workload": "empty", "fixed": {"groups": 70000}}"#).expect("a spec");
        assert!(design(bad).is_err_and(|e| e.contains("65535")));
        let refused =
            Spec::parse(r#"{"workload": "valu", "fixed": {"op": "div"}}"#).expect("a spec");
        let d = design(refused).expect("a design");
        assert!(d.planned[0].workload.is_err() && d.kernels.is_empty());
    }

    #[test]
    fn the_plan_and_the_kernels_are_written() {
        let out = std::env::temp_dir().join(format!("viper-probe-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        plan_only(builtin::load("L4-forms-latency", true).expect("L4"), &out).expect("written");
        let plan = crate::lab::json::parse(
            &std::fs::read_to_string(out.join("plan.json")).expect("plan.json"),
        )
        .expect("JSON");
        let variants = plan
            .get("variants")
            .and_then(Json::as_list)
            .expect("variants");
        assert_eq!(variants.len(), 4);
        assert_eq!(variants[0].get("kernel"), Some(&text("k000")));
        let hlsl =
            std::fs::read_to_string(out.join("kernels").join("k000.hlsl")).expect("a kernel");
        assert!(hlsl.contains("LARP_LEGACY_MUL_FORM=minabs"));
        let _ = std::fs::remove_dir_all(&out);
    }
}
