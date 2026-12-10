//! `viper-lab`: the translator's work measured without the game running.
//!
//! It reads the user's own shader dumps (a run with `LARP_SHADER_SAVE`) and
//! writes statistics where the user says: nothing of a title enters the
//! repository.

mod autolab;
mod calibrate;
mod cardtimes;
mod classify;
mod console;
mod container;
mod dump;
mod isa;
mod json;
mod modes;
mod report;
mod research;
mod results;
mod rga;
mod strategy;
mod synth;
#[cfg(test)]
mod tests;
mod translate;
mod tune;
mod verify;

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
        /// Folder to write `console.json` in (`opcodes.json` with `--opcodes`).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Count each opcode over all the programs instead: mnemonic,
        /// encoding class and opcode number, count, share.
        #[arg(long)]
        opcodes: bool,
        /// Count how the legacy products write their constant factors
        /// instead (`legacy_constants.json` with `--out`).
        #[arg(long, conflicts_with = "opcodes")]
        legacy_constants: bool,
        /// Count the programs by the float MODE they start with instead, by stage
        /// (`mode_bits.json` with `--out`): FLOAT_MODE, IEEE_MODE, DX10_CLAMP, where the
        /// record may hold RSRC1, which programs write MODE.
        #[arg(long, conflicts_with_all = ["opcodes", "legacy_constants"])]
        mode_bits: bool,
        /// With `--opcodes`: only the opcodes the decoder gives these names,
        /// found or not.
        #[arg(
            long,
            value_name = "MNEMONIC,MNEMONIC",
            value_delimiter = ',',
            requires = "opcodes"
        )]
        mnemonics: Vec<String>,
        /// With `--opcodes`: each program's counts too, in `opcodes.json`
        /// (for `viper-lab verify catalog --cost`).
        #[arg(long, requires = "opcodes")]
        per_program: bool,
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
        /// Threads of each strategy (default: every logical core).
        #[arg(long)]
        jobs: Option<usize>,
        /// Each strategy in a process of its own, so that a crash in the
        /// translator loses that strategy alone (default: all in this one).
        #[arg(long)]
        isolate: bool,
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
    /// Summarise `play.log` files: the frame lines, and of runs with
    /// `LARP_CARD_TIMES=1` the card's time by program. Numbers only.
    Cardtimes {
        #[arg(required = true)]
        logs: Vec<PathBuf>,
        /// Hashes of the programs to list first.
        #[arg(
            long,
            value_name = "HASH,HASH",
            value_delimiter = ',',
            default_value = "7a071f906f98311b,39f0e9aeb156a61c,6697dff15287e544"
        )]
        programs: Vec<String>,
        /// Draws a frame from which a report counts (menus have fewer).
        #[arg(long, default_value_t = 2000)]
        min_draws: u32,
        /// Other programs listed, the heaviest first.
        #[arg(long, default_value_t = 10)]
        top: usize,
        /// Folder to write `cardtimes.md` and `cardtimes.json` in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// The divergence model's predictions against the host compiler's
    /// registers: correlations and a verdict for each strategy.
    Calibrate {
        /// Strategy folders (`dxil.json` and `isa.json`), or a run's folder
        /// holding them.
        #[arg(required = true)]
        dirs: Vec<PathBuf>,
        /// The folder whose `isa.json` a strategy without its own is joined
        /// with: for a strategy that changes the model and not the DXIL.
        #[arg(long, value_name = "DIR")]
        isa_from: Option<PathBuf>,
        /// Folder to write `calibration.md` and `calibration.json` in.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// The lab's records: import other tools' outputs, compare runs,
    /// follow histories, report, plan experiments.
    Results {
        #[command(subcommand)]
        command: results::Command,
    },
    /// Autotuning of the translation strategies: search, rank, plan the game's
    /// measurements, replay.
    Tune {
        #[command(subcommand)]
        command: tune::Command,
    },
    /// An optimisation found by experiment: a captured dispatch's exact variants timed by
    /// replay on the card, winners chosen on measured times, verified in the game.
    Autolab {
        #[command(subcommand)]
        command: autolab::Command,
    },
    /// The console ISA's instructions from AMD's machine-readable specification, each
    /// held against every layer of VIper: catalogue, coverage, gaps.
    Verify {
        #[command(subcommand)]
        command: verify::Command,
    },
    /// Verified rewrites over DXIL-level primitives, found by synthesis: campaigns with a
    /// budget, resumable, with a rule registry and a report.
    Synth {
        #[command(subcommand)]
        command: synth::Command,
    },
    /// The autonomous research loop: finds what to work on, runs the lab's tools within a
    /// budget, keeps what it learns in a journal, and plans the hardware work for Codex.
    Research {
        #[command(subcommand)]
        command: research::Command,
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
        /// The installed driver's `amdxc64.dll`, to compile with it and not
        /// with the one RGA picks: passed to RGA as `--offline --amdxc <DLL>`.
        #[arg(long, value_name = "DLL")]
        amdxc: Option<PathBuf>,
        /// One more argument for RGA, as it is, once for each
        /// (`--rga-arg=--debug-layer`).
        #[arg(long = "rga-arg", value_name = "ARG", allow_hyphen_values = true)]
        rga_args: Vec<String>,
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
        Command::Console {
            paths,
            out,
            opcodes: true,
            mnemonics,
            per_program,
            ..
        } => console::opcodes(&paths, &mnemonics, out.as_deref(), per_program),
        Command::Console {
            paths,
            out,
            legacy_constants: true,
            ..
        } => console::legacy_constants(&paths, out.as_deref()),
        Command::Console {
            paths,
            out,
            mode_bits: true,
            ..
        } => modes::mode_bits(&paths, out.as_deref()),
        Command::Console { paths, out, .. } => console::run(&paths, out.as_deref()),
        Command::Translate {
            paths,
            out,
            mut strategies,
            strategies_file,
            emit,
            jobs,
            isolate,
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
                isolate,
            )
        }
        Command::Isa { files, out } => isa::run(&files, out.as_deref()),
        Command::Backend {
            backend:
                Backend::Rga {
                    dir,
                    rga,
                    asic,
                    amdxc,
                    rga_args,
                    rs_bin,
                    out,
                    jobs,
                },
        } => {
            let tool = rga::Tool {
                rga: rga.as_deref(),
                asic: &asic,
                amdxc: amdxc.as_deref(),
                extra: &rga_args,
            };
            rga::run(&dir, &tool, rs_bin.as_deref(), out.as_deref(), jobs)
        }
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
        Command::Cardtimes {
            logs,
            programs,
            min_draws,
            top,
            out,
        } => {
            let shown = cardtimes::Shown {
                named: &programs,
                top,
                min_draws,
            };
            cardtimes::run(&logs, &shown, out.as_deref())
        }
        Command::Calibrate {
            dirs,
            isa_from,
            out,
        } => calibrate::run(&dirs, isa_from.as_deref(), out.as_deref()),
        Command::Results { command } => results::run(command),
        Command::Tune { command } => tune::run_command(command),
        Command::Autolab { command } => autolab::run_command(command),
        Command::Verify { command } => verify::run(command),
        Command::Synth { command } => synth::run_command(command),
        Command::Research { command } => research::run_command(command),
        Command::Worker {
            paths,
            out,
            emit,
            jobs,
        } => translate::worker(&paths, &out, emit, jobs),
    }
}

#[cfg(test)]
mod cli {
    use super::*;

    fn parse(args: &[&str]) -> Command {
        Cli::try_parse_from([&["viper-lab"], args].concat())
            .unwrap()
            .command
    }

    #[test]
    fn arguments_for_rga_pass_as_they_are() {
        let command = parse(&[
            "backend",
            "rga",
            "run",
            "--rga-arg",
            "--debug-layer",
            "--amdxc",
            "amdxc64.dll",
            "--rga-arg=--dxc",
            "--rga-arg",
            "a folder",
        ]);
        let Command::Backend {
            backend: Backend::Rga {
                rga_args, amdxc, ..
            },
        } = command
        else {
            panic!("not the RGA backend");
        };
        assert_eq!(rga_args, ["--debug-layer", "--dxc", "a folder"]);
        assert_eq!(amdxc, Some(PathBuf::from("amdxc64.dll")));
    }

    #[test]
    fn mnemonics_are_for_the_opcode_count() {
        let args = ["console", "dump", "--opcodes", "--mnemonics", "a,b"];
        let Command::Console {
            opcodes, mnemonics, ..
        } = parse(&args)
        else {
            panic!("not console");
        };
        assert!(opcodes);
        assert_eq!(mnemonics, ["a", "b"]);
        let alone = ["viper-lab", "console", "dump", "--mnemonics", "a"];
        assert!(Cli::try_parse_from(alone).is_err());
    }

    #[test]
    fn the_programs_listed_first_are_the_three_heavy_ones_unless_told() {
        let programs = |args: &[&str]| match parse(args) {
            Command::Cardtimes { programs, .. } => programs,
            _ => panic!("not cardtimes"),
        };
        assert_eq!(
            programs(&["cardtimes", "play.log"]),
            ["7a071f906f98311b", "39f0e9aeb156a61c", "6697dff15287e544"]
        );
        let asked = programs(&["cardtimes", "a.log", "b.log", "--programs", "aa,bb"]);
        assert_eq!(asked, ["aa", "bb"]);
    }
}
