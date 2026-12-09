//! What one translation allocates (`cpu.shader.translate_memory`), counted by the global
//! allocator: blocks, bytes, and the most bytes live at once above those live before it.
//! A `realloc` counts as a new block of its new size. Each program is translated
//! [`RUNS`] times: the counts move a little from run to run, as the translator's hash
//! tables are seeded at random, so the least and the most of each are given. One JSON
//! line per program on stdout.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

use larp_shader::emit::lab::{self, Sample};

struct Counting;

static BLOCKS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static LIVE: AtomicU64 = AtomicU64::new(0);
static PEAK: AtomicU64 = AtomicU64::new(0);

fn taken(size: usize) {
    BLOCKS.fetch_add(1, Relaxed);
    BYTES.fetch_add(size as u64, Relaxed);
    let live = LIVE.fetch_add(size as u64, Relaxed) + size as u64;
    PEAK.fetch_max(live, Relaxed);
}

fn given(size: usize) {
    LIVE.fetch_sub(size as u64, Relaxed);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            taken(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        given(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            given(layout.size());
            taken(new_size);
        }
        p
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const RUNS: usize = 5;

struct Counts {
    blocks: u64,
    bytes: u64,
    peak: u64,
}

fn counted(s: &Sample) -> Counts {
    let (blocks, bytes, live) = (BLOCKS.load(Relaxed), BYTES.load(Relaxed), LIVE.load(Relaxed));
    PEAK.store(live, Relaxed);
    let shader = lab::translate(black_box(&s.native)).unwrap_or_else(|e| panic!("{}: {e}", s.id()));
    drop(black_box(shader));
    Counts { blocks: BLOCKS.load(Relaxed) - blocks, bytes: BYTES.load(Relaxed) - bytes, peak: PEAK.load(Relaxed) - live }
}

/// The least and the most of `f` over `runs`.
fn range(runs: &[Counts], f: impl Fn(&Counts) -> u64) -> [u64; 2] {
    let all: Vec<u64> = runs.iter().map(f).collect();
    [all.iter().copied().min().unwrap_or(0), all.iter().copied().max().unwrap_or(0)]
}

fn main() {
    for s in &lab::corpus() {
        let runs: Vec<Counts> = (0..RUNS).map(|_| counted(s)).collect();
        println!(
            r#"{{"id":"cpu.shader.translate_memory","params":{{"shape":"{}","size":{}}},"runs":{RUNS},"blocks":{:?},"bytes":{:?},"peak_bytes":{:?}}}"#,
            s.shape.name(),
            s.size,
            range(&runs, |c| c.blocks),
            range(&runs, |c| c.bytes),
            range(&runs, |c| c.peak)
        );
    }
}
