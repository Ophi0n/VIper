//! `viper-lab`: the translator's work measured without the game running.
//!
//! It reads the user's own shader dumps (a run with `LARP_SHADER_SAVE`) and
//! writes statistics where the user says: nothing of a title enters the
//! repository.

mod cardtimes;
mod classify;
mod console;
mod dump;
mod isa;
mod json;
mod report;
mod rga;
mod strategy;
#[cfg(test)]
mod tests;
mod translate;

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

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
    /// Translate every console program under each strategy and record
    /// statistics of the DXIL: `<out>/<strategy>/dxil.json`.
    Translate {
        paths: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// A strategy by name, once for each (default: base).
        #[arg(long = "strategy", value_name = "NAME")]
        strategies: Vec<String>,
        /// A file of strategies of your own: lines `name: KEY=VALUE KEY=VALUE`.
        #[arg(long, value_name = "FILE")]
        strategies_file: Option<PathBuf>,
        /// Also write each translation as `<out>/<strategy>/<hash>.<stage>.dxil`.
        #[arg(long)]
        emit: bool,
        /// Threads of each worker (default: every logical core).
        #[arg(long)]
        jobs: Option<usize>,
    },
    /// Statistics of machine-code listings as text: `larp shader-info
    /// --disasm` output, or Radeon GPU Analyzer's `--isa` files.
    Isa {
        files: Vec<PathBuf>,
        /// Folder to write `isa.json` in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Compile translations with an outside compiler (experimental).
    Backend {
        #[command(subcommand)]
        backend: Backend,
    },
    /// Merge the statistics of a run into `report.json` and `report.md`.
    Report {
        /// The folders holding `console.json`, `dxil.json` and `isa.json`.
        #[arg(required = true)]
        dirs: Vec<PathBuf>,
        /// Folder to write the report in (default: the first folder).
        #[arg(long)]
        out: Option<PathBuf>,
        /// An earlier `report.json`: exit with 1 if a program got worse.
        #[arg(long, value_name = "JSON")]
        baseline: Option<PathBuf>,
        /// A `play.log` of a run with `LARP_CARD_TIMES=1`.
        #[arg(long, value_name = "LOG")]
        card_times: Option<PathBuf>,
        /// Programs of the ranking the page lists.
        #[arg(long, default_value_t = 50)]
        top: usize,
        /// Instructions more than the baseline's that make a regression, in percent.
        #[arg(long, default_value_t = 1.0)]
        max_instructions_pct: f64,
        /// VGPRs more than the baseline's that make a regression.
        #[arg(long, default_value_t = 8.0)]
        max_vgprs: f64,
        /// DXIL bytes more than the baseline's that make a regression, in percent.
        #[arg(long, default_value_t = 2.0)]
        max_dxil_pct: f64,
    },
    /// One strategy of `translate`, in this process's environment.
    #[command(hide = true)]
    Worker {
        paths: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        emit: bool,
        #[arg(long)]
        jobs: usize,
    },
}

#[derive(Subcommand)]
enum Backend {
    /// Each `<hash>.<stage>.dxil` of a folder through Radeon GPU Analyzer;
    /// writes `isa.json` there. Not tested against a real RGA.
    Rga {
        dir: PathBuf,
        /// RGA's executable (default: `RGA` of the environment, else `rga` on PATH).
        #[arg(long)]
        rga: Option<PathBuf>,
        /// The target; gfx1031 is the RX 6700 XT.
        #[arg(long, default_value = "gfx1031")]
        asic: String,
        /// The root signature of a program without a `<hash>.<stage>.rootsig` beside it.
        #[arg(long, value_name = "FILE")]
        rs_bin: Option<PathBuf>,
        /// Folder for RGA's own files (default: `<dir>/isa`).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Compiles at once.
        #[arg(long, default_value_t = 1)]
        jobs: usize,
    },
}

/// `f` of every item on `jobs` threads, in the items' order.
fn each<T: Sync, R: Send>(items: &[T], jobs: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.clamp(1, items.len().max(1)) {
            s.spawn(|| {
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(n) else { break };
                    let made = f(item);
                    done.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push((n, made));
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_else(|e| e.into_inner());
    done.sort_by_key(|(n, _)| *n);
    done.into_iter().map(|(_, made)| made).collect()
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Console { paths, out } => console::run(&paths, out.as_deref()),
        Command::Translate {
            paths,
            out,
            mut strategies,
            strategies_file,
            emit,
            jobs,
        } => {
            if strategies.is_empty() {
                strategies.push("base".to_owned());
            }
            translate::run(
                &paths,
                &strategies,
                strategies_file.as_deref(),
                &out,
                emit,
                jobs.unwrap_or_else(cores),
            )
        }
        Command::Isa { files, out } => isa::run(&files, out.as_deref()),
        Command::Backend {
            backend:
                Backend::Rga {
                    dir,
                    rga,
                    asic,
                    rs_bin,
                    out,
                    jobs,
                },
        } => rga::run(
            &dir,
            rga.as_deref(),
            &asic,
            rs_bin.as_deref(),
            out.as_deref(),
            jobs,
        ),
        Command::Report {
            dirs,
            out,
            baseline,
            card_times,
            top,
            max_instructions_pct,
            max_vgprs,
            max_dxil_pct,
        } => {
            let limits = report::Thresholds {
                instructions_pct: max_instructions_pct,
                vgprs: max_vgprs,
                dxil_pct: max_dxil_pct,
            };
            let regressed = report::run(
                &dirs,
                out.as_deref(),
                baseline.as_deref(),
                card_times.as_deref(),
                top,
                &limits,
            )?;
            if regressed {
                std::process::exit(1);
            }
            Ok(())
        }
        Command::Worker {
            paths,
            out,
            emit,
            jobs,
        } => translate::worker(&paths, &out, emit, jobs),
    }
}
