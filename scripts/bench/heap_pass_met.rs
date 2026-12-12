//! The heap pass's look for the slots a frame's changes name (`crates/larp-gpu/src/draw.rs`:
//! `joined`, `meets`, `Picks::met`, `Picks::scanned`, copied as they are), std only, any OS:
//! 20,000 random draws checked against a scan of every range, then both looks timed on
//! ranges drawn as the `cpu.heap_pass.watches` bench draws them.
//!
//! rustc -O --edition 2024 --out-dir target scripts/bench/heap_pass_met.rs && target/heap_pass_met

use std::collections::{BTreeMap, BTreeSet};

type Watches = BTreeMap<(u64, u64), BTreeSet<u32>>;
const WIDE_WATCH: u64 = 1 << 20;

#[derive(Default)]
struct Picks {
    by_watch: Watches,
    wide_watch: Watches,
}

fn joined(mut ranges: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    ranges.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

fn meets(joined: &[(u64, u64)], (start, end): (u64, u64)) -> bool {
    let k = joined.partition_point(|r| r.1 <= start);
    joined.get(k).is_some_and(|r| r.0 < end)
}

fn scan(watches: &Watches, changes: &[(u64, u64)], slots: &mut Vec<u32>) {
    for (watch, at) in watches {
        if meets(changes, *watch) {
            slots.extend(at.iter().copied());
        }
    }
}

impl Picks {
    fn watches(&mut self, watch: (u64, u64)) -> &mut Watches {
        if watch.1.saturating_sub(watch.0) <= WIDE_WATCH { &mut self.by_watch } else { &mut self.wide_watch }
    }
    fn put(&mut self, slot: u32, watch: (u64, u64)) {
        self.watches(watch).entry(watch).or_default().insert(slot);
    }
    fn take(&mut self, slot: u32, watch: (u64, u64)) {
        let watches = self.watches(watch);
        if let Some(at) = watches.get_mut(&watch) {
            at.remove(&slot);
            if at.is_empty() {
                watches.remove(&watch);
            }
        }
    }
    fn met(&self, changes: &[(u64, u64)], slots: &mut Vec<u32>) {
        for &(start, end) in changes {
            let from = start.saturating_sub(WIDE_WATCH).min(end);
            for (&(_, to), at) in self.by_watch.range((from, 0)..(end, 0)) {
                if to > start {
                    slots.extend(at.iter().copied());
                }
            }
        }
        scan(&self.wide_watch, changes, slots);
    }
    fn scanned(&self, changes: &[(u64, u64)], slots: &mut Vec<u32>) {
        scan(&self.by_watch, changes, slots);
        scan(&self.wide_watch, changes, slots);
    }
}

fn main() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let rounds = 20_000;
    for round in 0..rounds {
        let mut picks = Picks::default();
        let mut watches = Vec::new();
        let space = if round % 2 == 0 { 64 << 20 } else { 4 << 20 };
        for slot in 0..(1 + next(400)) as u32 {
            let start = next(space);
            let width = match next(12) {
                0 => 0,
                1 => 1,
                2 => WIDE_WATCH,
                3 => WIDE_WATCH + 1 + next(8 << 20),
                4 => WIDE_WATCH - 1,
                _ => 1 + next(256 << 10),
            };
            let watch = (start, start + width);
            watches.push((watch, slot));
            picks.put(slot, watch);
        }
        let changes = joined(
            (0..1 + next(6))
                .map(|_| {
                    let start = next(space);
                    (start, start + next(4 << 20))
                })
                .collect(),
        );
        let found = |met: bool| {
            let mut slots = Vec::new();
            if met { picks.met(&changes, &mut slots) } else { picks.scanned(&changes, &mut slots) }
            slots.sort_unstable();
            slots.dedup();
            slots
        };
        let mut want: Vec<u32> =
            watches.iter().filter(|(watch, _)| meets(&changes, *watch)).map(|&(_, slot)| slot).collect();
        want.sort_unstable();
        assert_eq!(found(true), want, "round {round} changes {changes:x?}");
        assert_eq!(found(false), want, "round {round}");
        for &(watch, slot) in &watches {
            picks.take(slot, watch);
        }
        assert!(picks.by_watch.is_empty() && picks.wide_watch.is_empty());
    }
    println!("{rounds} rounds: met and scanned equal the brute force");

    for (ranges, nchanges) in [(90_000u32, 1u32), (90_000, 8), (90_000, 64), (20_000, 8)] {
        let spread = 8u64 << 30;
        let mut picks = Picks::default();
        for slot in 0..ranges {
            let start = next(spread);
            let width = if next(100) == 0 { WIDE_WATCH + 1 + next(8 << 20) } else { 1 + next(256 << 10) };
            picks.put(slot, (start, start + width));
        }
        let changes = joined((0..nchanges).map(|_| { let s = next(spread); (s, s + 1 + next(64 << 10)) }).collect());
        let mut slots = Vec::new();
        for met in [false, true] {
            let reps = 200;
            let t = std::time::Instant::now();
            for _ in 0..reps {
                slots.clear();
                if met { picks.met(std::hint::black_box(&changes), &mut slots) } else { picks.scanned(std::hint::black_box(&changes), &mut slots) }
                std::hint::black_box(slots.len());
            }
            let us = t.elapsed().as_secs_f64() * 1e6 / reps as f64;
            println!("w{ranges}/c{nchanges} {}: {us:.1} us, {} slots", if met { "met" } else { "scanned" }, slots.len());
        }
    }
}
