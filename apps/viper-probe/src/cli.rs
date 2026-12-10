//! The command line.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// The adapter a command runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// The fastest adapter that is no software adapter.
    Hardware,
    Warp,
    /// By its number in `viper-probe adapters`.
    Index(u32),
}

pub fn choice(text: &str) -> Result<Choice, String> {
    match text {
        "hardware" => Ok(Choice::Hardware),
        "warp" => Ok(Choice::Warp),
        index => index.parse().map(Choice::Index).map_err(|_| {
            format!(
                "`{index}` is no adapter: hardware, warp, or a number of `viper-probe adapters`"
            )
        }),
    }
}

/// `NAME=VALUE`, or `NAME` for `NAME=1`.
fn define(text: &str) -> Result<(String, String), String> {
    let (name, value) = text.split_once('=').unwrap_or((text, "1"));
    if name.is_empty() {
        return Err(format!("`{text}` names nothing to define"));
    }
    Ok((name.to_owned(), value.to_owned()))
}

/// `X[,Y[,Z]]` thread groups, each from 1 to 65535 (D3D12's most).
fn groups(text: &str) -> Result<[u32; 3], String> {
    let mut all = [1; 3];
    let given: Vec<&str> = text.split(',').collect();
    if given.len() > 3 {
        return Err(format!("`{text}`: three numbers of groups at most"));
    }
    for (place, number) in all.iter_mut().zip(given) {
        *place = number
            .trim()
            .parse()
            .ok()
            .filter(|n| (1..=65535).contains(n))
            .ok_or(format!("`{number}` is no number of groups from 1 to 65535"))?;
    }
    Ok(all)
}

/// Up to four hexadecimal dwords for `b0`; those not given are zero.
fn constants(text: &str) -> Result<[u32; 4], String> {
    let given = crate::text::dwords(text)?;
    if given.len() > 4 {
        return Err(format!("`{text}`: `b0` holds four dwords"));
    }
    let mut all = [0; 4];
    all[..given.len()].copy_from_slice(&given);
    Ok(all)
}

#[derive(Debug, Parser)]
#[command(
    name = "viper-probe",
    about = "Runs VIper's hardware probes on a D3D12 adapter (Windows)."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// The adapters: name, identifiers, driver, memory, shader model, wave lane counts.
    Adapters,
    /// Compiles an HLSL compute shader with dxc, runs one dispatch, writes `u0` back.
    Run(Run),
    /// Runs a container of the proof of concept (`VIR_EMIT_DUMP`) on its cases.
    RunDxil(RunDxil),
    /// Runs `wave_layout.hlsl` in every variant: are host waves console waves?
    WaveLayout(WaveLayout),
    /// Runs `semantic_probe.hlsl` over the table's rows (`VIR_PROBES_DUMP`).
    Semantic(Semantic),
    /// Checks a capture manifest, its blobs and declared outputs without a GPU.
    CheckPackage {
        /// The package folder containing manifest.json and blobs.
        package: PathBuf,
    },
    /// Replays a captured dispatch package under its translation and variants, judged.
    Replay(crate::replay::Replay),
    /// Runs a GPU experiment: interleaved rounds, timestamps, `viper.run/1` records.
    Experiment(Experiment),
    /// The built-in experiments.
    Experiments,
}

#[derive(Debug, Args)]
pub struct Run {
    /// The HLSL file: constants at `b0`, a raw buffer at `t0`, a writable one at `u0`.
    pub probe: PathBuf,
    #[arg(long, default_value = "hardware", value_parser = choice)]
    pub adapter: Choice,
    #[arg(long = "define", value_name = "NAME=VALUE", value_parser = define)]
    pub defines: Vec<(String, String)>,
    #[arg(long, default_value = "main")]
    pub entry: String,
    #[arg(long, default_value = "cs_6_6")]
    pub profile: String,
    /// Thread groups: X[,Y[,Z]].
    #[arg(long, default_value = "1", value_parser = groups)]
    pub groups: [u32; 3],
    /// The dwords of `t0`, in hexadecimal.
    #[arg(long)]
    pub input: Option<PathBuf>,
    /// The dwords of `b0`: up to four, in hexadecimal, separated by commas.
    #[arg(long, default_value = "0", value_parser = constants)]
    pub constants: [u32; 4],
    /// The size of `u0` in dwords: the shader must not store past it.
    #[arg(long, default_value_t = 4096)]
    pub out_dwords: usize,
    /// Dwords to a line of the output.
    #[arg(long, default_value_t = 1)]
    pub row: usize,
    /// The output file; beside it `.json` (with the adapter and dxc), `.dxil` (the
    /// compiled shader, for RGA) and `.rootsig`. Without it the rows are printed.
    #[arg(long)]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct RunDxil {
    /// A `vir-<program>-<form>-<wave>.compute.dxil`.
    pub container: PathBuf,
    #[arg(long, default_value = "hardware", value_parser = choice)]
    pub adapter: Choice,
    /// The program's `vir-<program>.cases.txt`.
    #[arg(long)]
    pub cases: PathBuf,
    /// The read-back of every case, 64 dwords a line; beside it `.json` and `.rootsig`.
    #[arg(long)]
    pub out: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct WaveLayout {
    #[arg(long, default_value = "hardware", value_parser = choice)]
    pub adapter: Choice,
    /// The folder of the compiled variants, the read-backs and `wave-layout.json`.
    #[arg(long, default_value = "viper-probe-out")]
    pub out: PathBuf,
}

#[derive(Debug, Args)]
pub struct Semantic {
    #[arg(long, default_value = "hardware", value_parser = choice)]
    pub adapter: Choice,
    /// What `VIR_PROBES_DUMP=1 cargo test -p larp-shader the_probes_cover_the_table -- --nocapture` printed.
    #[arg(long)]
    pub rows: PathBuf,
    /// The folder of the compiled variants, `semantic-results.txt` and `semantic.json`.
    #[arg(long, default_value = "viper-probe-out")]
    pub out: PathBuf,
}

pub fn clock(text: &str) -> Result<String, String> {
    match text {
        "normal" | "dev-stable" => Ok(text.to_owned()),
        _ => Err(format!("`{text}` is no clock mode: normal or dev-stable")),
    }
}

#[derive(Debug, Args)]
pub struct Experiment {
    /// A spec file, or a built-in experiment by name or prefix (`L2`; `experiments` lists them).
    pub spec: String,
    #[arg(long, default_value = "hardware", value_parser = choice)]
    pub adapter: Choice,
    /// The folder of the records, the kernels and RGA's files (`viper-lab-out/<experiment>`).
    #[arg(long)]
    pub out: Option<PathBuf>,
    /// Tiny sizes and a few samples: the plumbing, on a software adapter; no time to read.
    #[arg(long)]
    pub smoke: bool,
    /// Writes the plan and the kernels and runs nothing (any system).
    #[arg(long)]
    pub plan_only: bool,
    /// Radeon GPU Analyzer: every kernel's machine code is checked before it is timed.
    #[arg(long)]
    pub rga: Option<PathBuf>,
    /// The target RGA compiles for.
    #[arg(long, default_value = "gfx1031")]
    pub asic: String,
    /// The `amdxc64.dll` RGA compiles with (`--offline --amdxc`), else its own choice.
    #[arg(long)]
    pub amdxc: Option<PathBuf>,
    /// `normal` (recorded, not set) or `dev-stable` (SetStablePowerState, developer mode only).
    #[arg(long, default_value = "normal", value_parser = clock)]
    pub clock: String,
    /// KEY=VALUE written in every record's conditions (`clocks=rdp-stable`, `chill=off`).
    #[arg(long = "condition", value_name = "KEY=VALUE", value_parser = define)]
    pub conditions: Vec<(String, String)>,
    /// The seed of the rounds' order, in place of the spec's.
    #[arg(long)]
    pub seed: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Command, String> {
        Cli::try_parse_from(line.split(' '))
            .map(|cli| cli.command)
            .map_err(|e| e.to_string())
    }

    #[test]
    fn a_run_is_read_with_its_defaults() {
        let Ok(Command::Run(run)) = parse("viper-probe run probe.hlsl") else {
            panic!("a run")
        };
        assert_eq!(
            (run.adapter, run.entry.as_str(), run.profile.as_str()),
            (Choice::Hardware, "main", "cs_6_6")
        );
        assert_eq!(
            (run.groups, run.constants, run.out_dwords, run.row),
            ([1, 1, 1], [0; 4], 4096, 1)
        );
        assert!(run.defines.is_empty() && run.input.is_none() && run.out.is_none());
    }

    #[test]
    fn a_run_is_read_with_every_option() {
        let line = "viper-probe run p.hlsl --adapter warp --define WAVE=64 --define DIVERGE --entry cs --profile cs_6_0 --groups 5,3 --input in.txt --constants 5,0x10 --out-dwords 96 --row 12 --out r.txt";
        let Ok(Command::Run(run)) = parse(line) else {
            panic!("a run")
        };
        assert_eq!(run.adapter, Choice::Warp);
        assert_eq!(
            run.defines,
            [
                ("WAVE".to_owned(), "64".to_owned()),
                ("DIVERGE".to_owned(), "1".to_owned())
            ]
        );
        assert_eq!(
            (
                run.entry.as_str(),
                run.profile.as_str(),
                run.groups,
                run.constants
            ),
            ("cs", "cs_6_0", [5, 3, 1], [5, 16, 0, 0])
        );
        assert_eq!(
            (run.out_dwords, run.row, run.input, run.out),
            (96, 12, Some("in.txt".into()), Some("r.txt".into()))
        );
    }

    #[test]
    fn what_cannot_be_run_is_refused_with_its_reason() {
        for (line, reason) in [
            ("viper-probe run p.hlsl --adapter fast", "is no adapter"),
            ("viper-probe run p.hlsl --groups 0", "from 1 to 65535"),
            ("viper-probe run p.hlsl --groups 1,2,3,4", "three numbers"),
            (
                "viper-probe run p.hlsl --constants 1,2,3,4,5",
                "four dwords",
            ),
            ("viper-probe run p.hlsl --constants xyz", "hexadecimal"),
            ("viper-probe run p.hlsl --define =1", "names nothing"),
            ("viper-probe semantic", "--rows"),
            ("viper-probe run-dxil c.dxil", "--cases"),
        ] {
            assert!(parse(line).is_err_and(|e| e.contains(reason)), "{line}");
        }
    }

    #[test]
    fn the_other_commands_are_read() {
        assert!(matches!(
            parse("viper-probe adapters"),
            Ok(Command::Adapters)
        ));
        let Ok(Command::WaveLayout(layout)) = parse("viper-probe wave-layout --adapter 1") else {
            panic!("wave-layout")
        };
        assert_eq!(
            (layout.adapter, layout.out),
            (Choice::Index(1), "viper-probe-out".into())
        );
        let Ok(Command::Semantic(semantic)) =
            parse("viper-probe semantic --rows expected.txt --out results")
        else {
            panic!("semantic")
        };
        assert_eq!(
            (semantic.adapter, semantic.rows, semantic.out),
            (Choice::Hardware, "expected.txt".into(), "results".into())
        );
        let Ok(Command::Experiment(e)) = parse(
            "viper-probe experiment L2 --adapter warp --smoke --rga rga.exe --amdxc a.dll --clock dev-stable --condition clocks=rdp-stable --condition chill=off --seed 9 --out o",
        ) else {
            panic!("experiment")
        };
        assert_eq!(
            (e.spec.as_str(), e.adapter, e.smoke, e.plan_only),
            ("L2", Choice::Warp, true, false)
        );
        assert_eq!(
            (e.rga, e.amdxc, e.asic.as_str()),
            (Some("rga.exe".into()), Some("a.dll".into()), "gfx1031")
        );
        assert_eq!(
            (e.clock.as_str(), e.seed, e.out),
            ("dev-stable", Some(9), Some("o".into()))
        );
        assert_eq!(e.conditions[1], ("chill".to_owned(), "off".to_owned()));
        assert!(
            parse("viper-probe experiment L2 --clock peak")
                .is_err_and(|e| e.contains("no clock mode"))
        );
        assert!(matches!(
            parse("viper-probe experiments"),
            Ok(Command::Experiments)
        ));
        let Ok(Command::RunDxil(run)) = parse(
            "viper-probe run-dxil vir-eligible-wave-any.compute.dxil --cases vir-eligible.cases.txt --adapter warp",
        ) else {
            panic!("run-dxil")
        };
        assert_eq!(
            (run.adapter, run.cases, run.out),
            (Choice::Warp, "vir-eligible.cases.txt".into(), None)
        );
    }
}
