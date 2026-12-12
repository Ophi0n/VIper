//! `viper-probe replay` as `autolab run` calls it: the untimed verdict pass, then the
//! timed processes. Whatever runs it is behind [`Probe`], so that tests stand in for the
//! card.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};

/// What runs `viper-probe`.
pub trait Probe {
    /// `viper-probe` with `args`, what it says written to `log`.
    fn run(&self, args: &[String], log: &Path) -> Result<()>;
}

#[derive(Debug)]
pub(super) struct GpuStopped(PathBuf);

impl std::fmt::Display for GpuStopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "viper-probe stopped after the GPU failed (see {})",
            self.0.display()
        )
    }
}

impl std::error::Error for GpuStopped {}

/// The executable itself, in a process of its own.
pub struct Executable(pub PathBuf);

impl Probe for Executable {
    fn run(&self, args: &[String], log: &Path) -> Result<()> {
        let out = Command::new(&self.0)
            .args(args)
            .output()
            .with_context(|| format!("starting {}", self.0.display()))?;
        let logged = std::fs::write(log, [out.stdout, out.stderr].concat())
            .with_context(|| format!("writing {}", log.display()));
        // viper-probe reserves exit code 3 for a replay stopped by the GPU.
        if out.status.code() == Some(3) {
            let stop = anyhow::Error::new(GpuStopped(log.to_owned()));
            return Err(match logged {
                Ok(()) => stop,
                Err(why) => stop.context(why),
            });
        }
        logged?;
        ensure!(
            out.status.success(),
            "viper-probe {}: {} (see {})",
            args.join(" "),
            out.status,
            log.display()
        );
        Ok(())
    }
}

/// A replay of one package.
pub struct Replay<'a> {
    pub package: &'a Path,
    pub adapter: &'a str,
    pub variants: &'a Path,
    /// The `viper.replay/1` records.
    pub out: &'a Path,
    /// Variants that widen every program run too (`--allow-widen-all`).
    pub widen_all: bool,
    /// Changes translated beside the variants file's (`--translate`).
    pub translate: &'a [String],
    /// Timed, those judged `output-mismatch` too, marked (`--time-differing`).
    pub differing: bool,
}

fn words(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn path(p: &Path) -> String {
    p.display().to_string()
}

impl Replay<'_> {
    /// Each variant judged twice, untimed.
    pub fn verdicts(&self) -> Vec<String> {
        let mut args = words(&["replay"]);
        args.extend([path(self.package), "--adapter".into(), self.adapter.into()]);
        args.extend(["--variants-file".into(), path(self.variants)]);
        for changes in self.translate {
            args.extend(["--translate".into(), changes.clone()]);
        }
        args.extend(["--out".into(), path(self.out)]);
        if self.widen_all {
            args.push("--allow-widen-all".into());
        }
        args
    }

    /// The variants judged again and those `ok` timed with the base's twin, in shuffled
    /// rounds drawn from `seed`; records to `records`.
    pub fn timed(
        &self,
        seed: u64,
        records: &Path,
        mode: &str,
        smoke: bool,
        card_times: Option<&Path>,
        block_limit: Option<u32>,
    ) -> Vec<String> {
        let mut args = self.verdicts();
        args.extend(words(&["--aa", "--time", "--mode", mode, "--seed"]));
        args.extend([seed.to_string(), "--records".into(), path(records)]);
        if smoke {
            args.push("--smoke".into());
        }
        if self.differing {
            args.push("--time-differing".into());
        }
        if let Some(file) = card_times {
            args.extend(["--card-times".into(), path(file)]);
        }
        if let Some(limit) = block_limit {
            args.extend(["--block-limit".into(), limit.to_string()]);
        }
        args
    }
}
