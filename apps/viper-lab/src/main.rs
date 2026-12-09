//! `viper-lab`: the translator's work measured without the game running.
//!
//! It reads the user's own shader dumps (a run with `LARP_SHADER_SAVE`) and
//! writes statistics where the user says: nothing of a title enters the
//! repository.

mod classify;
mod console;
mod dump;
mod isa;
mod json;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "viper-lab",
    about = "Statistics of console shaders and of their translations, offline"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Statistics of the console programs (`.cdxil`) as the title's compiler
    /// made them.
    Console {
        paths: Vec<PathBuf>,
        /// Folder to write `console.json` in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Statistics of machine-code listings as text: `larp shader-info
    /// --disasm` output, or Radeon GPU Analyzer's `--isa` files.
    Isa {
        files: Vec<PathBuf>,
        /// Folder to write `isa.json` in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Console { paths, out } => console::run(&paths, out.as_deref()),
        Command::Isa { files, out } => isa::run(&files, out.as_deref()),
    }
}
