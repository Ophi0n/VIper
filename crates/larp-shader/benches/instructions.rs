//! Instructions the translator runs, counted under Callgrind by Gungraun: one run per
//! program, no clock. Valgrind runs on Linux only (the CI's Ubuntu runner): on macOS the
//! benchmarks compile but the program says so and stops, on Windows nothing is built.
//! The programs are `emit::lab`'s, each shape at its middle size, built in the setup,
//! which is not counted.
//!
//! - `translate`: `cpu.shader.translate.instructions`, the whole translation.
//! - `uniformity`: `cpu.shader.uniformity.instructions`, the analysis of `scalar.rs`.
//! - `partition`: `cpu.shader.partition.instructions`, the analysis of `partition.rs`.

#[cfg(unix)]
use std::hint::black_box;

#[cfg(unix)]
use gungraun::{library_benchmark, library_benchmark_group};
#[cfg(unix)]
use larp_shader::emit::lab::{self, Sample, Shape, Stages};

#[cfg(unix)]
fn sample(shape: Shape) -> Sample {
    Sample::new(shape, shape.sizes()[1])
}

#[cfg(unix)]
fn staged(shape: Shape) -> (Sample, Stages) {
    let s = sample(shape);
    let st = lab::stages(&s.native).unwrap_or_else(|e| panic!("{}: {e}", s.id()));
    (s, st)
}

#[cfg(unix)]
#[library_benchmark]
#[benches::shapes(args = [Shape::Random, Shape::Straight, Shape::Nested, Shape::Loops, Shape::Registers], setup = sample)]
fn translate(s: Sample) -> bool {
    black_box(lab::translate(black_box(&s.native)).is_ok())
}

#[cfg(unix)]
#[library_benchmark]
#[benches::shapes(args = [Shape::Random, Shape::Straight, Shape::Nested, Shape::Loops, Shape::Registers], setup = staged)]
fn uniformity((s, st): (Sample, Stages)) -> usize {
    black_box(lab::uniformity(black_box(&s.native), black_box(&st)))
}

#[cfg(unix)]
#[library_benchmark]
#[benches::shapes(args = [Shape::Random, Shape::Straight, Shape::Nested, Shape::Loops, Shape::Registers], setup = staged)]
fn partition((s, st): (Sample, Stages)) -> u32 {
    black_box(lab::partition(black_box(&s.native), black_box(&st)).regions)
}

#[cfg(unix)]
library_benchmark_group!(name = translator, benchmarks = [translate, uniformity, partition]);

#[cfg(target_os = "linux")]
gungraun::main!(library_benchmark_groups = translator);

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("instruction counts need Valgrind: run on Linux");
}
