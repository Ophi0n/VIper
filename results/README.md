# VIper 18 — RX 6700 XT

The campaign ran on December 10, 2026 at commit `353754517d06642ffbb4cc85fecae83f9f8b9f8e`. The AMD Radeon RX 6700 XT had 12,243 MiB of dedicated memory and ran driver 32.0.21045.29003. The active hardware adapter list did not include an integrated GPU. Radeon Chill was disabled globally and Developer Mode was off. The HAGS setting was unknown. RGA 2.15 used `amdxc64.dll` 8.18.10.0500 from the active driver. The capture-enabled release binary came from the successful CI run for the pinned commit. [Environment and hashes](00-environment.md) · CI archive

## Measurements

| Step | Results and references |
| --- | --- |
| 0 — Package | The campaign started with a copy of the warm-cache package from campaign 17, which contained 107,871 files before binary replacement. The measurements used the release artifact, which was restored after capture. [Environment](00-environment.md) |
| 1 — Correctness | On the RX 6700 XT and WARP, the tests passed for H1, exact FMA under the accepted models, f16 rounding and 64-bit inline constants. On the AMD GPU, `v_mad_u64_u32` failed 124 of the 324 reported `i64` carry cases. The `dwords` test and WARP reported no mismatches. Seven fence and queue tests passed. The report also documents the synthetic Criterion benchmark. [Tests and logs](01-tests.md) |
| 2 — Inventory | The inventory covers 19,045 programs and 37,775,622 instructions. All programs decoded. The weighted catalogue contains 121 forms without a confidence level. Candidate sites occur in 66 hot programs for bfe, 4 for bfm, 37 for mad24, 12 for med3 and 10 for mul24. The legacy test counted 5,140,009 products and found no program with a constant denormal factor. [Instructions, levels, sites and MODE by stage](02-counts.md) · [Catalogue](02-catalogue/catalogue.md) |
| 3 — RGA | Each strategy translated 102 programs. The baseline reproduced 22 DXIL outputs from the dump and changed 80. The host model lacked the formal calibration from campaign 16. The first invocation produced no listings. Retrying with 94 explicit signatures and SM6.6 produced 80 listings per strategy. RGA rejected 14 pixel shaders and its backend did not cover 8 mesh shaders. Each variant changed some of the comparable ISA listings. Across the 22 changed shaders, `synth-mad24` removed a total of 1,442 VALU and 47 SALU instructions. `fma-exact` added 644,567 VALU instructions and required scratch space in four programs. The eight full tables include register usage and coverage. [Initial run](03-rga.md) · [Retry and static comparisons](03-rga/report.md) |
| 4 — Warm-up | Disk and memory pressure interrupted the first launch. The next launch reused the cache entries already written. The menu accepted input after 484,133 ms and 95,239 processed pipelines. Three reports showed zero pipelines pending. [Warm-up and restart](04-warmup.md) |
| 5 — Manifest | The tool processed 19,048 programs in 440 s, with 0 entries retained, 0 changed, 27,559 new and 8 untranslated. Exit code 0. [Manifest](05-manifest.md) |
| 6 — Check | The wait lasted 357,655 ms and three reports showed zero pipelines pending. The game used output-based cache keys for 19,048 programs. The log showed 20,000 reads, zero cache misses and zero mismatches. [Verification launch](06-check.md) |
| 7 — Critical path | Of six runs across three rounds, only one pair qualified for the warm-cache comparison. A-1 measured 23.7 FPS and 42.1 ms/frame. B-1 measured 25.3 FPS and 39.6 ms/frame. The B/A ratio of 0.9406 is descriptive only. The visual check after A-1 found no visible difference. [Validation and measurements](07-ab-card-times.md) · [Critical path and bounds](07-critical-path.md) |
| 8 — Capture | The ten targets comprised five compute and five pixel programs, ranked by cost across all retained reports. The capture-enabled release build completed the 180 s window. Retained CardTimes reports showed 21.8 FPS and 45.9 ms/frame. The window had no reported GPU removal or pipeline compilation. Capture counted indirect calls, started zero packages and wrote zero manifests. [Targets, costs, refusals and coverage](08-capture.md) · [Replay steps](08-autolab.md) |

### Critical path

| Metric for the only accepted instrumented run | ms/frame |
| --- | ---: |
| Full frame | 39.600 |
| Graphics queue busy | 29.950 |
| Graphics queue idle | 10.477 |
| Idle time while a submission was still unsent | 4.884 |
| Idle time waiting for the copy queue | 3.714 |
| Frame pacing sleep | 0.000 |
| Time the game frame spent waiting for the GPU, W | 0.211 |
| Threshold s | 1.188 |

Medians from separate series do not add up exactly. With only one pair, the instrumentation overhead and its bound D remain unknown. The B-1 values rule out R1 through R5. The measurements cannot distinguish R6 from R7. The [critical path report](07-critical-path.md) gives bounds for each cause and the remaining metrics.

### Deviations and limitations

- Independent static analyses started during the package copy. The first warm-up stopped when free space on drive C and the virtual memory reserve both fell below 0.6 GiB. The restart reused the cache entries already written. The resumed warm-up and the verification launch therefore reflect different cache states. [Warm-up](04-warmup.md) · [Verification](06-check.md)
- The combined RGA report tool rejects multiple directories when each contains a `dxil.json`. The retry followed the signature preparation procedure documented for campaign 16 and aggregated the listings for each strategy. RGA reported no usable wave widths in these results. [RGA](03-rga.md)
- B-2, B-3 and A-3 each had one report showing pipeline creation within the measurement window, excluding rounds 2 and 3. A driving collision occurred during B-2 at an unknown time. The session kept the six scheduled runs. The standard CardTimes filter also retains reports outside the 180 s window if they reach 2,000 draws per frame. The reports below give the counts. [Run validity](07-ab-card-times.md) · [B-1 coverage](07-critical-path.md)
- Capture started 34,345 plans. Five targets failed the check for a matching host texture copy. One failed because it accesses memory by address or traces structures. CardTimes measured nonzero GPU times for four pixel targets for which the package recorder attributed no calls. [Analysis of capture refusals](08-capture.md)

### Skipped and deferred steps

| Step | Reason |
| --- | --- |
| 8a | The capture-enabled release artifact was available and used. |
| 8c and 8d | No replayable packages were available. Neither Autolab nor fused legacy replay evaluated any variants. |
| 8e | No winner to verify. |
| CardTimes extensions, runtime A/B tests and extended verification | Deferred under the protocol. This includes `heap-pass`, `tex-ahead`, `alias-share`, `fed-upload`, `LARP_LATE_MOST` and A/B tests for rejected pixel shaders. |
| Additional capture and adoption after a translation change | Deferred pending capture path coverage or a subsequent build to validate. |
| Research loop and remaining lab work from campaign 16 | Deferred as outside the scope of this campaign. |

[Protocol, steps 8 and 9, and deferred work](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/docs/viper/18-campagne-nuit.md)

## Estimates

No performance gains were estimated from the inventory or RGA results. The FPS figures describe the two accepted runs and the capture session. They do not establish how much overhead the instrumentation or capture caused.
