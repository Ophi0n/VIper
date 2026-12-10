//! `viper-lab synth`: campaigns of VIper-Synth, the synthesis of verified rewrites over
//! DXIL-level primitives (`crates/viper-synth`, `docs/viper/nuit/synth.md`). A campaign
//! needs z3 and nothing else; it resumes from its journal when run again with the same
//! settings.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use clap::Subcommand;
use larp_shader::emit::{SYNTH_RULES, SynthRule};
use larp_shader::gfx10;
use viper_synth::campaign::{self, Campaign};
use viper_synth::synth::Settings;

use crate::json::Json;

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
    /// Where the translator's rules would apply in the console programs of a dump (files or
    /// folders): sites by rule and by program, the most first; `applies.json` in `--out`.
    Applies {
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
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
        Command::Applies { paths, out } => applies(&paths, out.as_deref()),
    }
}

/// A program of a dump and its sites, a count for each rule of [`SYNTH_RULES`].
pub struct Sites {
    pub program: String,
    pub sites: Vec<u64>,
}

/// The sites of each program under `paths`: its instructions a rule takes, every rule's
/// source being one whole instruction over every input. Programs the decoder refuses are
/// counted apart.
pub fn sites(paths: &[PathBuf]) -> Result<(Vec<Sites>, u64)> {
    let (mut found, mut undecoded) = (Vec::new(), 0);
    for p in crate::dump::programs(paths)? {
        let Ok(code) = gfx10::decode(&p.native.code) else {
            undecoded += 1;
            continue;
        };
        let names: Vec<&str> = code.iter().filter_map(|i| i.name()).collect();
        let sites = SYNTH_RULES
            .iter()
            .map(|r| names.iter().filter(|n| r.opcodes.contains(n)).count() as u64)
            .collect();
        found.push(Sites {
            program: p.key,
            sites,
        });
    }
    found.sort_by_key(|s| (std::cmp::Reverse(s.sites.iter().sum::<u64>()), s.program.clone()));
    Ok((found, undecoded))
}

fn applies(paths: &[PathBuf], out: Option<&Path>) -> Result<()> {
    let (found, undecoded) = sites(paths)?;
    let total = |k: usize| found.iter().map(|s| s.sites[k]).sum::<u64>();
    let reached = |k: usize| found.iter().filter(|s| s.sites[k] > 0).count() as u64;
    println!(
        "{} programs decoded, {undecoded} not; rules of LARP_SYNTH_RULES, each over every input",
        found.len()
    );
    println!("{:<20} {:<7} {:<28} {:>8} {:>9}", "rule", "family", "opcodes", "sites", "programs");
    for (k, r) in SYNTH_RULES.iter().enumerate() {
        let opcodes = r.opcodes.join(" ");
        println!("{:<20} {:<7} {opcodes:<28} {:>8} {:>9}", r.id, r.family, total(k), reached(k));
    }
    println!("\n{:<28} {:>6}  sites by family", "program", "sites");
    for s in found.iter().filter(|s| s.sites.iter().any(|&n| n > 0)) {
        println!("{:<28} {:>6}  {}", s.program, s.sites.iter().sum::<u64>(), by_family(&s.sites));
    }
    let Some(out) = out else { return Ok(()) };
    let rule = |(k, r): (usize, &SynthRule)| {
        Json::obj([
            ("id", Json::from(r.id)),
            ("family", Json::from(r.family)),
            ("opcodes", Json::Arr(r.opcodes.iter().map(|o| Json::from(*o)).collect())),
            ("sites", Json::from(total(k))),
            ("programs", Json::from(reached(k))),
        ])
    };
    let program = |s: &Sites| {
        let by_rule = SYNTH_RULES.iter().zip(&s.sites).filter(|(_, n)| **n > 0);
        Json::obj([
            ("program", Json::from(s.program.as_str())),
            ("sites", Json::from(s.sites.iter().sum::<u64>())),
            ("rules", Json::obj(by_rule.map(|(r, n)| (r.id, Json::from(*n))))),
        ])
    };
    let doc = Json::obj([
        ("kind", Json::from("synth.applies")),
        ("not_decoded", Json::from(undecoded)),
        ("rules", Json::Arr(SYNTH_RULES.iter().enumerate().map(rule).collect())),
        ("programs", Json::Arr(found.iter().filter(|s| s.sites.iter().any(|&n| n > 0)).map(program).collect())),
    ]);
    std::fs::create_dir_all(out)?;
    let path = out.join("applies.json");
    std::fs::write(&path, doc.write()).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

/// `family=n` for each family with sites, in the order of the rules.
fn by_family(sites: &[u64]) -> String {
    let mut counts: Vec<(&str, u64)> = Vec::new();
    for (r, &n) in SYNTH_RULES.iter().zip(sites) {
        match counts.iter_mut().find(|(f, _)| *f == r.family) {
            Some((_, m)) => *m += n,
            None => counts.push((r.family, n)),
        }
    }
    let shown: Vec<String> = counts.iter().filter(|(_, n)| *n > 0).map(|(f, n)| format!("{f}={n}")).collect();
    shown.join(" ")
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
