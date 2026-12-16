# 01 — Windows correctness tests

Each GPU test ran in a separate invocation. The RX 6700 XT was the only hardware adapter enumerated. WARP ran on the software adapter. All five tests reached their summaries, and both backends ran the cases. No device removal, hang or reset was reported.

| Test | RX 6700 XT | WARP | Verdict |
| --- | --- | --- | --- |
| H1, synthesized rules and bit fields | 7 488 cases, 0 mismatches | 7 488 cases, 0 mismatches | Passed |
| Exact FMA | Of 6 216 cases, 5 232 matched single rounding with denormals preserved and 6 216 matched the flush-to-zero model. | Of 6 216 cases, 6 216 matched the model that preserves denormals and 5 232 matched the flush-to-zero model. | Passed under the models accepted by the test |
| `v_mad_u64_u32`, both forms and carries | 124 of 324 cases yielded an incorrect `i64` carry when the addend overlapped the second factor. No other mismatches were reported, including for `dwords`. | No mismatches reported | Correctness failure, exit code 101 |
| Round to nearest, ties to even, for both f16 forms | Ran | Ran | Passed |
| Inline floating-point constants read as 64-bit operands | Ran | Ran | Passed |

### H1 cases by rule and form

The test prints a summary for each form after checking both backends.

| Rule | Form | Cases per backend | Mismatches |
| --- | --- | ---: | ---: |
| `r-9f0854ba0c1fa8bf` | `v_bfe_i32` | 1 728 | 0 |
| `r-748a5004485e2094` | `v_bfe_u32` | 1 728 | 0 |
| `r-ae1116dad96e3a7c` | `v_bfm_b32` | 144 | 0 |
| `r-ae1116dad96e3a7c` | `s_bfm_b32` | 144 | 0 |
| `r-4eabd9491b287e8c` | `v_mad_u32_u24` | 1 728 | 0 |
| `r-798b52f5ca6fd253` | `v_med3_i32` | 1 728 | 0 |
| `r-73c114154e2f38d9` | `v_mul_i32_i24` | 144 | 0 |
| `r-47943f5a309021cb` | `v_mul_u32_u24` | 144 | 0 |

The only error count printed for `v_mad_u64_u32` was `v_mad_u64_u32 i64 hardware v[2:3] carry: 124 of 324 wrong`. The test reproduces the mismatch with a synthetic program. The `LARP_MAD64_CARRY` setting remains as it was at the pinned commit. [Translator notes, section 2.4](../docs/viper/nuit/upstream-traducteur.md)

### Fences and queues

`cargo test --locked -p larp-gpu --lib -- fence:: queue::tests late_signal_tests the_slots_met the_spread without_the_spread` passed 7 tests, with 0 failures and 0 ignored.

### Range lookup microbenchmark

Criterion medians from cpu.heap_pass.watches, in microseconds per lookup. A single process ran the benchmark without an A/A repeat. The timings cover synthetic ranges and do not predict FPS.

| Watched ranges | Changes | Scan, µs | Range lookup, µs |
| ---: | ---: | ---: | ---: |
| 90000 | 1 | 288.480 | 1.915 |
| 90000 | 8 | 472.007 | 4.056 |
| 90000 | 64 | 725.005 | 13.299 |
| 20000 | 8 | 109.751 | 1.210 |
