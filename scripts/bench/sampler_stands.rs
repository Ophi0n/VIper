//! A draw's look at a sampler slot, per call and per thread: `HostHeap::sampler_stands`
//! against the first lines of `HostHeap::make_from`, std only, any OS.
//!
//! rustc -O --edition 2024 --out-dir target scripts/bench/sampler_stands.rs && target/sampler_stands
//! target/sampler_stands <threads> <same|16|uniform> <miss %> <work> <writer 0|1>

use std::hint::black_box;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU64, fence};
use std::sync::{Barrier, Mutex};
use std::time::Instant;

const VIEW_TAG: u32 = u32::from_le_bytes(*b"vVIE");
const KIND_SHIFT: u32 = 30;
const STRIPES: usize = 64;
const STRIPE_DONE: u64 = 1 << 16;
const MADE_STRIPES: usize = 64;
const SLOTS: usize = 2048;
const SEQ: usize = 4096;
const LOOKS: usize = 200_000;
const ROUNDS: usize = 5;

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

#[repr(C, align(32))]
struct Record([u32; 8]);

struct Heap {
    records: Box<[Record]>,
    made_locks: Box<[MadeStripe]>,
    made: Box<[AtomicU64]>,
    stands: Box<[AtomicU64]>,
}

#[derive(Clone, Copy, PartialEq)]
enum Path {
    Nothing,
    Locks,
    Stands,
}

#[derive(Clone, Copy)]
struct Case {
    threads: usize,
    dist: &'static str,
    miss: usize,
    work: u32,
    writer: bool,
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

fn read_record(handle: u64) -> [u32; 3] {
    let stripe = stripe(handle);
    loop {
        let before = stripe.load(Acquire);
        if before.is_multiple_of(STRIPE_DONE) {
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
    fn new(miss: usize) -> Heap {
        let mut views = VIEWS.lock().unwrap();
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

    fn look(&self, index: u32, path: Path) -> bool {
        if path == Path::Nothing {
            return index != u32::MAX;
        }
        let handle = self.handle(index);
        if path == Path::Stands && self.sampler_stands(index, handle) {
            return true;
        }
        self.make_from(index, handle).is_some()
    }

    fn write(&self, index: u32) {
        let stripe = stripe(self.handle(index));
        stripe.fetch_add(1, Relaxed);
        fence(Release);
        let stands = &self.stands[index as usize];
        stands.store(stands.load(Relaxed), Release);
        stripe.fetch_add(STRIPE_DONE - 1, Release);
    }
}

fn work(n: u32) {
    let mut x = 1u64;
    for _ in 0..n {
        x = black_box(x.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1));
    }
}

fn sequence(dist: &str) -> Vec<u32> {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    (0..SEQ as u32)
        .map(|n| match dist {
            "same" => 0,
            "16" => n % 16,
            _ => {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x % SLOTS as u64) as u32
            }
        })
        .collect()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Per-thread ns per call (median over threads), and the wall time over all calls of all threads.
fn round(heap: &Heap, seq: &[u32], case: Case, path: Path) -> (f64, f64) {
    let start = Barrier::new(case.threads + 1);
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        if case.writer {
            s.spawn(|| {
                let mut n = 0usize;
                while !done.load(Relaxed) {
                    heap.write(seq[n & (SEQ - 1)]);
                    n += 7;
                    work(200);
                }
            });
        }
        let threads: Vec<_> = (0..case.threads)
            .map(|t| {
                let start = &start;
                s.spawn(move || {
                    start.wait();
                    let begun = Instant::now();
                    let mut found = 0usize;
                    for n in 0..LOOKS {
                        found += heap.look(black_box(seq[(n + t * 977) & (SEQ - 1)]), path) as usize;
                        work(case.work);
                    }
                    black_box(found);
                    begun.elapsed().as_nanos() as f64 / LOOKS as f64
                })
            })
            .collect();
        start.wait();
        let begun = Instant::now();
        let per_thread: Vec<f64> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        let wall = begun.elapsed().as_nanos() as f64 / (case.threads * LOOKS) as f64;
        done.store(true, Relaxed);
        (median(per_thread), wall)
    })
}

fn measure(case: Case) {
    let heap = Heap::new(case.miss);
    let seq = sequence(case.dist);
    let mut cells = Vec::new();
    for path in [Path::Nothing, Path::Locks, Path::Stands] {
        let rounds: Vec<(f64, f64)> = (0..=ROUNDS).map(|_| round(&heap, &seq, case, path)).skip(1).collect();
        let per_call: Vec<f64> = rounds.iter().map(|r| r.0).collect();
        let lowest = per_call.iter().copied().fold(f64::MAX, f64::min);
        cells.push(format!(
            "{:8.1} {:8.1} {:7.2}",
            lowest,
            median(per_call),
            median(rounds.iter().map(|r| r.1).collect())
        ));
    }
    println!(
        "{:>2} {:>7} {:>4}% {:>5} {:>6} | {} | {} | {}",
        case.threads, case.dist, case.miss, case.work, case.writer, cells[0], cells[1], cells[2]
    );
}

/// The method of `benchmark_sampler_stands_vs_mirror_locks` (larp-gpu `descriptor/host.rs`), unchanged.
fn original() {
    const THREADS: usize = 8;
    const LOOKS: usize = 1_000_000;
    const SLOTS: usize = 16;
    let heap = Heap::new(0);
    let records: Vec<[u32; 2]> = (0..SLOTS as u32).map(|n| [n, 1 + n % 7]).collect();
    let stripes = &heap.made_locks;
    let stands: Vec<AtomicU64> = records.iter().map(|&[i, g]| AtomicU64::new(stands_key(i, g))).collect();
    let run = |look: &(dyn Fn(usize) -> bool + Sync)| {
        let begun = Instant::now();
        std::thread::scope(|s| {
            for t in 0..THREADS {
                s.spawn(move || {
                    let found = (0..LOOKS).filter(|n| look((n + t) % SLOTS)).count();
                    assert_eq!(black_box(found), LOOKS);
                });
            }
        });
        begun.elapsed().as_nanos() as f64 / (THREADS * LOOKS) as f64
    };
    let locked = run(&|slot| {
        let _stripe = stripes[slot & (MADE_STRIPES - 1)].0.lock().unwrap();
        let [i, generation] = records[slot];
        view_at(i, generation).is_some()
    });
    let free = run(&|slot| {
        let [i, generation] = records[slot];
        stands[slot].load(Acquire) == stands_key(i, generation)
    });
    println!(
        "original method, {THREADS} threads, wall / (threads x looks): {locked:.1} ns with the two locks, {free:.1} ns without; \
         per thread and call: {:.1} ns and {:.1} ns",
        locked * THREADS as f64,
        free * THREADS as f64
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!(
        "columns per path: min and median over {ROUNDS} rounds (after one warm-up) of the per-thread ns per call, \
         then the original's wall / (threads x looks)"
    );
    println!("th    dist miss  work writer |          nothing          |           locks           |          stands");
    if let [threads, dist, miss, work, writer] = &args[..] {
        let dist = match dist.as_str() {
            "same" => "same",
            "16" => "16",
            _ => "uniform",
        };
        measure(Case {
            threads: threads.parse().unwrap(),
            dist,
            miss: miss.parse().unwrap(),
            work: work.parse().unwrap(),
            writer: writer == "1",
        });
        return;
    }
    let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
    for threads in [1, 4, cores] {
        for dist in ["16", "uniform"] {
            measure(Case { threads, dist, miss: 0, work: 0, writer: false });
        }
    }
    for threads in [1, 4, cores] {
        measure(Case { threads, dist: "uniform", miss: 2, work: 300, writer: true });
    }
    measure(Case { threads: cores, dist: "uniform", miss: 2, work: 3000, writer: true });
    original();
}
