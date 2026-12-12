use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const NEXT: u64 = 1 << 16;
const OVERLAP: u64 = NEXT >> 1;
const WRITERS: u64 = OVERLAP - 1;

pub(crate) struct StampBook(Arc<[AtomicU64]>);

#[derive(Clone)]
pub(crate) struct Stamp {
    slots: Arc<[AtomicU64]>,
    slot: usize,
    generation: u64,
}

pub(crate) struct Write<'a>(&'a AtomicU64);

impl StampBook {
    pub(crate) fn new(count: u32) -> Self {
        Self((0..count).map(|_| AtomicU64::new(0)).collect())
    }

    pub(crate) fn stamp(&self, slot: u32) -> Option<Stamp> {
        let slot = slot as usize;
        let generation = self.0.get(slot)?.load(Ordering::Acquire);
        // A newly allocated heap may reuse CPU descriptor handles. A slot in its initial
        // null fill cannot substantiate a note left by the old heap at that address.
        (generation != 0 && generation & (NEXT - 1) == 0).then(|| Stamp {
            slots: Arc::clone(&self.0),
            slot,
            generation,
        })
    }

    pub(crate) fn begin(&self, slot: u32) -> Option<Write<'_>> {
        let slot = self.0.get(slot as usize)?;
        let _ = slot.fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
            let writers = state & WRITERS;
            let generation = (state & !(NEXT - 1)).checked_add(NEXT);
            let Some(generation) = generation.filter(|_| writers < WRITERS) else {
                return Some(u64::MAX);
            };
            // Overlapping writes make the order of API writes and notes ambiguous until
            // a single writer publishes the next generation.
            let overlap = if writers == 0 { 0 } else { OVERLAP };
            Some(generation | overlap | (writers + 1))
        });
        Some(Write(slot))
    }
}

impl Stamp {
    pub(crate) fn still_current(&self) -> bool {
        self.slots[self.slot].load(Ordering::Acquire) == self.generation
    }
}

impl Drop for Write<'_> {
    fn drop(&mut self) {
        let _ = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| {
                (state != u64::MAX).then(|| state - 1)
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_rewrite_invalidates_its_slot_even_if_the_original_descriptor_returns() {
        let book = StampBook::new(2);
        assert!(book.stamp(0).is_none());
        drop(book.begin(0).unwrap());
        drop(book.begin(1).unwrap());
        let prior = book.stamp(0).unwrap();
        let unrelated = book.stamp(1).unwrap();
        for _ in 0..2 {
            let writer = book.begin(0).unwrap();
            assert!(book.stamp(0).is_none());
            assert!(!prior.still_current());
            assert!(unrelated.still_current());
            drop(writer);
            assert!(book.stamp(0).unwrap().still_current());
        }
        assert!(!prior.still_current());
        assert!(book.stamp(2).is_none());
    }

    #[test]
    fn overlapping_writes_stay_unproven_until_the_next_uncontested_write() {
        let book = StampBook::new(1);
        let first = book.begin(0).unwrap();
        let second = book.begin(0).unwrap();
        drop(first);
        assert!(book.stamp(0).is_none());
        drop(second);
        assert!(book.stamp(0).is_none());
        drop(book.begin(0).unwrap());
        assert!(book.stamp(0).unwrap().still_current());
    }
}
