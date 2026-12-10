//! The heap pass's look for the slots a frame's changes name, by range
//! (`Picks::met`, `LARP_OPT_HEAP_PASS=1`) or by a test of every watched range
//! (`Picks::scanned`), for the benches (`benches/heappass.rs`, the `lab` feature).

use super::{Picked, Picks, WIDE_WATCH, joined};

/// A heap's watched ranges as the pass keeps them, and a frame's changes.
pub struct Watches {
    picks: Picks,
    changes: Vec<(u64, u64)>,
}

/// Title memory the ranges and changes fall in: 8 GiB.
const SPREAD: u64 = 8 << 30;

impl Watches {
    /// `ranges` watched ranges and `changes` changes, the same at every run: one range in
    /// a hundred wider than [`WIDE_WATCH`], the others up to 256 KiB; changes up to 64 KiB.
    pub fn new(ranges: u32, changes: u32) -> Watches {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut picks = Picks::default();
        for slot in 0..ranges {
            let start = next(SPREAD);
            let width = if next(100) == 0 { WIDE_WATCH + 1 + next(8 << 20) } else { 1 + next(256 << 10) };
            picks.put(slot, Picked { copy: None, watch: (start, start + width), entry: None });
        }
        let changes = joined(
            (0..changes)
                .map(|_| {
                    let start = next(SPREAD);
                    (start, start + 1 + next(64 << 10))
                })
                .collect(),
        );
        Watches { picks, changes }
    }

    /// The slots met, into `slots` (cleared first), by range.
    pub fn met(&self, slots: &mut Vec<u32>) {
        slots.clear();
        self.picks.met(&self.changes, slots);
    }

    /// The slots met, into `slots` (cleared first), by a test of every range.
    pub fn scanned(&self, slots: &mut Vec<u32>) {
        slots.clear();
        self.picks.scanned(&self.changes, slots);
    }
}
