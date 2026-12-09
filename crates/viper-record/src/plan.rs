//! Experiment plans: every bench instance under every variant once a round,
//! in an order drawn inside each round from a recorded seed (randomized
//! multiple interleaved trials, Abedi and Brecht), and the journal that
//! lets an interrupted campaign skip what is done.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::rng::SplitMix64;
use crate::schema::{BenchRef, Kind, Plan, Status, Task, TaskDone, Variant};

/// A game campaign has at least this many paired rounds: fewer can never
/// reach p < 0.05 with an exact signed-rank test (2/2⁵ = 0.0625).
pub const GAME_ROUNDS: usize = 6;

/// What a plan is made from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spec {
    pub id: String,
    /// Drawn and recorded in the plan when absent.
    #[serde(default)]
    pub seed: Option<u64>,
    pub kind: Kind,
    pub rounds: usize,
    pub instances: Vec<BenchRef>,
    pub variants: Vec<Variant>,
}

impl Spec {
    fn check(&self) -> Result<()> {
        if self.instances.is_empty() || self.variants.is_empty() {
            bail!("a plan needs a bench instance and a variant at least");
        }
        if self.rounds == 0 {
            bail!("a plan needs a round at least");
        }
        let mut names: Vec<&str> = self.variants.iter().map(|v| v.name.as_str()).collect();
        names.sort_unstable();
        if names.windows(2).any(|w| w[0] == w[1]) {
            bail!("two variants have one name");
        }
        if self.kind == Kind::Game && (self.rounds < GAME_ROUNDS || self.variants.len() < 2) {
            bail!(
                "a game plan compares two variants or more over {GAME_ROUNDS} paired rounds at \
                 least, the whole run being the unit"
            );
        }
        Ok(())
    }

    pub fn plan(&self, seed: u64) -> Result<Plan> {
        self.check()?;
        let mut rng = SplitMix64::new(seed);
        let mut tasks = Vec::new();
        for round in 1..=self.rounds {
            let mut cells: Vec<(&BenchRef, &Variant)> = self
                .instances
                .iter()
                .flat_map(|bench| self.variants.iter().map(move |variant| (bench, variant)))
                .collect();
            rng.shuffle(&mut cells);
            for (bench, variant) in cells {
                tasks.push(Task {
                    position: tasks.len() + 1,
                    round,
                    bench: bench.clone(),
                    variant: variant.name.clone(),
                });
            }
        }
        Ok(Plan {
            id: self.id.clone(),
            seed,
            kind: self.kind,
            rounds: self.rounds,
            instances: self.instances.clone(),
            variants: self.variants.clone(),
            tasks,
        })
    }
}

impl Plan {
    /// Whether the journal says a task needs no new run: done, or not
    /// applicable here. Failed, refused, timed out or invalidated tasks
    /// are run again.
    fn finished(&self, journal: &[TaskDone], task: &Task) -> bool {
        journal.iter().any(|entry| {
            entry.plan == self.id
                && entry.position == task.position
                && matches!(entry.status, Status::Ok | Status::Skipped)
        })
    }

    /// The tasks still to run, in the plan's order.
    pub fn remaining<'a>(&'a self, journal: &[TaskDone]) -> Vec<&'a Task> {
        self.tasks
            .iter()
            .filter(|task| !self.finished(journal, task))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn spec(kind: Kind, rounds: usize, variants: &[&str]) -> Spec {
        let bench = |scene: &str| BenchRef {
            id: "game.frame_ms".to_owned(),
            version: 1,
            params: BTreeMap::from([("scene".to_owned(), scene.into())]),
        };
        Spec {
            id: "campaign".to_owned(),
            seed: None,
            kind,
            rounds,
            instances: vec![bench("city")],
            variants: variants
                .iter()
                .map(|name| Variant {
                    name: (*name).to_owned(),
                    settings: BTreeMap::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn every_round_holds_every_cell_once() {
        let mut spec = spec(Kind::Cpu, 4, &["a", "b", "c"]);
        spec.instances.push(BenchRef {
            id: "cpu.other".to_owned(),
            version: 2,
            params: BTreeMap::new(),
        });
        let plan = spec.plan(5).unwrap();
        assert_eq!(plan.tasks.len(), 4 * 2 * 3);
        for round in 1..=4 {
            let mut cells: Vec<(String, String)> = plan
                .tasks
                .iter()
                .filter(|t| t.round == round)
                .map(|t| (t.bench.instance(), t.variant.clone()))
                .collect();
            cells.sort();
            cells.dedup();
            assert_eq!(cells.len(), 6);
        }
        let positions: Vec<usize> = plan.tasks.iter().map(|t| t.position).collect();
        assert_eq!(positions, (1..=24).collect::<Vec<_>>());
    }

    #[test]
    fn the_seed_decides_the_order_and_the_order_varies_between_rounds() {
        let spec = spec(Kind::Game, 12, &["A", "B"]);
        let order = |seed| -> Vec<String> {
            spec.plan(seed)
                .unwrap()
                .tasks
                .into_iter()
                .map(|t| t.variant)
                .collect()
        };
        assert_eq!(order(9), order(9));
        assert_ne!(order(9), order(10));
        let firsts: Vec<String> = order(9).chunks(2).map(|round| round[0].clone()).collect();
        assert!(firsts.contains(&"A".to_owned()) && firsts.contains(&"B".to_owned()));
    }

    #[test]
    fn a_game_plan_needs_six_paired_rounds() {
        assert!(spec(Kind::Game, 5, &["A", "B"]).plan(1).is_err());
        assert!(spec(Kind::Game, 6, &["A"]).plan(1).is_err());
        assert!(spec(Kind::Game, 6, &["A", "B"]).plan(1).is_ok());
        assert!(spec(Kind::Cpu, 1, &["A", "A"]).plan(1).is_err());
    }

    #[test]
    fn an_interrupted_campaign_resumes_after_what_is_done() {
        let plan = spec(Kind::Game, 6, &["A", "B"]).plan(3).unwrap();
        let entry = |position, status| TaskDone {
            plan: plan.id.clone(),
            position,
            status,
            run_id: None,
            at: None,
            reason: None,
        };
        let mut journal = vec![
            entry(1, Status::Ok),
            entry(2, Status::Skipped),
            entry(3, Status::Refused),
        ];
        journal.push(TaskDone {
            plan: "another".to_owned(),
            ..entry(4, Status::Ok)
        });
        let remaining: Vec<usize> = plan
            .remaining(&journal)
            .iter()
            .map(|t| t.position)
            .collect();
        assert_eq!(remaining, (3..=12).collect::<Vec<_>>());
    }
}
