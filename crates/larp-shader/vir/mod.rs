//! VIper's typed intermediate representation, as a proof of concept: tests only, mounted
//! from outside `src` so that nothing of it enters the translator's source digest, and
//! with no effect on any translation.
//!
//! One description of what each instruction means ([`table`], in the language of
//! [`spec`], over the types of [`types`]) and the tools derived from it, none of which
//! holds an opcode of its own:
//!
//! - [`effects`]: read and write sets, implicit operands included, each read with its
//!   reason;
//! - [`check`]: the table's own type check, and class inference with the proof of `Draw`;
//! - [`interp`]: a console interpreter;
//! - [`lower`]: DXIL for the pure expressions, and a wave-faithful emission of masked
//!   regions and wave loops beside the per-lane one;
//! - [`rules`]: rewrite rules checked on special and random values.
//!
//! The oracle stays independent: `difftest/console.rs`, written by hand, is mounted here
//! a second time untouched ([`console`]) and held against the derived interpreter
//! (`tests.rs`); every entry carries what public sources say of it; `probes` holds the
//! hardware checks, designed and not yet run. `docs/viper/vir-design.md` has the design,
//! the migration plan and every finding.

mod check;
#[path = "../difftest/console.rs"]
mod console;
mod effects;
mod enc;
mod harness;
mod interp;
mod lower;
mod oracle;
mod probes;
mod rules;
pub(crate) mod smt;
mod smt_expr;
pub(crate) mod smt_fma;
pub(crate) mod smt_fp;
mod smt_forms;
mod smt_tests;
mod smt_tv;
mod smt_uniform;
mod spec;
mod synth_rules;
mod table;
mod tests;
mod types;
