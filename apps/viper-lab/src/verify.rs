//! `viper-lab verify`: the console ISA's instructions as AMD's machine-readable
//! specification gives them (`spec.rs`), each compared with every layer of VIper.
//! `docs/viper/nuit/catalogue.md`.

mod bits;
mod spec;
#[cfg(test)]
mod tests;
mod xml;

use std::path::PathBuf;

use anyhow::Result;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum Command {
    /// AMD's RDNA 2 XML (`scripts/verify/fetch-amd-isa.sh`) as the `viper.amdisa/1` JSON
    /// this build carries (`apps/viper-lab/data/amd-isa-rdna2.json`).
    Import {
        xml: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}

pub fn run(command: Command) -> Result<()> {
    match command {
        Command::Import { xml, out } => spec::run_import(&xml, &out),
    }
}
