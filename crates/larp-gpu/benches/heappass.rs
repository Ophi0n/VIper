//! The heap pass's look for the slots a frame's changes name (`heap_pass_lab`), Windows
//! only: `cpu.heap_pass.watches`, by a test of every watched range (`scanned`, the pass
//! before) and by range (`met`, `LARP_OPT_HEAP_PASS=1`), over synthetic ranges laid as
//! the pass keeps them, latency per frame's look.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use larp_gpu::heap_pass_lab::Watches;
use viper_bench::group;

fn watches(c: &mut Criterion) {
    let mut group = group(c, "cpu.heap_pass.watches");
    for (ranges, changes) in [(90_000, 1), (90_000, 8), (90_000, 64), (20_000, 8)] {
        let watches = Watches::new(ranges, changes);
        let value = format!("w{ranges}/c{changes}");
        let mut slots = Vec::new();
        group.bench_function(BenchmarkId::new("scanned", &value), |b| {
            b.iter(|| {
                black_box(&watches).scanned(&mut slots);
                black_box(slots.len())
            })
        });
        group.bench_function(BenchmarkId::new("met", &value), |b| {
            b.iter(|| {
                black_box(&watches).met(&mut slots);
                black_box(slots.len())
            })
        });
    }
    group.finish();
}

criterion_group!(benches, watches);
criterion_main!(benches);
