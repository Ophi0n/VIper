//! The loop proper: groups launched as the scheduler picks them, as many at once as the
//! slots, the z3 processes (four at most) and the heavy `cargo test` processes (one) allow,
//! within the wall time and the solver calls of the budget. Every item gets a start line
//! before its action runs and an outcome line when it ends; the priors learn from each
//! outcome as it comes, so the next pick already knows it.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Result;

use super::execute::{Ran, paid};
use super::item::{Action, Item, Needs};
use super::journal::{Event, Journal, Outcome, Status, now};
use super::schedule::{self, Group, Learned, Room};

pub type Runner<'a> = &'a (dyn Fn(&Action, Duration, u64) -> Ran + Sync);

pub struct Caps {
    pub z3: usize,
    pub heavy: usize,
    pub jobs: usize,
}

/// A group that ran, and its outcome.
pub struct Done {
    pub group: Group,
    pub ran: Ran,
}

pub struct Engine<'a> {
    pub runner: Runner<'a>,
    pub journal: &'a mut Journal,
    pub learned: Learned,
    pub session: String,
    pub deadline: Instant,
    /// Solver calls left, those of the running groups held back.
    pub calls: f64,
    pub caps: Caps,
    /// Whether larp-shader's tests are built: not tried, built, or failed.
    pub built: Option<bool>,
    pub build: Option<Item>,
    pub done: Vec<Done>,
}

fn left(deadline: Instant) -> f64 {
    deadline
        .saturating_duration_since(Instant::now())
        .as_secs_f64()
}

/// A process may run three times its expected time, at least a minute, never past the end
/// of the budget.
fn timeout(expected: f64, deadline: Instant) -> Duration {
    let wanted = (3.0 * expected).max(60.0);
    Duration::from_secs_f64(wanted.min(left(deadline)).max(1.0))
}

impl Engine<'_> {
    fn room(&self, free: Needs) -> Room {
        Room {
            seconds: left(self.deadline),
            calls: self.calls,
            free,
            z3_cap: self.caps.z3,
            built: self.built == Some(true),
        }
    }

    /// The next group to launch: the build first when a group waits for it.
    fn next(&self, pending: &mut Vec<Group>, free: Needs) -> Option<Group> {
        let room = self.room(free);
        if self.built.is_none()
            && let Some(build) = &self.build
            && free.heavy > 0
            && schedule::wants_build(&self.learned, pending, &room)
        {
            return Some(Group {
                action: Action::Build,
                items: vec![build.clone()],
                interrupted: false,
            });
        }
        let at = schedule::pick(&self.learned, pending, &room)?;
        Some(pending.remove(at))
    }

    fn record(&mut self, group: &Group, ran: &Ran) -> Result<()> {
        for (n, item) in group.items.iter().enumerate() {
            let found: Vec<String> = if n == 0 || group.items.len() == 1 {
                ran.found.clone()
            } else {
                ran.found
                    .iter()
                    .filter(|f| f.contains(&item.subject))
                    .cloned()
                    .collect()
            };
            let outcome = Outcome {
                session: self.session.clone(),
                item: item.id.clone(),
                key: item.key.clone(),
                kind: item.kind,
                family: item.family.clone(),
                subject: item.subject.clone(),
                inputs: item.inputs.clone(),
                status: ran.status,
                paid: paid(item, ran),
                seconds: ran.seconds,
                units: group.action.units(),
                solver_calls: ran.calls,
                found,
                artefacts: if n == 0 {
                    ran.artefacts.clone()
                } else {
                    Vec::new()
                },
                note: ran.note.clone(),
                at: now(),
            };
            self.learned.add(&outcome);
            self.journal.append(Event::Outcome(outcome))?;
        }
        Ok(())
    }

    fn start(&mut self, group: &Group) -> Result<()> {
        for item in &group.items {
            self.journal.append(Event::Start {
                session: self.session.clone(),
                item: item.id.clone(),
                key: item.key.clone(),
                at: now(),
            })?;
        }
        Ok(())
    }

    /// Runs groups until the budget or the groups run out; what is left is returned.
    pub fn run(&mut self, mut pending: Vec<Group>) -> Result<Vec<Group>> {
        let runner = self.runner;
        let (tx, rx) = mpsc::channel::<(Group, Ran, f64, Needs)>();
        let mut free = Needs {
            z3: self.caps.z3,
            heavy: self.caps.heavy,
        };
        let mut running = 0;
        std::thread::scope(|scope| -> Result<()> {
            loop {
                while running < self.caps.jobs {
                    let Some(group) = self.next(&mut pending, free) else {
                        break;
                    };
                    let needs = group.action.needs(self.caps.z3);
                    let s = schedule::score(&self.learned, &group);
                    free.z3 -= needs.z3;
                    free.heavy -= needs.heavy;
                    self.calls -= s.calls;
                    self.start(&group)?;
                    let (tx, deadline) = (tx.clone(), self.deadline);
                    scope.spawn(move || {
                        let run =
                            || runner(&group.action, timeout(s.seconds, deadline), s.calls as u64);
                        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                            .unwrap_or_else(|_| {
                                Ran::new(Status::Crashed, 0.0, "the loop's runner panicked")
                            });
                        let _ = tx.send((group, ran, s.calls, needs));
                    });
                    running += 1;
                }
                if running == 0 {
                    return Ok(());
                }
                let Ok((group, ran, held, needs)) = rx.recv() else {
                    return Ok(());
                };
                running -= 1;
                free.z3 += needs.z3;
                free.heavy += needs.heavy;
                self.calls += held - ran.calls as f64;
                if group.action == Action::Build {
                    self.built = Some(ran.status == Status::Done);
                }
                self.record(&group, &ran)?;
                self.done.push(Done { group, ran });
            }
        })?;
        Ok(pending)
    }

    /// One action now, outside the scheduler (the catalogue the finder reads).
    pub fn run_now(&mut self, item: Item) -> Result<Ran> {
        let group = Group {
            action: item.action.clone(),
            items: vec![item],
            interrupted: false,
        };
        let s = schedule::score(&self.learned, &group);
        self.start(&group)?;
        let ran = (self.runner)(&group.action, timeout(s.seconds, self.deadline), 0);
        self.calls -= ran.calls as f64;
        self.record(&group, &ran)?;
        self.done.push(Done {
            group,
            ran: ran.clone(),
        });
        Ok(ran)
    }
}
