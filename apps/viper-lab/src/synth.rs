//! `viper-lab synth`: campaigns of VIper-Synth, the synthesis of verified rewrites over
//! DXIL-level primitives (`crates/viper-synth`, `docs/viper/nuit/synth.md`). A campaign
//! needs z3 and nothing else; it resumes from its journal when run again with the same
//! settings.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use clap::Subcommand;
use viper_synth::campaign::{self, Campaign};
use viper_synth::synth::Settings;

#[derive(Subcommand)]
pub enum Command {
    /// Run a set of problems within a budget: `journal.jsonl`, `rules.jsonl`, `cache.json`,
    /// `report.md` and `report.json` in `--out`.
    Run {
        #[arg(long)]
        out: PathBuf,
        /// `bench`, `bench-dxil`, `viper`, `all`, a family, or an id prefix.
        #[arg(long, default_value = "viper")]
        set: String,
        /// Only these problems (ids or id prefixes), once each.
        #[arg(long = "problem", value_name = "ID")]
        only: Vec<String>,
        /// Seconds for the whole campaign.
        #[arg(long, default_value_t = 1800)]
        budget: u64,
        /// Seconds for one problem at most.
        #[arg(long, default_value_t = 120)]
        per_problem: u64,
        /// Milliseconds for one z3 question at most.
        #[arg(long, default_value_t = 10_000)]
        smt_ms: u64,
        /// Starting inputs of a problem.
        #[arg(long, default_value_t = 96)]
        inputs: usize,
        #[arg(long, default_value_t = 0x5EED)]
        seed: u64,
        /// Also the benchmarks with each pruning switched off, and how far a large size
        /// bound gets within the per-problem budget.
        #[arg(long)]
        ablation: bool,
    },
    /// The problems of a set.
    List {
        #[arg(long, default_value = "all")]
        set: String,
    },
    /// `report.md` and `report.json` again from a campaign's journal.
    Report {
        #[arg(long)]
        out: PathBuf,
    },
    /// The slices of straight-line programs (`in a:f32`, `t = (fadd a b)` lines), normal
    /// and counted: specifications to synthesise, the most frequent first.
    Harvest {
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Operations deep a slice goes at most.
        #[arg(long, default_value_t = 2)]
        depth: usize,
    },
    /// The translator's table of the rules the selection names (`LARP_SYNTH_RULES`), written
    /// from the registry: run from the repository's root.
    Export {
        #[arg(long, default_value = "docs/viper/nuit/synth/rules.jsonl")]
        registry: PathBuf,
        #[arg(long, default_value = "docs/viper/nuit/synth/selection.txt")]
        selection: PathBuf,
        #[arg(long, default_value = "crates/larp-shader/src/emit/synth_rules.rs")]
        out: PathBuf,
    },
}

pub fn run_command(command: Command) -> Result<()> {
    match command {
        Command::Run {
            out,
            set,
            only,
            budget,
            per_problem,
            smt_ms,
            inputs,
            seed,
            ablation,
        } => {
            let settings = Settings {
                budget_ms: per_problem * 1000,
                smt_ms,
                inputs,
                seed,
                ..Settings::default()
            };
            let ran = campaign::run(&Campaign {
                out: out.clone(),
                set,
                only,
                budget_s: budget,
                settings,
                ablation,
            })?;
            println!(
                "{} run, {} resumed from the journal, {} left for a later run, {} new records; {}",
                ran.run,
                ran.resumed,
                ran.left,
                ran.records,
                out.join("report.md").display()
            );
            Ok(())
        }
        Command::List { set } => {
            campaign::list(&set)
                .iter()
                .for_each(|line| println!("{line}"));
            Ok(())
        }
        Command::Report { out } => campaign::report(&out),
        Command::Harvest { files, depth } => harvest(&files, depth),
        Command::Export {
            registry,
            selection,
            out,
        } => export(&registry, &selection, &out),
    }
}

fn export(registry: &Path, selection: &Path, out: &Path) -> Result<()> {
    let records = viper_synth::registry::load(registry)?;
    let text = std::fs::read_to_string(selection)
        .with_context(|| format!("reading {}", selection.display()))?;
    let selected = viper_synth::export::selection(&text)?;
    let table = viper_synth::export::export(&records, &selected)?;
    std::fs::write(out, &table).with_context(|| format!("writing {}", out.display()))?;
    println!("{} rules written to {}", selected.len(), out.display());
    Ok(())
}

fn harvest(files: &[PathBuf], depth: usize) -> Result<()> {
    let mut programs = Vec::new();
    for f in files {
        let text =
            std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))?;
        programs.push(
            viper_synth::harvest::program(&text)
                .map_err(|why| anyhow!("{}: {why}", f.display()))?,
        );
    }
    let slices = viper_synth::harvest::harvest(&programs, depth);
    for s in &slices {
        println!("{}\t{}\t{}", s.count, s.vars, s.spec);
    }
    let cover = |share| viper_synth::harvest::coverage(&slices, share);
    println!(
        "{} distinct slices; {} cover half of the occurrences, {} nine tenths",
        slices.len(),
        cover(0.5),
        cover(0.9)
    );
    Ok(())
}
