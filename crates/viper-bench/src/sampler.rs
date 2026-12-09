//! A draw's look at a sampler slot, as `larp-gpu` makes it (`descriptor/host.rs`), std
//! only: `HostHeap::sampler_stands`, two atomic loads and the record read under its
//! sequence lock, against the first lines of `HostHeap::make_from`, the slot's stripe
//! lock, the record read and a copy of the view under the global views lock. From
//! `scripts/bench/sampler_stands.rs`; `docs/viper/lab/mesures-workflow.md`, 10.3.
//!
//! Known gap: on x86-64 the record is read as four 32-bit loads here, as one 16-byte load
//! in `larp-gpu`, from the same line.

use std::hint::black_box;
use std::sync::Mutex;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicU64, fence};

const VIEW_TAG: u32 = u32::from_le_bytes(*b"vVIE");
const KIND_SHIFT: u32 = 30;
const STRIPES: usize = 64;
const STRIPE_DONE: u64 = 1 << 16;
const MADE_STRIPES: usize = 64;
/// Sampler slots of a host heap (`larp-gpu` `SAMPLERS`).
pub const SLOTS: usize = 2048;
/// Indices of a [`sequence`].
pub const SEQ: usize = 4096;

/// The views table's entries, the size of `larp-gpu`'s, which a look copies.
#[allow(dead_code)]
#[derive(Clone)]
enum View {
    Constant(u64, u32),
    Shader(usize, Option<[u32; 10]>),
    Unordered(usize, usize, Option<[u32; 10]>),
    Sampler([u32; 13]),
    ConsoleSampler([u32; 27]),
    Placed(bool, [u32; 14], [u32; 16]),
}

static VIEWS: Mutex<Vec<(View, u32)>> = Mutex::new(Vec::new());

#[repr(align(128))]
struct Stripe(AtomicU64);
static STRIPE: [Stripe; STRIPES] = [const { Stripe(AtomicU64::new(0)) }; STRIPES];

#[repr(align(64))]
struct MadeStripe(Mutex<()>);

/// A 32-byte record in the title's memory.
#[repr(C, align(32))]
struct Record([u32; 8]);

/// What a draw looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    /// The loop, the index and the work between looks only.
    Nothing,
    /// The stripe lock and the views lock, every time (`LARP_OPT_SAMPLER_STANDS=0`).
    Locks,
    /// The atomic loads, then the locks where the slot does not stand.
    Stands,
}

impl Path {
    pub const ALL: [Path; 3] = [Path::Nothing, Path::Locks, Path::Stands];

    pub fn name(self) -> &'static str {
        match self {
            Path::Nothing => "nothing",
            Path::Locks => "locks",
            Path::Stands => "stands",
        }
    }
}

/// The slots a draw's looks go to, in turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dist {
    /// Always slot 0.
    Same,
    /// A cycle of 16 slots.
    Sixteen,
    /// Uniform over the heap's [`SLOTS`].
    Uniform,
}

impl Dist {
    pub fn name(self) -> &'static str {
        match self {
            Dist::Same => "same",
            Dist::Sixteen => "16",
            Dist::Uniform => "uniform",
        }
    }
}

/// A host sampler heap whose every slot was made from its record.
pub struct Heap {
    records: Box<[Record]>,
    made_locks: Box<[MadeStripe]>,
    made: Box<[AtomicU64]>,
    stands: Box<[AtomicU64]>,
}

fn stands_key(i: u32, generation: u32) -> u64 {
    if generation == 0 || generation >> KIND_SHIFT != 0 {
        return u64::MAX;
    }
    u64::from(generation) << 32 | u64::from(i)
}

fn stripe(handle: u64) -> &'static AtomicU64 {
    &STRIPE[(handle >> 5) as usize % STRIPES].0
}

/// The record's first three words, never parts of two writes (`larp-gpu` `read_record`).
fn read_record(handle: u64) -> [u32; 3] {
    let stripe = stripe(handle);
    loop {
        let before = stripe.load(Acquire);
        if before.is_multiple_of(STRIPE_DONE) {
            // SAFETY: a handle is the address of a live record of the heap.
            let words = unsafe { (handle as *const [u32; 4]).read_volatile() };
            fence(Acquire);
            if stripe.load(Relaxed) == before {
                return [words[0], words[1], words[2]];
            }
        }
        std::hint::spin_loop();
    }
}

fn view_at(i: u32, generation: u32) -> Option<View> {
    if generation >> KIND_SHIFT != 0 {
        return None;
    }
    let views = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
    let (view, current) = views.get(i as usize)?;
    (*current == generation).then(|| view.clone())
}

impl Heap {
    /// A heap of [`SLOTS`] samplers, of which `miss` percent do not stand: their looks
    /// take the locks on either path. Replaces the views table: one heap at a time.
    pub fn new(miss: usize) -> Heap {
        let mut views = VIEWS.lock().unwrap_or_else(|e| e.into_inner());
        views.clear();
        let mut records = Vec::with_capacity(SLOTS);
        let (mut made, mut stands) = (Vec::new(), Vec::new());
        for index in 0..SLOTS as u32 {
            let generation = 1 + index % 7;
            views.push((View::Sampler([0xB000 + index; 13]), generation));
            records.push(Record([VIEW_TAG, index, generation, 0, 0, 0, 0, 0]));
            let key = stands_key(index, generation);
            made.push(AtomicU64::new(key));
            stands.push(AtomicU64::new(if (index as usize * 37) % 100 < miss { 0 } else { key }));
        }
        Heap {
            records: records.into(),
            made_locks: (0..MADE_STRIPES).map(|_| MadeStripe(Mutex::new(()))).collect(),
            made: made.into(),
            stands: stands.into(),
        }
    }

    fn handle(&self, index: u32) -> u64 {
        &self.records[index as usize] as *const Record as u64
    }

    #[inline(never)]
    fn sampler_stands(&self, index: u32, handle: u64) -> bool {
        let Some(stands) = self.stands.get(index as usize) else {
            return false;
        };
        let [tag, i, generation] = read_record(handle);
        tag == VIEW_TAG && stands.load(Acquire) == stands_key(i, generation)
    }

    #[inline(never)]
    fn make_from(&self, index: u32, handle: u64) -> Option<View> {
        let _made = self.made_locks[index as usize & (MADE_STRIPES - 1)].0.lock().unwrap_or_else(|e| e.into_inner());
        let prev_made = self.made[index as usize].load(Relaxed);
        let [tag, i, generation] = read_record(handle);
        let key = u64::from(generation) << 32 | u64::from(i);
        let view = (tag == VIEW_TAG).then(|| view_at(i, generation)).flatten();
        black_box(prev_made == key);
        view
    }

    /// A draw's look at slot `index` by `path`: whether the slot shows its record's sampler.
    pub fn look(&self, index: u32, path: Path) -> bool {
        if path == Path::Nothing {
            return index != u32::MAX;
        }
        let handle = self.handle(index);
        if path == Path::Stands && self.sampler_stands(index, handle) {
            return true;
        }
        self.make_from(index, handle).is_some()
    }

    /// The title's write of slot `index`'s record, as `larp-gpu` counts it in its stripe
    /// (`writing`), with the slot's stand word written again.
    pub fn write(&self, index: u32) {
        let stripe = stripe(self.handle(index));
        stripe.fetch_add(1, Relaxed);
        fence(Release);
        let stands = &self.stands[index as usize];
        stands.store(stands.load(Relaxed), Release);
        stripe.fetch_add(STRIPE_DONE - 1, Release);
    }
}

/// About `n` × 1.5 ns of dependent multiplies (on the M3), as a draw's work between looks.
pub fn work(n: u32) {
    let mut x = 1u64;
    for _ in 0..n {
        x = black_box(x.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1));
    }
}

/// [`SEQ`] slot indices drawn by `dist`, the same every time.
pub fn sequence(dist: Dist) -> Vec<u32> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    (0..SEQ as u32)
        .map(|n| match dist {
            Dist::Same => 0,
            Dist::Sixteen => n % 16,
            Dist::Uniform => {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % SLOTS as u64) as u32
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_paths_find_every_sampler_whether_it_stands_or_not() {
        for miss in [0, 10, 100] {
            let heap = Heap::new(miss);
            for index in sequence(Dist::Uniform) {
                assert!(heap.look(index, Path::Locks) && heap.look(index, Path::Stands), "slot {index}, {miss}% missed");
            }
        }
    }

    #[test]
    fn a_slot_stands_unless_it_was_counted_out() {
        let heap = Heap::new(10);
        let standing = (0..SLOTS as u32).filter(|&i| heap.sampler_stands(i, heap.handle(i))).count();
        assert_eq!(SLOTS - standing, (0..SLOTS).filter(|i| (i * 37) % 100 < 10).count());
    }

    #[test]
    fn a_write_leaves_the_record_as_it_was() {
        let heap = Heap::new(0);
        heap.write(9);
        assert_eq!(read_record(heap.handle(9)), [VIEW_TAG, 9, 1 + 9 % 7]);
        assert!(heap.sampler_stands(9, heap.handle(9)));
    }

    #[test]
    fn the_distributions_stay_in_the_heap() {
        assert!(sequence(Dist::Same).iter().all(|&i| i == 0));
        assert_eq!(sequence(Dist::Sixteen).iter().max(), Some(&15));
        assert!(sequence(Dist::Uniform).iter().all(|&i| (i as usize) < SLOTS));
    }
}
