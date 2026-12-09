//! `viper-probe`: small compute shaders run on a D3D12 adapter, to decide what VIper
//! cannot settle on paper (`docs/viper/vir-design.md`, section 6). See `README.md`.
//!
//! Windows only where it touches D3D12 (`gpu`, `commands`); the command line, the text
//! formats, the wave-layout predicate and the comparison with the table build and are
//! tested everywhere.

// (elsewhere than on Windows nothing calls what the commands use)
#![cfg_attr(not(windows), allow(dead_code))]

#[cfg(windows)]
mod bench;
mod cli;
#[cfg(windows)]
mod commands;
mod dxc;
#[cfg(windows)]
mod experiment;
#[cfg(test)]
mod fixtures;
#[cfg(windows)]
mod gpu;
#[cfg(all(test, windows))]
mod gpu_tests;
mod lab;
mod layout;
mod replay;
mod semantic;
mod text;

use std::process::ExitCode;

use clap::Parser;

#[cfg(windows)]
use commands::run;

#[cfg(not(windows))]
fn run(_: cli::Command) -> Result<(), String> {
    Err("it needs Windows: the probes run on a D3D12 adapter".to_owned())
}

/// The commands that need no GPU, on any system; the others on Windows.
fn dispatch(command: cli::Command) -> Result<(), String> {
    match command {
        cli::Command::Experiments => {
            lab::builtin::names().iter().for_each(|n| println!("{n}"));
            Ok(())
        }
        cli::Command::Experiment(args) if args.plan_only => {
            let spec = lab::builtin::load(&args.spec, args.smoke)?;
            let out = args.out.clone().unwrap_or_else(|| lab::out_dir(&spec.name));
            lab::design::plan_only(spec, &out)
        }
        command => run(command),
    }
}

fn main() -> ExitCode {
    match dispatch(cli::Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("viper-probe: {why}");
            ExitCode::FAILURE
        }
    }
}
