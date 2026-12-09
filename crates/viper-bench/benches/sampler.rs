//! The model of a draw's look at a sampler slot (`viper_bench::sampler`), per call and
//! per thread (`cpu.descriptor.sampler_lookup.model`). Each case runs the three paths;
//! the cases cross threads and index distributions with nothing else, then move the
//! miss rate, the work between looks and the writer one at a time around that.

use std::hint::black_box;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering::Relaxed;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use viper_bench::sampler::{Dist, Heap, Path, SEQ, sequence, work};
use viper_bench::group;
use viper_bench::threads::per_thread;

#[derive(Clone, Copy)]
struct Case {
    threads: usize,
    dist: Dist,
    miss: usize,
    work: u32,
    writer: bool,
}

impl Case {
    fn id(&self) -> String {
        let Case { threads, dist, miss, work, writer } = *self;
        format!("t{threads}/{}/miss{miss}/work{work}/writer{}", dist.name(), u8::from(writer))
    }
}

fn cases() -> Vec<Case> {
    let plain = |threads, dist| Case { threads, dist, miss: 0, work: 0, writer: false };
    let mut all: Vec<Case> =
        [1, 2, 4, 8].into_iter().flat_map(|t| [Dist::Same, Dist::Sixteen, Dist::Uniform].map(|d| plain(t, d))).collect();
    all.extend([2, 10].map(|miss| Case { miss, ..plain(4, Dist::Uniform) }));
    all.extend([1, 4, 8].map(|t| Case { writer: true, ..plain(t, Dist::Uniform) }));
    for t in [1, 8] {
        all.extend([300, 3000].map(|work| Case { threads: t, dist: Dist::Uniform, miss: 2, work, writer: true }));
    }
    all
}

/// The title rewriting records while the draws look, as `scripts/bench/sampler_stands.rs`.
fn writer(heap: &Heap, seq: &[u32]) -> impl Fn(&AtomicBool) + Sync {
    move |done: &AtomicBool| {
        let mut n = 0usize;
        while !done.load(Relaxed) {
            heap.write(seq[n & (SEQ - 1)]);
            n += 7;
            work(200);
        }
    }
}

fn sampler_lookup(c: &mut Criterion) {
    let mut group = group(c, "cpu.descriptor.sampler_lookup.model");
    for case in cases() {
        let heap = Heap::new(case.miss);
        let seq = sequence(case.dist);
        let write = writer(&heap, &seq);
        let beside = case.writer.then_some(&write as &(dyn Fn(&AtomicBool) + Sync));
        for path in Path::ALL {
            group.bench_function(BenchmarkId::new(path.name(), case.id()), |b| {
                b.iter_custom(|iters| {
                    per_thread(case.threads, beside, |t| {
                        let mut found = 0usize;
                        for n in 0..iters as usize {
                            found += usize::from(heap.look(black_box(seq[(n + t * 977) & (SEQ - 1)]), path));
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

criterion_group!(benches, sampler_lookup);
criterion_main!(benches);
