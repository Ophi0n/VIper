//! `viper-lab autolab`: an optimisation found by experiment. A captured dispatch's exact
//! alternative translations (`variants.rs`), timed by replay on the card in several
//! processes with an A/A twin of the base (`run.rs`, `probe.rs`), the winners chosen on
//! the measured times alone (`select.rs`) and written as `LARP_PROGRAM_OPTIONS` reads
//! them (`page.rs`), then the gain verified in the game (`verify.rs`). Static counts
//! never choose. `docs/viper/lab/autolab.md`.

mod page;
mod probe;
mod run;
mod select;
#[cfg(test)]
mod tests;
mod variants;
mod verify;

use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::Subcommand;
use larp_shader::emit::{HostModel, Options};

#[derive(Subcommand)]
pub enum Command {
    /// The exact search space of a package's console program: for each distinct DXIL,
    /// the smallest change from the captured settings, as `variants.txt` and
    /// `variants.json`.
    Variants {
        /// The package's folder (`viper.dispatch/1`).
        package: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Also the points that widen every program (`LARP_AMD_WIDEN=all`), left out
        /// otherwise: never made a pipeline of on a card but for a deliberate study.
        #[arg(long)]
        allow_widen_all: bool,
    },
    /// Each package of a captures folder: its variants, their verdicts, the `ok` ones
    /// timed with the base's A/A twin in two processes or more; the winners in
    /// `program-options.txt`, the report in `autolab.md` and `autolab.json`.
    Run(Box<run::RunArgs>),
    /// A `Run-Bench.ps1` A/B series of `program-options.txt`: each program's card time
    /// and the frame time, paired by round.
    Verify(verify::VerifyArgs),
}

pub fn run_command(command: Command) -> Result<()> {
    match command {
        Command::Variants {
            package,
            out,
            allow_widen_all,
        } => variants::run(&package, &out, allow_widen_all),
        Command::Run(args) => {
            run::run(&args, &probe::Executable(args.probe.clone()))?;
            Ok(())
        }
        Command::Verify(args) => {
            verify::run(&args)?;
            Ok(())
        }
    }
}

/// A program's hash as the layer names it: 16 hexadecimal digits.
pub fn is_program(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A line of a `LARP_PROGRAM_OPTIONS` file.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub program: String,
    pub changes: String,
    /// The options digest its comment gives (`# digest <hex>`): what the game must log
    /// for the program.
    pub digest: Option<String>,
}

/// The digest a line's comment names, if any.
fn digest_of(comment: &str) -> Option<String> {
    let mut words = comment.split_whitespace();
    words.find(|w| *w == "digest")?;
    let digest = words.next()?;
    let hex = !digest.is_empty() && digest.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| digest.to_ascii_lowercase())
}

/// The lines of a `LARP_PROGRAM_OPTIONS` file, read as the game reads them: `<program>
/// <changes>`, what follows a `#` left out, blank lines skipped, each change a setting of
/// the translator.
pub fn read_options(text: &str) -> Result<Vec<Listed>> {
    let any = Options::from_vars(|_| None, HostModel::default());
    let mut all = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let (kept, comment) = line.split_once('#').unwrap_or((line, ""));
        let kept = kept.trim();
        if kept.is_empty() {
            continue;
        }
        let (program, changes) = kept.split_once(char::is_whitespace).unwrap_or((kept, ""));
        let changes = changes.trim();
        if !is_program(program) {
            bail!(
                "line {}: `{program}` is no program hash of 16 hex digits",
                n + 1
            );
        }
        if let Err(why) = any.changed(changes) {
            bail!("line {}: {why}", n + 1);
        }
        all.push(Listed {
            program: program.to_ascii_lowercase(),
            changes: changes.to_owned(),
            digest: digest_of(comment),
        });
    }
    Ok(all)
}
