//! The choice of winners, from the times the replays measured on the card and nothing
//! else. In each timed process every variant is set against the base, round by round:
//! the median of its block in a round over the base's in the same round, B/A the exp of
//! the mean log-ratio, its 95 % interval Student's under ten rounds and a bootstrap from
//! ten (`viper-record`). The A/A twin, a second copy of the base timed in the same
//! rounds, must come out equivalent within δ in every process, or nothing of the program
//! is judged. A winner's verdict is `ok` and, in every process, its interval of B/A lies
//! wholly below 1 − δ, its records never marked `output=differs`. A variant asked for its
//! cost (`--cost-of`) is set against the base alike and never wins: its B/A is the cost
//! of exactness.

use serde_json::Value;
use viper_capture::{Replayed, Verdict};
use viper_record::compare::STUDENT_BELOW;
use viper_record::ratio::{self, Interval, RESAMPLES, bootstrap_log_ratio, student_log_ratio};
use viper_record::rng::SplitMix64;
use viper_record::stats::median;
use viper_record::{Better, Run, Status};

pub const BASE: &str = "base";
pub const TWIN: &str = "aa:base";
pub const LEVEL: f64 = 0.95;
/// The base's counters that set the replay beside the game (`viper-probe replay
/// --card-times`).
pub const CALIBRATION: [&str; 4] = [
    "calibration.card_ms_per_frame",
    "calibration.dispatches_in_frame",
    "calibration.game_ns_per_dispatch",
    "calibration.ratio",
];

/// The records of one timed process and the seed its rounds were drawn from.
pub struct Process {
    pub seed: u64,
    pub runs: Vec<Run>,
}

impl Process {
    fn run(&self, variant: &str) -> Option<&Run> {
        self.runs.iter().find(|r| r.variant.name == variant)
    }
}

/// What a variant came to in one process.
#[derive(Debug, Clone, PartialEq)]
pub struct Timed {
    pub status: Status,
    /// The median nanoseconds a dispatch.
    pub ns: Option<f64>,
    /// B/A against the base, and the rounds it pairs.
    pub ratio: Option<Interval>,
    pub pairs: usize,
    /// Its record is marked `output=differs`: timed for its cost, never an equivalent.
    pub differs: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Judged {
    pub name: String,
    pub settings: Option<String>,
    /// `Options::digest` of the options it was translated under.
    pub settings_digest: Option<String>,
    pub dxil: String,
    pub verdict: Verdict,
    /// The dwords its output differs by from the capture's, for an `output-mismatch`.
    pub differing_dwords: Option<u64>,
    /// In each process; none where it has no record.
    pub processes: Vec<Option<Timed>>,
    pub winner: bool,
    pub why: String,
}

impl Judged {
    /// The highest end of its intervals over the processes: what it gains at least.
    pub fn worst_high(&self) -> Option<f64> {
        let highs = self
            .processes
            .iter()
            .map(|t| Some(t.as_ref()?.ratio.as_ref()?.high));
        highs
            .collect::<Option<Vec<f64>>>()?
            .into_iter()
            .reduce(f64::max)
    }

    /// The highest estimate of B/A over the processes.
    pub fn worst_estimate(&self) -> Option<f64> {
        let estimates = (self.processes.iter()).map(|t| Some(t.as_ref()?.ratio.as_ref()?.estimate));
        estimates
            .collect::<Option<Vec<f64>>>()?
            .into_iter()
            .reduce(f64::max)
    }
}

/// A program's replay judged.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    /// The twin against the base, in each process.
    pub aa: Vec<Timed>,
    pub aa_equivalent: bool,
    pub base_ns: Vec<Option<f64>>,
    /// The base's calibration counters, from the first process that has them.
    pub calibration: Vec<(String, f64)>,
    pub variants: Vec<Judged>,
    /// The variants asked for their cost (`--cost-of`): never winners.
    pub costs: Vec<Judged>,
}

impl Program {
    /// The game's card milliseconds a frame of the program.
    pub fn card_ms(&self) -> Option<f64> {
        let found = self.calibration.iter().find(|(k, _)| k == CALIBRATION[0]);
        found.map(|(_, v)| *v)
    }

    /// The estimated gain in the game of `j`, in card milliseconds a frame: the program's
    /// time there times what the replay saved, at the least saving of the processes.
    pub fn gain_ms(&self, j: &Judged) -> Option<f64> {
        Some(self.card_ms()? * (1.0 - j.worst_estimate()?))
    }

    /// The winner to keep: the one whose intervals end lowest.
    pub fn best(&self) -> Option<&Judged> {
        let high = |j: &Judged| j.worst_high().unwrap_or(f64::INFINITY);
        let winners = self.variants.iter().filter(|j| j.winner);
        winners.min_by(|a, b| high(a).total_cmp(&high(b)))
    }
}

/// A record's samples cut into the blocks of its rounds, a median each. Every timed
/// variant enters at the first round and takes one block a round until it stops, and a
/// round its reference kernel left out is left out of every record: the n-th blocks of
/// two records were timed in the same round.
pub fn blocks(run: &Run) -> Option<Vec<f64>> {
    let block = *run.counters.get("block")? as usize;
    if block == 0 || run.samples.is_empty() || !run.samples.len().is_multiple_of(block) {
        return None;
    }
    Some(run.samples.chunks(block).map(median).collect())
}

/// B/A of the blocks `b` against `a`, paired by round: none under two rounds in common.
pub fn ratio(a: &[f64], b: &[f64], seed: u64) -> Option<Interval> {
    let n = a.len().min(b.len());
    if n < 2 {
        return None;
    }
    let logs: Vec<f64> = (0..n).map(|i| (b[i] / a[i]).ln()).collect();
    if logs.iter().any(|l| !l.is_finite()) {
        return None;
    }
    let interval = if n < STUDENT_BELOW {
        student_log_ratio(&logs, LEVEL)
    } else {
        bootstrap_log_ratio(&logs, RESAMPLES, LEVEL, &mut SplitMix64::new(seed))
    };
    Some(interval)
}

fn measured(run: &Run) -> bool {
    matches!(run.status, Status::Ok | Status::Timeout)
}

/// `run` set against the base's blocks of its process.
fn timed(run: &Run, base: Option<&[f64]>, seed: u64) -> Timed {
    let own = blocks(run).filter(|_| measured(run));
    let ratio = match (base, &own) {
        (Some(a), Some(b)) => ratio(a, b, seed),
        _ => None,
    };
    Timed {
        status: run.status,
        ns: run
            .summary
            .as_ref()
            .map(|s| s.median)
            .filter(|_| measured(run)),
        pairs: own.map_or(0, |b| b.len().min(base.map_or(0, <[f64]>::len))),
        ratio,
        differs: run.conditions.get("output").and_then(Value::as_str) == Some("differs"),
    }
}

fn base_blocks(p: &Process) -> Option<Vec<f64>> {
    p.run(BASE).filter(|r| measured(r)).and_then(blocks)
}

fn untimed(status: Status) -> Timed {
    Timed {
        status,
        ns: None,
        ratio: None,
        pairs: 0,
        differs: false,
    }
}

/// The twin against the base in each process.
fn twins(processes: &[Process]) -> Vec<Timed> {
    let twin = |p: &Process| {
        let base = base_blocks(p);
        match p.run(TWIN) {
            Some(run) => timed(run, base.as_deref(), p.seed),
            None => untimed(Status::Skipped),
        }
    };
    processes.iter().map(twin).collect()
}

fn equivalent(t: &Timed, delta: f64) -> bool {
    let judged = t
        .ratio
        .as_ref()
        .map(|r| ratio::verdict(r, delta, Better::Lower));
    judged == Some(ratio::Verdict::Equivalent)
}

fn interval(r: &Interval) -> String {
    format!("{:.4} [{:.4}, {:.4}]", r.estimate, r.low, r.high)
}

/// Why `processes` do not make a winner of a variant, if they do not.
fn short_of(processes: &[Option<Timed>], delta: f64) -> Option<String> {
    for (n, t) in processes.iter().enumerate() {
        let process = n + 1;
        let Some(t) = t else {
            return Some(format!("process {process}: no record"));
        };
        if t.differs {
            return Some(format!(
                "process {process}: its output differs from the capture's"
            ));
        }
        let Some(r) = &t.ratio else {
            let status = crate::tune::eval::status_name(t.status);
            return Some(format!("process {process}: {status}, no interval"));
        };
        if r.high >= 1.0 - delta {
            return Some(format!(
                "process {process}: B/A {} does not lie below 1 - δ",
                interval(r)
            ));
        }
    }
    None
}

/// `v` in each process, set against the base; none where it has no record.
fn timed_in(v: &Replayed, processes: &[Process]) -> Vec<Option<Timed>> {
    let one = |p: &Process| {
        let base = base_blocks(p);
        p.run(&v.variant)
            .map(|run| timed(run, base.as_deref(), p.seed))
    };
    processes.iter().map(one).collect()
}

fn judged(v: &Replayed, processes: Vec<Option<Timed>>, winner: bool, why: String) -> Judged {
    Judged {
        name: v.variant.clone(),
        settings: v.settings.clone(),
        settings_digest: v.settings_digest.clone(),
        dxil: v.dxil.clone(),
        verdict: v.verdict,
        differing_dwords: v.differing_dwords,
        processes,
        winner,
        why,
    }
}

fn judge_variant(v: &Replayed, processes: &[Process], aa_equivalent: bool, delta: f64) -> Judged {
    let processes = timed_in(v, processes);
    let why = match (v.verdict, aa_equivalent) {
        (Verdict::Ok, false) => {
            Some("the A/A twin is not equivalent within δ in every process".to_owned())
        }
        (Verdict::Ok, true) => short_of(&processes, delta),
        (verdict, _) => Some(format!("verdict {verdict}: never timed")),
    };
    let winner = why.is_none() && !processes.is_empty();
    let why = why.unwrap_or_else(|| "below 1 - δ in every process".to_owned());
    judged(v, processes, winner, why)
}

/// A variant asked for its cost, set against the base: never a winner.
fn judge_cost(v: &Replayed, processes: &[Process]) -> Judged {
    let why = match (v.verdict, v.differing_dwords) {
        (Verdict::OutputMismatch, Some(dwords)) => format!(
            "its output differs from the capture's by {dwords} dwords: its cost, never a winner"
        ),
        (Verdict::Ok, _) => "asked for its cost: never a winner".to_owned(),
        (verdict, _) => format!("verdict {verdict}: never timed"),
    };
    judged(v, timed_in(v, processes), false, why)
}

/// Whether `v` was asked for its cost (`--cost-of`).
pub fn asked_for_cost(v: &Replayed, cost_of: &[String]) -> bool {
    v.settings.as_ref().is_some_and(|s| cost_of.contains(s))
}

/// A program judged from the verdicts of its untimed pass and its timed processes; the
/// variants asked for their cost (`cost_of`) apart.
pub fn judge(
    verdicts: &[Replayed],
    processes: &[Process],
    delta: f64,
    cost_of: &[String],
) -> Program {
    let aa = twins(processes);
    let aa_equivalent = !aa.is_empty() && aa.iter().all(|t| equivalent(t, delta));
    let calibration = (processes.iter())
        .filter_map(|p| p.run(BASE))
        .map(|run| {
            (CALIBRATION.iter())
                .filter_map(|k| Some(((*k).to_owned(), *run.counters.get(*k)?)))
                .collect::<Vec<_>>()
        })
        .find(|found| !found.is_empty())
        .unwrap_or_default();
    let (costs, variants): (Vec<&Replayed>, Vec<&Replayed>) = (verdicts.iter())
        .filter(|v| v.variant != BASE && v.variant != TWIN)
        .partition(|v| asked_for_cost(v, cost_of));
    Program {
        base_ns: (processes.iter())
            .map(|p| {
                p.run(BASE)
                    .and_then(|r| r.summary.as_ref())
                    .map(|s| s.median)
            })
            .collect(),
        aa,
        aa_equivalent,
        calibration,
        variants: (variants.into_iter())
            .map(|v| judge_variant(v, processes, aa_equivalent, delta))
            .collect(),
        costs: (costs.into_iter())
            .map(|v| judge_cost(v, processes))
            .collect(),
    }
}
