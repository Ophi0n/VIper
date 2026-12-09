//! The GPU experiment laboratory's portable half: specs, plans, statistics, workload
//! generators, the machine-code checker and the result records. The D3D12 half is
//! `bench` and `experiment` (Windows). See `docs/viper/lab/laboratoire-gpu.md`.

pub mod analysis;
pub mod builtin;
pub mod design;
pub mod isa;
pub mod json;
pub mod kernels;
pub mod plan;
pub mod record;
pub mod rga;
pub mod spec;
pub mod stats;
pub mod translator;

/// Where an experiment writes when no folder is given.
pub fn out_dir(experiment: &str) -> std::path::PathBuf {
    std::path::Path::new("viper-lab-out").join(experiment)
}
