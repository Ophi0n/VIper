//! `viper-lab verify`: the console ISA's instructions as AMD's machine-readable
//! specification gives them (`spec.rs`), each form (`forms.rs`) held against every layer
//! of VIper: the decoder (`decoder.rs`), the translator and the IR (`probe.rs`), the
//! test-only layers read as text (`sources.rs`), translation validation (`tv.rs`), and
//! weighted by the title's use (`usage.rs`). `docs/viper/nuit/catalogue.md`.

mod bits;
mod catalog;
mod decoder;
mod forms;
mod page;
mod probe;
mod sources;
mod spec;
#[cfg(test)]
mod tests;
mod tv;
mod usage;
mod xml;

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Subcommand;

#[derive(Subcommand)]
pub enum Command {
    /// AMD's RDNA 2 or RDNA 1 XML (`scripts/verify/fetch-amd-isa.sh`) as the
    /// `viper.amdisa/1` JSON this build carries (`apps/viper-lab/data/`).
    Import {
        xml: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Leave the operands out: another generation's names for the opcodes.
        #[arg(long)]
        names_only: bool,
    },
    /// The catalogue `viper.isa/1` of every RDNA 2 instruction form and VIper's coverage:
    /// `catalogue.json` and `catalogue.md` in `out`.
    Catalog {
        #[arg(long)]
        out: PathBuf,
        /// A census of the title's opcodes (`viper-lab console --opcodes`) to weight by.
        #[arg(long, value_name = "OPCODES_JSON")]
        usage: Option<PathBuf>,
        /// Card times by program (`viper-lab cardtimes --out`), with a census made with
        /// `--per-program`: each form's share of the card's time.
        #[arg(long, value_name = "CARDTIMES_JSON", requires = "usage")]
        cost: Option<PathBuf>,
        /// Translation-validation verdicts, `viper.tv/1`; without, they are derived from
        /// what `vir/smt_tests.rs` asserts.
        #[arg(long, value_name = "TV_JSON")]
        tv: Option<PathBuf>,
        /// Leave the translator and IR probes out.
        #[arg(long)]
        no_probe: bool,
        /// Gaps listed in `catalogue.md`, each list.
        #[arg(long, default_value_t = 40)]
        top: usize,
        /// Probe threads (default: every logical core).
        #[arg(long)]
        jobs: Option<usize>,
    },
}

pub fn run(command: Command) -> Result<()> {
    match command {
        Command::Import {
            xml,
            out,
            names_only,
        } => spec::run_import(&xml, &out, names_only),
        Command::Catalog {
            out,
            usage,
            cost,
            tv,
            no_probe,
            top,
            jobs,
        } => {
            let spec = spec::Spec::embedded()?;
            let rdna1 = spec::Spec::rdna1()?;
            let usage = usage
                .map(|u| usage::read(&u, cost.as_deref()))
                .transpose()?;
            let tv = Some(tv.map_or_else(tv::committed, |t| tv::read(&t))?);
            let inputs = catalog::Inputs {
                spec: &spec,
                rdna1: &rdna1,
                usage: usage.as_ref(),
                tv: tv.as_deref(),
                probe: !no_probe,
                jobs: jobs.unwrap_or_else(crate::cores),
            };
            let c = catalog::build(&inputs)?;
            std::fs::create_dir_all(&out)?;
            let written = [
                ("catalogue.json", page::json(&c, true)?),
                ("gaps.json", page::json(&c, false)?),
                ("catalogue.md", page::markdown(&c, top)),
            ];
            for (name, text) in written {
                let path = out.join(name);
                std::fs::write(&path, text)
                    .with_context(|| format!("writing {}", path.display()))?;
            }
            println!(
                "{} forms: wrote catalogue.json, gaps.json and catalogue.md in {}",
                c.forms.len(),
                out.display()
            );
            Ok(())
        }
    }
}
