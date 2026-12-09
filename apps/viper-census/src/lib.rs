//! Does a title's shader corpus still hold the DXIL its machine code was
//! compiled from, and could PC take it?
//!
//! A console shader container keeps its program as GFX10 machine code.
//! The LLVM bitcode the console's compiler was given may sit beside it or
//! be replaced by a stub. This crate reads that bitcode ([`bitstream`],
//! [`module`]) and what in it is not PC DXIL ([`dxil`], [`ops`]).
//!
//! It links the translator (`larp-shader`) for the container and the
//! machine code's tables, and is no part of it: the shader cache's key does
//! not move with this crate.

pub mod bitstream;
pub mod dxil;
pub mod module;
pub mod ops;
mod ops_table;
