//! Does a title's shader corpus still hold the DXIL its machine code was
//! compiled from, and could PC take it?
//!
//! A console shader container keeps its program as GFX10 machine code.
//! The LLVM bitcode the console's compiler was given may sit beside it or
//! be replaced by a stub. This crate reads every container under the given
//! paths and reports which it is ([`console`]); where the bitcode is there,
//! what in it is not PC DXIL ([`bitstream`], [`module`], [`dxil`],
//! [`ops`]); and what the other parts say of the program either way
//! ([`parts`]). [`census`] holds the report of one container and the tally.
//!
//! It links the translator (`larp-shader`) for the container and the
//! machine code's tables, and is no part of it: the shader cache's key does
//! not move with this crate.

pub mod bitstream;
pub mod census;
pub mod console;
pub mod dxil;
pub mod module;
pub mod ops;
mod ops_table;
pub mod parts;
