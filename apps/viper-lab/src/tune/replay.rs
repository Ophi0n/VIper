//! Replay: each strategy run again over programs whose every point the journal
//! holds, the table answering in place of the translator, so that strategies compare
//! on the same results at no cost (Kernel Tuner's simulation mode). A strategy's score
//! at a budget is the share of a program's distinct outputs it found (at L2, also of
//! its Pareto front), averaged over seeds and programs, the held-out programs apart:
//! a strategy is chosen on the others and confirmed on them. An adaptive strategy is
//! worth using only where it beats random on both.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use super::eval::{Fidelity, Outcome};
use super::journal::Journal;
use super::rank::{self, State};
use super::search::{Search, Strategy};
use super::space::Space;
use super::{SpaceArgs, holdout, space_of, weights};
use crate::json::Json;

/// The share of outputs by which a strategy must find more than random, on both sets,
/// to beat it: the means over seeds move by about that much.
const BEATS: f64 = 0.02;

#[derive(Args)]
pub struct ReplayArgs {
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    space: SpaceArgs,
    /// l1 (distinct DXILs) or l2 (distinct ISAs and the front).
    #[arg(long, value_enum, default_value = "l1")]
    fidelity: Fidelity,
    #[arg(long, value_delimiter = ',', default_value = "2,4,8,16")]
    budgets: Vec<usize>,
    #[arg(long, default_value_t = 20)]
    seeds: u64,
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        default_value = "exhaustive,random,bandit"
    )]
    strategies: Vec<Strategy>,
    #[arg(long = "card-times", value_name = "LOG")]
    card_times: Vec<PathBuf>,
    #[arg(long, default_value_t = 5)]
    hold_out: u64,
    /// Exhaustive: every point, the switches found inert alone too.
    #[arg(long)]
    full: bool,
}

/// A program's whole table at the replay's fidelity, by point; its distinct outputs;
/// the ISAs of its front.
pub struct Table {
    pub outcomes: Vec<Outcome>,
    pub classes: BTreeSet<String>,
    pub front: BTreeSet<String>,
}

/// The table of a program, if the journal holds every point of it (at L2, the ISA of
/// every feasible point too).
pub fn table(
    space: &Space,
    tried: &BTreeMap<usize, Outcome>,
    isa: &HashMap<String, Outcome>,
    fidelity: Fidelity,
) -> Option<Table> {
    let at = |n: usize| -> Option<Outcome> {
        let t = tried.get(&n)?;
        if fidelity != Fidelity::L2 || !t.feasible() {
            return Some(t.clone());
        }
        let mut compiled = isa.get(t.dxil.as_deref()?)?.clone();
        compiled.dxil = t.dxil.clone();
        Some(compiled)
    };
    let outcomes: Vec<Outcome> = (0..space.points.len()).map(at).collect::<Option<_>>()?;
    let classes = outcomes
        .iter()
        .filter(|o| o.feasible())
        .map(|o| o.class(fidelity))
        .collect();
    let front = match fidelity {
        Fidelity::L2 => rank::candidates(space, tried, isa, 0.0)
            .into_iter()
            .filter(|c| c.state == State::Front)
            .filter_map(|c| c.isa?.isa)
            .collect(),
        _ => BTreeSet::new(),
    };
    Some(Table {
        outcomes,
        classes,
        front,
    })
}

/// The shares found by `strategy` at each budget: of the outputs, of the front.
pub fn score(
    space: &Space,
    t: &Table,
    strategy: Strategy,
    budgets: &[usize],
    seed: u64,
    fidelity: Fidelity,
    prune: bool,
) -> Vec<[f64; 2]> {
    let search = Search {
        space,
        fidelity,
        budget: budgets.iter().copied().max().unwrap_or(0),
        prune,
        seed,
    };
    let trail = search.run(strategy, &mut |n| Some(t.outcomes[n].clone()));
    budgets
        .iter()
        .map(|&b| {
            let seen: BTreeSet<String> = trail[..b.min(trail.len())]
                .iter()
                .filter(|(_, o)| o.feasible())
                .map(|(_, o)| o.class(fidelity))
                .collect();
            let share = |of: &BTreeSet<String>| {
                if of.is_empty() {
                    return 1.0;
                }
                of.intersection(&seen).count() as f64 / of.len() as f64
            };
            [share(&t.classes), share(&t.front)]
        })
        .collect()
}

pub fn run(args: &ReplayArgs) -> Result<()> {
    let (space, _, digests) = space_of(&args.space);
    let journal = Journal::open(&args.out)?;
    let known = rank::known(&journal.entries(), &digests);
    let weights = weights(&args.card_times)?;
    let split = holdout::split(&holdout::read(&args.out)?, &weights, args.hold_out);
    let tables: Vec<(bool, Table)> = known
        .programs
        .iter()
        .filter_map(|(k, tried)| {
            Some((
                split.held_out.contains(k),
                table(&space, tried, &known.isa, args.fidelity)?,
            ))
        })
        .collect();
    let left = known.programs.len() - tables.len();
    let mut md = format!(
        "# Replay at {}\n\n{} programs with a complete table ({} held out), {left} left out for an incomplete one; \
         {} seeds. Share of a program's distinct outputs found{}, mean over programs and seeds.\n\n\
         Successive halving across fidelities is no strategy of one rung: at one fidelity it is random with \
         the deduplication every strategy has; its promotions (L1 to L2, L2 to the game) are judged with L3 \
         results only.\n\n| strategy | budget | outputs found | held out{} |\n|---|---:|---:|---:{}|\n",
        args.fidelity.name(),
        tables.len(),
        tables.iter().filter(|(h, _)| *h).count(),
        args.seeds,
        if args.fidelity == Fidelity::L2 {
            " and of the front"
        } else {
            ""
        },
        if args.fidelity == Fidelity::L2 {
            " | front | front held out"
        } else {
            ""
        },
        if args.fidelity == Fidelity::L2 {
            "---:|---:|"
        } else {
            ""
        },
    );
    let mut means: BTreeMap<(&str, usize), [f64; 4]> = BTreeMap::new();
    let mut rows = Vec::new();
    for &strategy in &args.strategies {
        let mut sums = vec![[0.0; 4]; args.budgets.len()];
        let mut counts = [0.0f64; 2];
        for (held, t) in &tables {
            counts[usize::from(*held)] += 1.0;
            for seed in 1..=args.seeds {
                let found = score(
                    &space,
                    t,
                    strategy,
                    &args.budgets,
                    seed,
                    args.fidelity,
                    !args.full,
                );
                for (sum, [outputs, front]) in sums.iter_mut().zip(found) {
                    let at = usize::from(*held);
                    sum[at] += outputs / args.seeds as f64;
                    sum[2 + at] += front / args.seeds as f64;
                }
            }
        }
        for (b, sum) in args.budgets.iter().zip(&sums) {
            let mean = |n: usize| sum[n] / counts[n % 2].max(1.0);
            let row = [mean(0), mean(1), mean(2), mean(3)];
            means.insert((strategy.name(), *b), row);
            let front = if args.fidelity == Fidelity::L2 {
                format!(" {:.3} | {:.3} |", row[2], row[3])
            } else {
                String::new()
            };
            writeln!(
                md,
                "| {} | {b} | {:.3} | {:.3} |{front}",
                strategy.name(),
                row[0],
                row[1]
            )
            .unwrap();
            rows.push(Json::obj([
                ("strategy", Json::from(strategy.name())),
                ("budget", Json::from(*b as u64)),
                ("outputs", Json::from(row[0])),
                ("outputs_held_out", Json::from(row[1])),
                ("front", Json::from(row[2])),
                ("front_held_out", Json::from(row[3])),
            ]));
        }
    }
    writeln!(md, "\n## The bandit against random\n\nIt beats random where it finds more by over {BEATS} of the outputs on both sets.\n").unwrap();
    for &b in &args.budgets {
        let (Some(bandit), Some(random)) = (means.get(&("bandit", b)), means.get(&("random", b)))
        else {
            continue;
        };
        let beats = bandit[0] > random[0] + BEATS && bandit[1] > random[1] + BEATS;
        writeln!(
            md,
            "- budget {b}: {:+.3} on the programs not held out, {:+.3} on the held-out ones: {}",
            bandit[0] - random[0],
            bandit[1] - random[1],
            if beats {
                "beats random"
            } else {
                "does not beat random: keep random"
            }
        )
        .unwrap();
    }
    print!("{md}");
    std::fs::write(args.out.join("replay.md"), &md)?;
    std::fs::write(
        args.out.join("replay.json"),
        Json::obj([("rows", Json::Arr(rows))]).write(),
    )?;
    Ok(())
}
