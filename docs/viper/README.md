# VIper

VIper is a Windows D3D12 compatibility runtime and shader translator with tools to validate shaders, replay captured work, and measure changes on hardware.

| Component | Entry point |
| --- | --- |
| Core | `apps/larp`, `crates/larp-gpu`, `crates/larp-shader` |
| Verify and Synth | [Validation, independent references, and rewrite synthesis](nuit/oracles.md) |
| Capture and Autolab | [Capture, replay, and paired comparisons](lab/autolab.md) |
| Runtime switches | [Environment variables](../environment-variables.md) |

## Runtime measurement

See the [build and test commands](../../README.md#build-and-test) and [package layout](../setup-and-quickstart.md). `cargo tfast` runs the fast translator check. Record the adapter and driver for hardware timings.

Measure in-game differences on matched settings and warm pipeline caches. Compare frame times and output fidelity. Keep the release and capture builds on the same commit when attributing a difference to capture. Treat synthetic correctness, WARP results, physical GPU timings, and in-game gains as separate evidence.

Keep title files, shader bytecode or listings, capture packages, traces, and unsanitized game logs local. Share aggregate numeric results, program hashes, and synthetic fixture results.

The [VODKA 0.7.0 comparison](vodka.md) examines CPU scheduling, Radeon rendering differences and the limits of the published benchmarks against the local VIper and LarpCity runs.

## Historical evidence

The full [pre-consolidation documentation tree](https://github.com/Ophi0n/VIper/tree/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper) is reachable through `archive/viper-before-consolidation-2026-12-11`. Open any historical path or finding cited by the code there. For local lookup use `git show archive/viper-before-consolidation-2026-12-11:docs/viper/<path>`.

| Evidence | Archive |
| --- | --- |
| Performance studies and leads | [Measurement model](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/02-modele-de-performance.md), [experiment log](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/09-journal-des-pistes.md), [submission study](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/14-soumission-anticipee.md) |
| Translator design and reproduction notes | [Typed IR](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/vir-design.md), [SMT notes](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/lab/preuves-smt.md), [translation validation](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/validation-traductions.md) |
| Pinned campaigns | [16 and 17 (`lab-campaigns-16-17`)](https://github.com/Ophi0n/VIper/tree/lab-campaigns-16-17/docs/viper), [18 (`night-campaign-18`)](https://github.com/Ophi0n/VIper/blob/night-campaign-18/docs/viper/18-campagne-nuit.md) |
| Capture findings and results | [Campaign 17](https://github.com/Ophi0n/VIper/tree/results/2026-12-10-rx6700xt-autolab/results), [Campaign 18](https://github.com/Ophi0n/VIper/tree/results/2026-12-10-rx6700xt-night/results), [first title replay and timing investigation](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/capture-couverture.md) |
| Retired prototypes | [Full-trace design](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/lab/capture-niveau-c.md), [automated research sessions](https://github.com/Ophi0n/VIper/tree/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/research) |
