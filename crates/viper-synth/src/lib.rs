//! VIper-Synth: synthesis of verified rewrites over DXIL-level primitives.
//!
//! A specification is an expression ([`expr`]) over console or DXIL operations ([`op`]);
//! the engine enumerates DXIL expressions bottom up, in increasing size, keeping one of each
//! behaviour on a growing set of inputs, and asks z3 whether a candidate equals the
//! specification for every input (CEGIS). What each operation means is stated twice, as
//! numbers ([`eval`]) and in SMT-LIB ([`encode`]), and the tests hold the two against each
//! other. `docs/viper/nuit/synth.md` has the design and the results.

pub mod campaign;
pub mod cost;
pub mod encode;
pub mod enumerate;
pub mod eval;
pub mod export;
pub mod expr;
pub mod harvest;
pub mod inputs;
pub mod op;
pub mod precond;
pub mod problems;
pub mod registry;
pub mod smt;
pub mod synth;
#[cfg(test)]
mod tests;
pub mod ty;
pub mod verify;
