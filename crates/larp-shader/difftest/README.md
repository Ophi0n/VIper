# Shader differential tests

The tests run synthetic compute programs through the console interpreter, the real translator, and the DXIL interpreter. They compare stored dwords and preserve known differences in <code>corpus/</code>. This directory is test-only and outside the production shader cache digest.

~~~powershell
cargo test --locked -p larp-shader
$env:LARP_FUZZ_GEN = 'spec'
$env:LARP_FUZZ_SEEDS = '20000'
cargo test --locked --release -p larp-shader --lib fuzz::campaign -- --ignored --nocapture
~~~

Use <code>LARP_FUZZ_GEN=classic|full|swarm|spec</code> and <code>LARP_FUZZ_START</code> to reproduce a seed. The generator namespaces start at 0, 0x100000000, 0x200000000 and 0x300000000. The spec generator reads the Verify table, the usage census and stored counterexamples. Keep those inputs with a seed when comparing across revisions.

| Task | Inputs and test name |
| --- | --- |
| Inspect a seed | <code>LARP_FUZZ_START</code>, <code>the_program_of_a_seed</code> |
| Replay or reduce text | <code>LARP_FUZZ_FILE</code>, <code>the_program_of_a_seed</code> or <code>the_least_of_a_file</code> |
| Compare emitted bytes across builds | <code>LARP_FUZZ_GEN</code>, <code>LARP_FUZZ_SEEDS</code>, <code>the_digests_of_the_seeds</code> |
| Gate a transformation | <code>LARP_FUZZ_GATE=NAME=VALUE</code>, <code>fuzz::campaign</code> |

Run these tools with <code>--ignored --nocapture</code>. The gate compares the same programs with and without the option. Verify that it exercised the transformation, check rejected paths, and retain reduced counterexamples. <code>LARP_FUZZ_META</code> adds transformations independently expected to preserve stores.

This tests modeled compute instructions and control flow. Use [Verify and the hardware oracles](../../../docs/viper/nuit/oracles.md) for proof and independent decoder checks, and [Autolab](../../../docs/viper/lab/autolab.md) for a captured dispatch on real hardware. [Checkpoint guide](https://github.com/Ophi0n/VIper/blob/archive/viper-before-consolidation-2026-12-11/crates/larp-shader/difftest/README.md) records the historical generator and coverage details.
