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
#[cfg(test)]
mod fixtures;
#[cfg(windows)]
mod gpu;
#[cfg(all(test, windows))]
mod gpu_tests;
mod lab;
mod layout;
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

fn main() -> ExitCode {
    match run(cli::Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("viper-probe: {why}");
            ExitCode::FAILURE
        }
    }
}
