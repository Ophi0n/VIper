//! The descriptor host's own lookups (`descriptor::lab`), Windows only:
//!
//! - `cpu.descriptor.sampler_lookup`: a draw's look at a sampler slot of a host sampler
//!   heap on the host device, by the three paths of `viper-bench`'s model, per call and
//!   per thread; skipped without a device.
//! - `cpu.descriptor.read_record`: a record's read under its stripe's sequence lock, the
//!   three words of a sampler's look and the whole record of a table entry's, each read
//!   naming the next (latency), with and without a writer in the same stripes.
//! - `cpu.descriptor.views`: a view copied under the views table's global lock, the lock
//!   every slot's making takes, per call and per thread.

use std::hint::black_box;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use larp_gpu::descriptor::lab::{Records, Samplers};
use viper_bench::sampler::{Dist, Path, SEQ, SLOTS, sequence, work};
use viper_bench::threads::per_thread;

type Beside<'a> = Option<&'a (dyn Fn(&AtomicBool) + Sync)>;

#[derive(Clone, Copy)]
struct Case {
    threads: usize,
    dist: Dist,
    work: u32,
    writer: bool,
}

impl Case {
    fn id(&self) -> String {
        let Case { threads, dist, work, writer } = *self;
        format!("t{threads}/{}/work{work}/writer{}", dist.name(), u8::from(writer))
    }
}

/// As the model's cases, but for the miss rate: every slot of the heap stands.
fn cases() -> Vec<Case> {
    let plain = |threads, dist| Case { threads, dist, work: 0, writer: false };
    let mut all: Vec<Case> =
        [1, 2, 4, 8].into_iter().flat_map(|t| [Dist::Same, Dist::Sixteen, Dist::Uniform].map(|d| plain(t, d))).collect();
    all.extend([1, 4, 8].map(|t| Case { writer: true, ..plain(t, Dist::Uniform) }));
    all.extend([300, 3000].map(|work| Case { work, writer: true, ..plain(8, Dist::Uniform) }));
    all
}

/// The title's writes of records while the draws look: counted in their stripes.
fn writer<'a>(records: &'a Records, seq: &'a [u32]) -> impl Fn(&AtomicBool) + Sync + 'a {
    move |done: &AtomicBool| {
        let mut n = 0usize;
        while !done.load(Relaxed) {
            records.write(seq[n & (SEQ - 1)]);
            n += 7;
            work(200);
        }
    }
}

fn look(s: &Samplers, k: u32, path: Path) -> bool {
    match path {
        Path::Nothing => k != u32::MAX,
        Path::Locks => s.mirror(k),
        Path::Stands => s.look(k),
    }
}

fn sampler_lookup(c: &mut Criterion) {
    let Some(samplers) = Samplers::new(SLOTS as u32) else {
        eprintln!("cpu.descriptor.sampler_lookup: no host device, skipped");
        return;
    };
    let mut group = c.benchmark_group("cpu.descriptor.sampler_lookup");
    for case in cases() {
        let seq = sequence(case.dist);
        let write = writer(&samplers.records, &seq);
        let beside: Beside = case.writer.then_some(&write);
        for path in Path::ALL {
            group.bench_function(BenchmarkId::new(path.name(), case.id()), |b| {
                b.iter_custom(|iters| {
                    per_thread(case.threads, beside, |t| {
                        let mut found = 0usize;
                        for n in 0..iters as usize {
                            found += usize::from(look(&samplers, black_box(seq[(n + t * 977) & (SEQ - 1)]), path));
                            work(case.work);
                        }
                        black_box(found);
                    })
                })
            });
        }
    }
    group.finish();
}

fn read_record(c: &mut Criterion) {
    let records = Records::new(SLOTS as u32);
    let seq = sequence(Dist::Uniform);
    let write = writer(&records, &seq);
    let next = |word: u32, n: u64| seq[(word as usize ^ n as usize) & (SEQ - 1)];
    let mut group = c.benchmark_group("cpu.descriptor.read_record");
    for written in [false, true] {
        let beside: Beside = written.then_some(&write);
        let id = |words| BenchmarkId::new(words, format!("writer{}", u8::from(written)));
        group.bench_function(id("three"), |b| {
            b.iter_custom(|iters| {
                per_thread(1, beside, |_| {
                    let mut k = 0;
                    for n in 0..iters {
                        k = next(records.read(k)[1], n);
                    }
                    black_box(k);
                })
            })
        });
        group.bench_function(id("whole"), |b| {
            b.iter_custom(|iters| {
                per_thread(1, beside, |_| {
                    let mut k = 0;
                    for n in 0..iters {
                        k = next(records.staged(k).unwrap_or(0), n);
                    }
                    black_box(k);
                })
            })
        });
    }
    group.finish();
}

fn views(c: &mut Criterion) {
    let records = Records::new(SLOTS as u32);
    let seq = sequence(Dist::Uniform);
    let mut group = c.benchmark_group("cpu.descriptor.views");
    for threads in [1, 2, 4, 8] {
        group.bench_function(BenchmarkId::from_parameter(format!("t{threads}")), |b| {
            b.iter_custom(|iters| {
                per_thread(threads, None, |t| {
                    let mut found = 0usize;
                    for n in 0..iters as usize {
                        found += usize::from(records.view(black_box(seq[(n + t * 977) & (SEQ - 1)])));
                    }
                    black_box(found);
                })
            })
        });
    }
    group.finish();
}

criterion_group!(benches, read_record, views, sampler_lookup);
criterion_main!(benches);
