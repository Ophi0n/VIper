//! The GPU experiment laboratory's portable half: specs, plans, statistics, workload
//! generators, the machine-code checker and the result records. The D3D12 half is
//! `bench` and `experiment` (Windows). See `docs/viper/lab/laboratoire-gpu.md`.

pub mod analysis;
pub mod builtin;
pub mod isa;
pub mod json;
pub mod kernels;
pub mod plan;
pub mod record;
pub mod rga;
pub mod spec;
pub mod stats;
