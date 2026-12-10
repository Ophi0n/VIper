//! The scheduler. An item is worth its weight in the title × the gain of its kind × the
//! probability that it pays, learned from the journal: a Beta prior per kind (its mean the
//! kind's prior, strength two) updated by the kind's outcomes, and per family a Beta whose
//! prior is the kind's posterior. Items with one action are one execution (`Group`), worth
//! the sum of their items over the action's expected seconds, learned per unit of work.
//!
//! Allocation follows Ansor's task scheduler: a warm-up gives every kind never tried one
//! execution, then the group with the largest expected value per second goes next. The
//! probability carries an upper-confidence bonus per kind (UCB1), so a kind tried little is
//! tried again before the loop settles on what has paid. Interrupted items go first.

use std::collections::BTreeMap;

use serde::Serialize;

use super::item::{Action, Item, Kind, Needs, Runner};
use super::journal::Outcome;

/// Pseudo-outcomes a prior is worth.
pub const STRENGTH: f64 = 2.0;
/// Scale of the exploration bonus.
pub const EXPLORE: f64 = 0.25;
/// The least weight an item has: unused forms still rank, below any used one.
pub const WEIGHT_FLOOR: f64 = 1e-4;

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Stat {
    pub tried: u64,
    pub paid: u64,
    pub seconds: f64,
    pub units: f64,
    pub calls: f64,
}

impl Stat {
    fn add(&mut self, o: &Outcome) {
        self.tried += 1;
        self.paid += u64::from(o.paid);
        self.seconds += o.seconds;
        self.units += o.units;
        self.calls += o.solver_calls as f64;
    }
}

#[derive(Debug, Clone, Default)]
pub struct Learned {
    pub kinds: BTreeMap<Kind, Stat>,
    pub families: BTreeMap<(Kind, String), Stat>,
    pub total: u64,
}

impl Learned {
    pub fn from<'a>(outcomes: impl IntoIterator<Item = &'a Outcome>) -> Learned {
        let mut l = Learned::default();
        for o in outcomes {
            l.add(o);
        }
        l
    }

    pub fn add(&mut self, o: &Outcome) {
        if !o.status.learned() {
            return;
        }
        self.total += 1;
        self.kinds.entry(o.kind).or_default().add(o);
        self.families
            .entry((o.kind, o.family.clone()))
            .or_default()
            .add(o);
    }

    fn kind(&self, k: Kind) -> Stat {
        self.kinds.get(&k).copied().unwrap_or_default()
    }

    /// The kind's posterior mean.
    pub fn p_kind(&self, k: Kind) -> f64 {
        let s = self.kind(k);
        let prior = k.info().prior;
        (STRENGTH * prior + s.paid as f64) / (STRENGTH + s.tried as f64)
    }

    /// The family's posterior mean, its prior the kind's.
    pub fn p(&self, k: Kind, family: &str) -> f64 {
        let s = self
            .families
            .get(&(k, family.to_owned()))
            .copied()
            .unwrap_or_default();
        (STRENGTH * self.p_kind(k) + s.paid as f64) / (STRENGTH + s.tried as f64)
    }

    pub fn bonus(&self, k: Kind) -> f64 {
        let tried = self.kind(k).tried as f64;
        EXPLORE * ((self.total as f64 + 1.0).ln() / (tried + 1.0)).sqrt()
    }

    /// Expected seconds per unit of work: the prior counted as one unit.
    pub fn seconds(&self, k: Kind) -> f64 {
        let s = self.kind(k);
        (k.info().seconds + s.seconds) / (1.0 + s.units)
    }

    pub fn calls(&self, k: Kind) -> f64 {
        let s = self.kind(k);
        (k.info().calls + s.calls) / (1.0 + s.units)
    }

    pub fn tried(&self, k: Kind) -> u64 {
        self.kind(k).tried
    }

    /// What an item is worth, without the exploration bonus.
    pub fn value(&self, item: &Item) -> f64 {
        item.weight.max(WEIGHT_FLOOR) * item.kind.info().gain * self.p(item.kind, &item.family)
    }
}

/// Items one action serves.
#[derive(Debug, Clone)]
pub struct Group {
    pub action: Action,
    pub items: Vec<Item>,
    pub interrupted: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct Score {
    pub value: f64,
    pub seconds: f64,
    pub calls: f64,
    /// Value per second, the exploration bonus included.
    pub rate: f64,
}

pub fn score(l: &Learned, g: &Group) -> Score {
    let units = g.action.units();
    let max = |f: &dyn Fn(Kind) -> f64| g.items.iter().map(|i| f(i.kind)).fold(0.0, f64::max);
    let seconds = max(&|k| l.seconds(k)) * units;
    let calls = max(&|k| l.calls(k)) * units;
    let value: f64 = g
        .items
        .iter()
        .map(|i| {
            let p = (l.p(i.kind, &i.family) + l.bonus(i.kind)).min(1.0);
            i.weight.max(WEIGHT_FLOOR) * i.kind.info().gain * p
        })
        .sum();
    Score {
        value,
        seconds,
        calls,
        rate: value / seconds.max(1.0),
    }
}

/// The loop's own items grouped by action, in the order of their first item's id.
pub fn groups(items: &[Item], interrupted: &[String]) -> Vec<Group> {
    let mut by_action: BTreeMap<String, Group> = BTreeMap::new();
    for item in items
        .iter()
        .filter(|i| i.kind.info().runner == Runner::Loop)
    {
        let key = serde_json::to_string(&item.action).unwrap_or_default();
        let g = by_action.entry(key).or_insert_with(|| Group {
            action: item.action.clone(),
            items: Vec::new(),
            interrupted: false,
        });
        g.interrupted |= interrupted.contains(&item.id);
        g.items.push(item.clone());
    }
    let mut out: Vec<Group> = by_action.into_values().collect();
    out.sort_by(|a, b| a.items[0].id.cmp(&b.items[0].id));
    out
}

/// What is left to spend and to hold.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    pub seconds: f64,
    pub calls: f64,
    pub free: Needs,
    pub z3_cap: usize,
    pub built: bool,
}

fn fits(l: &Learned, g: &Group, room: &Room) -> bool {
    let needs = g.action.needs(room.z3_cap);
    let s = score(l, g);
    needs.z3 <= room.free.z3
        && needs.heavy <= room.free.heavy
        && s.seconds <= room.seconds
        && s.calls <= room.calls
        && (room.built || !g.action.built())
}

/// The next group to launch: interrupted first, then a kind never tried (Ansor's warm-up),
/// then the best value per second; ties to the first id.
pub fn pick(l: &Learned, groups: &[Group], room: &Room) -> Option<usize> {
    let rank = |i: usize| {
        let g = &groups[i];
        let untried = g.items.iter().any(|it| l.tried(it.kind) == 0);
        (g.interrupted, untried, score(l, g).rate)
    };
    let mut best: Option<usize> = None;
    for i in (0..groups.len()).filter(|&i| fits(l, &groups[i], room)) {
        let better = best.is_none_or(|b| {
            let (x, y) = (rank(i), rank(b));
            (x.0, x.1) > (y.0, y.1) || ((x.0, x.1) == (y.0, y.1) && x.2 > y.2)
        });
        if better {
            best = Some(i);
        }
    }
    best
}

/// Whether some group waits only for the build of larp-shader's tests.
pub fn wants_build(l: &Learned, groups: &[Group], room: &Room) -> bool {
    let built = Room {
        built: true,
        ..*room
    };
    groups
        .iter()
        .any(|g| g.action.built() && fits(l, g, &built))
}
