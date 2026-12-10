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

#[derive(Debug)]
pub(crate) enum RunError {
    Other(String),
    GpuStopped(String),
}

impl From<String> for RunError {
    fn from(why: String) -> Self {
        Self::Other(why)
    }
}

impl std::fmt::Display for RunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Other(why) | Self::GpuStopped(why) => f.write_str(why),
        }
    }
}

#[cfg(not(windows))]
fn run(_: cli::Command) -> Result<(), RunError> {
    Err("it needs Windows: the probes run on a D3D12 adapter"
        .to_owned()
        .into())
}

fn check_package(path: &std::path::Path) -> Result<(), RunError> {
    let package = viper_capture::Package::open(path)?;
    if package.manifest.outputs.is_empty() {
        return Err("the package declares no observable output".to_owned().into());
    }
    println!(
        "{} {}: valid package with {} observable output(s)",
        package.manifest.program.hash,
        package.manifest.program.stage,
        package.manifest.outputs.len()
    );
    Ok(())
}

/// The commands that need no GPU, on any system; the others on Windows.
fn dispatch(command: cli::Command) -> Result<(), RunError> {
    match command {
        cli::Command::CheckPackage { package } => check_package(&package),
        cli::Command::Experiments => {
            lab::builtin::names().iter().for_each(|n| println!("{n}"));
            Ok(())
        }
        cli::Command::Experiment(args) if args.plan_only => {
            let spec = lab::builtin::load(&args.spec, args.smoke)?;
            let out = args.out.clone().unwrap_or_else(|| lab::out_dir(&spec.name));
            lab::design::plan_only(spec, &out).map_err(Into::into)
        }
        command => run(command),
    }
}

fn main() -> ExitCode {
    match dispatch(cli::Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("viper-probe: {why}");
            match why {
                // The Autolab process boundary recognizes exit code 3.
                RunError::GpuStopped(_) => ExitCode::from(3),
                RunError::Other(_) => ExitCode::FAILURE,
            }
        }
    }
}
