//! `viper-record`: what the laboratory's tools share
//! (`docs/viper/lab/architecture.md`). The record formats `viper.bench/1`,
//! `viper.run/1`, `viper.comparison/1`, and the plans `viper.plan/1` and
//! their journal `viper.task/1`; a JSON Lines store; the host and its
//! environment fingerprint; the statistics, comparisons, change points and
//! experiment plans. Portable, and decides nothing from a Mac's timings.

pub mod changepoint;
pub mod compare;
pub mod dist;
pub mod host;
pub mod plan;
pub mod rank;
pub mod ratio;
pub mod rng;
pub mod schema;
pub mod stats;
pub mod store;

#[cfg(test)]
mod tests;

pub use host::Host;
pub use ratio::{Better, Interval, Verdict};
pub use schema::{
    Bench, BenchRef, Comparison, Kind, Plan, PlanRef, Provenance, Record, Run, Status, Summary,
    Task, TaskDone, Variant,
};
