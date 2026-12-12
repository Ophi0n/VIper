//! The strategies that choose which points of one program to evaluate at one
//! fidelity. Each starts with `base`; a discovery is a feasible point of an output
//! (a DXIL, at L2 an ISA) not seen before for the program. Low fidelities never rank
//! points: a strategy only learns which outputs exist.
//!
//! - exhaustive: `base`, then each switch moved alone (the sensitivity pass), then the
//!   rest; pruned, a switch none of whose single moves changed the output is left at
//!   its default (a switch inert alone can act in a combination: `--full` keeps all);
//! - random: `base`, then points drawn uniformly without replacement, the baseline
//!   every adaptive strategy is judged against;
//! - bandit: OpenTuner's AUC bandit over three techniques (a random point, one switch
//!   of the latest discovery moved, the next single move), credited by discoveries.

use std::collections::{HashMap, HashSet, VecDeque};

use clap::ValueEnum;
use viper_record::rng::SplitMix64;

use super::eval::{Fidelity, Outcome};
use super::space::Space;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Strategy {
    Exhaustive,
    Random,
    Bandit,
}

impl Strategy {
    pub fn name(self) -> &'static str {
        match self {
            Strategy::Exhaustive => "exhaustive",
            Strategy::Random => "random",
            Strategy::Bandit => "bandit",
        }
    }
}

/// The points evaluated, in order, and what each gave.
pub type Trail = Vec<(usize, Outcome)>;

pub struct Search<'a> {
    pub space: &'a Space,
    pub fidelity: Fidelity,
    /// Evaluations at most.
    pub budget: usize,
    /// Exhaustive: leave out the switches the sensitivity pass found inert.
    pub prune: bool,
    pub seed: u64,
}

/// The bandit's techniques.
const TECHNIQUES: usize = 3;
const RANDOM: usize = 0;
const MUTATE: usize = 1;
const SINGLE: usize = 2;
/// OpenTuner's exploration constant and window.
const C: f64 = 0.05;
const WINDOW: usize = 500;

impl Search<'_> {
    /// `strategy` over the program `eval` evaluates; `eval` gives `None` once the
    /// run's limits are reached, which ends the search.
    pub fn run(&self, strategy: Strategy, eval: &mut dyn FnMut(usize) -> Option<Outcome>) -> Trail {
        match strategy {
            Strategy::Exhaustive => self.exhaustive(eval),
            Strategy::Random => self.random(eval),
            Strategy::Bandit => self.bandit(eval),
        }
    }

    /// Evaluates `points` in order into `trail`; false once stopped.
    fn walk(
        &self,
        trail: &mut Trail,
        points: &[usize],
        eval: &mut dyn FnMut(usize) -> Option<Outcome>,
    ) -> bool {
        for &point in points {
            if trail.len() >= self.budget {
                return false;
            }
            let Some(outcome) = eval(point) else {
                return false;
            };
            trail.push((point, outcome));
        }
        true
    }

    fn exhaustive(&self, eval: &mut dyn FnMut(usize) -> Option<Outcome>) -> Trail {
        let mut trail = Trail::new();
        let first: Vec<usize> = std::iter::once(0).chain(self.space.singles()).collect();
        if !self.walk(&mut trail, &first, eval) {
            return trail;
        }
        let effective = effective(self.space, &trail, self.fidelity);
        let rest: Vec<usize> = (0..self.space.points.len())
            .filter(|n| !first.contains(n))
            .filter(|&n| {
                let moved = self.space.changed(&self.space.points[n]);
                !self.prune || moved.iter().all(|d| effective.contains(d))
            })
            .collect();
        self.walk(&mut trail, &rest, eval);
        trail
    }

    fn random(&self, eval: &mut dyn FnMut(usize) -> Option<Outcome>) -> Trail {
        let mut rest: Vec<usize> = (1..self.space.points.len()).collect();
        SplitMix64::new(self.seed).shuffle(&mut rest);
        let mut trail = Trail::new();
        self.walk(&mut trail, &[[0].as_slice(), &rest].concat(), eval);
        trail
    }

    fn bandit(&self, eval: &mut dyn FnMut(usize) -> Option<Outcome>) -> Trail {
        let mut b = Bandit::new(self.space, self.seed);
        let mut trail = Trail::new();
        let mut technique = SINGLE;
        let mut point = 0;
        while trail.len() < self.budget {
            let Some(outcome) = eval(point) else { break };
            let new = outcome.feasible() && b.seen.insert(outcome.class(self.fidelity));
            if new {
                b.discoveries.push(point);
            }
            b.tried[point] = true;
            if !trail.is_empty() {
                b.history.push_back((technique, new));
                if b.history.len() > WINDOW {
                    b.history.pop_front();
                }
            }
            trail.push((point, outcome));
            technique = b.choose();
            match b.propose(technique) {
                Some(next) => point = next,
                None => break,
            }
        }
        trail
    }
}

/// The dimensions a single move of which changed the output of `base` (the first of
/// `trail`).
pub fn effective(space: &Space, trail: &Trail, fidelity: Fidelity) -> HashSet<usize> {
    let Some((_, base)) = trail.first() else {
        return HashSet::new();
    };
    let base = base.class(fidelity);
    trail
        .iter()
        .filter(|(_, o)| o.class(fidelity) != base)
        .filter_map(|(n, _)| match space.changed(&space.points[*n])[..] {
            [d] => Some(d),
            _ => None,
        })
        .collect()
}

struct Bandit<'a> {
    space: &'a Space,
    index: HashMap<&'a [usize], usize>,
    singles: Vec<usize>,
    tried: Vec<bool>,
    seen: HashSet<String>,
    discoveries: Vec<usize>,
    history: VecDeque<(usize, bool)>,
    rng: SplitMix64,
}

impl<'a> Bandit<'a> {
    fn new(space: &'a Space, seed: u64) -> Bandit<'a> {
        Bandit {
            space,
            index: (0..space.points.len())
                .map(|n| (space.points[n].as_slice(), n))
                .collect(),
            singles: space.singles(),
            tried: vec![false; space.points.len()],
            seen: HashSet::new(),
            discoveries: Vec::new(),
            history: VecDeque::new(),
            rng: SplitMix64::new(seed),
        }
    }

    /// argmax of AUC + C √(2 ln |H| / H_t), a technique never used first.
    fn choose(&self) -> usize {
        let score = |t: usize| {
            let used: Vec<bool> = self
                .history
                .iter()
                .filter(|(u, _)| *u == t)
                .map(|(_, new)| *new)
                .collect();
            if used.is_empty() {
                return f64::INFINITY;
            }
            let k = used.len() as f64;
            let auc: f64 = used
                .iter()
                .enumerate()
                .map(|(i, &new)| (i + 1) as f64 * f64::from(u8::from(new)))
                .sum();
            let auc = auc / (k * (k + 1.0) / 2.0);
            auc + C * (2.0 * (self.history.len() as f64).ln() / k).sqrt()
        };
        (0..TECHNIQUES)
            .max_by(|&a, &b| score(a).total_cmp(&score(b)).then(b.cmp(&a)))
            .unwrap_or(RANDOM)
    }

    fn untried(&self) -> Vec<usize> {
        (0..self.tried.len()).filter(|&n| !self.tried[n]).collect()
    }

    fn pick(&mut self, from: &[usize]) -> Option<usize> {
        (!from.is_empty()).then(|| from[self.rng.below(from.len())])
    }

    /// One switch of the latest discovery moved, untried.
    fn mutation(&mut self) -> Option<usize> {
        let &from = self.discoveries.last()?;
        let point = &self.space.points[from];
        let mut near = Vec::new();
        for d in 0..point.len() {
            for v in 0..self.space.dims[d].values.len() {
                let mut moved = point.clone();
                moved[d] = v;
                let found = self.index.get(moved.as_slice()).copied();
                near.extend(found.filter(|&n| !self.tried[n]));
            }
        }
        self.pick(&near)
    }

    fn propose(&mut self, technique: usize) -> Option<usize> {
        let proposed = match technique {
            MUTATE => self.mutation(),
            SINGLE => self.singles.iter().copied().find(|&n| !self.tried[n]),
            _ => None,
        };
        proposed.or_else(|| {
            let untried = self.untried();
            self.pick(&untried)
        })
    }
}
