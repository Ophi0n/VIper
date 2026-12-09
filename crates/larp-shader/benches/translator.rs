//! The translator's stages one at a time over `emit::lab`'s programs, a group per
//! definition of `catalogue.json`: the time of one stage of one program.

use std::hint::black_box;
use std::sync::LazyLock;

use criterion::{BatchSize, BenchmarkId, Bencher, Criterion, criterion_group, criterion_main};
use larp_shader::emit::lab::{self, Sample, Stages};
use larp_shader::gfx10;
use viper_bench::group;

static CORPUS: LazyLock<Vec<Sample>> = LazyLock::new(lab::corpus);

/// A group `id` over every program of the corpus.
fn each(c: &mut Criterion, id: &str, mut f: impl FnMut(&mut Bencher, &Sample)) {
    let mut group = group(c, id);
    for s in CORPUS.iter() {
        group.bench_with_input(BenchmarkId::from_parameter(s.id()), s, |b, s| f(b, s));
    }
    group.finish();
}

fn stages(s: &Sample) -> Stages {
    lab::stages(&s.native).unwrap_or_else(|e| panic!("{}: {e}", s.id()))
}

fn decode(c: &mut Criterion) {
    each(c, "cpu.shader.decode", |b, s| b.iter(|| gfx10::decode(black_box(&s.native.code))));
}

fn ir(c: &mut Criterion) {
    each(c, "cpu.shader.ir", |b, s| b.iter(|| lab::build(black_box(&s.native))));
}

fn structure(c: &mut Criterion) {
    each(c, "cpu.shader.structure", |b, s| {
        let p = lab::build(&s.native).unwrap_or_else(|e| panic!("{}: {e}", s.id()));
        b.iter(|| lab::structure(black_box(&p)))
    });
}

fn uniformity(c: &mut Criterion) {
    each(c, "cpu.shader.uniformity", |b, s| {
        let st = stages(s);
        b.iter(|| lab::uniformity(black_box(&s.native), black_box(&st)))
    });
}

fn partition(c: &mut Criterion) {
    each(c, "cpu.shader.partition", |b, s| {
        let st = stages(s);
        b.iter(|| lab::partition(black_box(&s.native), black_box(&st)))
    });
}

fn bitcode(c: &mut Criterion) {
    each(c, "cpu.shader.bitcode", |b, s| {
        let module = lab::lowered(&s.native);
        b.iter(|| black_box(&module).write())
    });
}

fn translate(c: &mut Criterion) {
    each(c, "cpu.shader.translate", |b, s| b.iter(|| lab::translate(black_box(&s.native))));
}

fn proofs(c: &mut Criterion) {
    let mut group = group(c, "cpu.shader.proofs");
    for n in [64, 512, 4096] {
        group.bench_with_input(BenchmarkId::from_parameter(n), &n, |b, &n| {
            b.iter_batched(|| lab::legacy_products(n), |mut m| (m.prove(), m), BatchSize::LargeInput)
        });
    }
    group.finish();
}

criterion_group!(benches, decode, ir, structure, uniformity, partition, proofs, bitcode, translate);
criterion_main!(benches);
