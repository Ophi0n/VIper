//! Shared pieces of VIper's CPU benches (`docs/viper/lab/microbenchmarks.md`): timing calls
//! on several threads at once ([`threads`]), portable models of `larp-gpu`'s draw-path
//! lookups ([`sampler`]), std only, which run on any OS where `larp-gpu` does not build,
//! and, with the `lab` feature, the Criterion group of a catalogue id ([`group`]).

#[cfg(feature = "lab")]
mod group;
pub mod sampler;
pub mod threads;

#[cfg(feature = "lab")]
pub use group::group;
