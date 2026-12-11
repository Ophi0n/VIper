//! A bench's catalogue id as Criterion's group name. `viper-lab results import criterion`
//! prefixes the group with `cpu.` and records its Criterion function and value.

use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, Criterion};

/// The group of catalogue id `id`, `cpu.<group>`.
pub fn group<'a>(c: &'a mut Criterion, id: &str) -> BenchmarkGroup<'a, WallTime> {
    let name = id.strip_prefix("cpu.").unwrap_or_else(|| panic!("{id}: a CPU bench's id starts with cpu."));
    c.benchmark_group(name)
}
