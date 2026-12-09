//! Shared pieces of VIper's CPU benches (`docs/viper/lab/microbenchmarks.md`): timing calls
//! on several threads at once ([`threads`]), and portable models of `larp-gpu`'s draw-path
//! lookups ([`sampler`]), std only, which run on any OS where `larp-gpu` does not build.

pub mod sampler;
pub mod threads;
