//! The module's clean-up passes alone (`cpu.shader.passes`): each pass, and all of them,
//! over the module the translation finished without them. The process translates with
//! `LARP_SHADER_OPT=0`, which the translator reads once: this bench sets it first.

use std::hint::black_box;

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group};
use larp_shader::emit::lab::{self, Sample, Shape};
use viper_bench::group;

fn passes(c: &mut Criterion) {
    let mut group = group(c, "cpu.shader.passes");
    for &(name, bits) in &lab::PASSES {
        let sizes = |shape: Shape| if name == "all" { shape.sizes().to_vec() } else { vec![shape.sizes()[1]] };
        for shape in Shape::ALL {
            for size in sizes(shape) {
                let s = Sample::new(shape, size);
                group.bench_with_input(BenchmarkId::new(name, s.id()), &s, |b, s| {
                    b.iter_batched(
                        || lab::unoptimised(&s.native),
                        |mut m| {
                            m.optimise(black_box(bits));
                            m
                        },
                        BatchSize::LargeInput,
                    )
                });
            }
        }
    }
    group.finish();
}

criterion_group!(benches, passes);

fn main() {
    // SAFETY: no other thread runs yet, and nothing has read the environment.
    unsafe { std::env::set_var("LARP_SHADER_OPT", "0") };
    benches();
    Criterion::default().configure_from_args().final_summary();
}
