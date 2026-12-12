# What VODKA changes on a six-core Radeon PC

12 December 2026 · [VODKA 0.7.0](https://github.com/skuza-oss/vodka/releases/tag/v0.7.0) (`ad61e457`) · [LarpCity](https://github.com/larpcity/larp/commit/5b16ba563d14d868eba2a9e355187019272ecb21) (`5b16ba56`) · [VIper](https://github.com/Ophi0n/VIper/commit/77a0e6300c7447d32623e84c48d00c3b0d81fac6) (`77a0e630`).

**Keep VIper as the play build.** VODKA makes a strong case for reducing CPU work on the slowest recording thread. Its most distinctive choice is to copy calls into streams and translate them concurrently. That trades time at the game's phase barriers for extra memory traffic, scheduling and a join before submission. The case for this trade gets weaker when the GPU is busy. There is no matched 0.7.0 result on the RX 6700 XT showing lower frame times at equal output and latency.

This review used public source, issues, existing local measurements and CPU-only models. No VODKA binary ran. No gameplay, GPU measurement, driver or renderer change was part of the review.

## Which numbers survive comparison?

| Evidence | Actual comparison | What it establishes |
|---|---|---|
| [VODKA README](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/README.md#L150-L164) | 0.4.0 vs City 1.2.6-rc.2, RTX 3070 8 GB + Ryzen 7600, Series S, 1080p DLSS Quality K, hardware RT, eight workers, warm, FG off. 120 s city median 39.4 → 33.0 ms, p99 49.1 → 42.8 ms. | Credible direction on that PC. Restricting to 8.4–9.1k draws shrinks the FPS lead from 19.7% to 14.6%. Draw count misses coverage, shader mix and object visibility. Back-to-back order and best-of-two prologue selection limit inference. |
| [0.5.0 release experiment](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/CHANGELOG.md#L317-L326) | Alternating against **its own 0.4.15**, RTX 3070, six cores. City 720p DLSS Ultra Performance 30.6 → 38.9 FPS. City 1080p Quality 28.7 → 31.2, 1% lows 26.0 → 28.7. Prologue 50.2 → 51.4. | +27.1%, +8.7% and +2.4% depending on workload. At 1080p the reciprocal-rate difference is only 2.79 ms while reported CPU preparation falls 4.5 ms. Stages overlap. Multiple scheduler, translator and memory changes landed together. |
| [Zoom fix](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/CHANGELOG.md#L101-L103) | 0.6.2, one PC, 1080p DLSS Quality, 11 zooms over 44 s. Median worst frame per zoom 62.8 → 45.1 ms, frames over 60 ms 14 → 0. | Stronger evidence for a specific streaming hitch than a general FPS gain. Retest distinct mips and repeated zooms separately. |
| [Radeon port #527](https://github.com/skuza-oss/vodka/pull/527) and [guard #964](https://github.com/skuza-oss/vodka/pull/964) | Modified builds on a 6700 XT. #527 used 1080p windowed, FSR Ultra Quality, 30 cap, XeSS 2×. One sample had 27.2 rendered and 54.4 displayed FPS, with reported missing draws. #964 reports two six-minute successes and one world-entry hang in three starts. | Compatibility clues. No stock 0.7.0 control, clean native comparison or demonstrated compiler-fault recovery in those runs. |

[PortWatch's December 11 snapshot][pw] predates 0.7.0. RT-on VODKA 26.4 vs [City 23.6][pc] are normalized estimates. VODKA had 143 reports, 42 with evidence, no published AMD subgroup there. The [estimator][model] targets a 4070 / 7700X reference, 1440p upscaled to 4K. Its score also weights functionality, fidelity and memory. The [leaderboard][rank] can use the stronger eligible RT mode. A rank cannot resolve a 1080p AMD regression or establish latency.

### The local control

[Matched runs and method](https://github.com/Ophi0n/VIper/commit/9c0569930220ca3077b2b1adb729b3e3daef6ce8). Ryzen 5600G, RX 6700 XT 12 GB, 16 GiB RAM. Same save and camera pans after a warm cycle. Series S, hardware RT, 1920×1080 FSR Balanced (1120×624 input), object distance 1, 60 cap, FG off. All values in ms. Three optimized rows preserve run variation.

| Build | p50 | p95 | p99 | GPU busy p50 | GPU wait p50 | Display latency p50 |
|---|---:|---:|---:|---:|---:|---:|
| Original VIper | 41.920 | 50.148 | 58.134 | 32.839 | 8.839 | 44.150 |
| City | 40.917 | 46.381 | 50.436 | 31.425 | 8.618 | 65.079 |
| New VIper, deferred compute residency only | 40.322 | 45.555 | 49.688 | 32.348 | 6.253 | 66.314 |
| Same binary, recorder priority also on | 33.507 | 36.540 | 38.303 | 31.298 | 1.986 | 56.739 |
| Repeat | 35.027 | 40.597 | 46.352 | 31.282 | 2.957 | 57.418 |
| Repeat after controls | 33.803 | 37.003 | 38.981 | 31.547 | 2.034 | 58.223 |

The three optimized passes beat the original median by 6.893–8.413 ms. Rechecking the first 60 s in aligned ten-second blocks, **17 of 18** improve by at least 6 ms. The exception gains 3.830 ms. Those blocks share one original control and are correlated. Mean draws varied −2.8% to +1.0%. First-use waits remained in the traces. No pixel-identity claim.

[PresentMon][pm] GPU wait is an interval metric. It cannot identify a blocking thread. Display latency rose ~13 ms versus original and fell ~8 ms versus City. Neither measures controller-to-photon latency. A 25 ms target requires another 8.803 ms from the median run. Its 31.547 ms of GPU busy time makes a CPU-only strategy implausible on this route. Medians cannot be added or treated as a strict bound.

## Where the work goes

VODKA is a Windows-focused integrator. Its [credits][origins] and [0.6.3 → 0.7.0 diff](https://github.com/skuza-oss/vodka/compare/v0.6.3...v0.7.0) show one release commit spanning 227 files. Tequila scheduling, Radeon work from vodka-rdna and LarpCity fixes coexist with a launcher, per-adapter policy and several presentation backends. This speeds delivery and makes causal attribution difficult. The history explains why the switches need separate controls. [One CPU commit](https://github.com/skuza-oss/vodka/commit/9ac7af7ca49d88aaa62e64c9991a6f92f14892d4) changed stealing, compiler priority, list planning and descriptor reuse together. [0.5.1](https://github.com/skuza-oss/vodka/commit/f57e5a411579db2e26a36be780c8c8ae8c1424bc) then restored priorities and the longer pacing spin margin after audio crackling and pacing regressions. [0.6.0 added FIFO submission](https://github.com/skuza-oss/vodka/commit/c0014e159a7f31ec1e0e8728cb559c6ebf15cb06) and [separately fixed a copy-queue lifetime bug](https://github.com/skuza-oss/vodka/commit/a446760e702abc77237a4318b7e7b2a2539c1b73). Keep retirement tied to fence completion when testing earlier returns.

1. **Parallel translation.** [ReVictory-style recording][vk] snapshots transient call arguments, views and metadata, hands off chunks of [384 words by default][enable], and lets workers translate different lists concurrently. [Six translators][workers] on 12 available logical processors are separate from the [eight game recording workers][launcher]. At submission, the caller [promotes and steals unfinished work][steal] before sleeping. Largest-first sorting and early priority are opt-ins. [The join precedes submission][join]. A single slow list can still determine the frame. Translation order can vary while submission slots stay fixed. A [5600/RTX 5060 trial](https://github.com/skuza-oss/vodka/pull/786) found 128/384/1024 within noise with RT off and reduced textures. Changing chunk size alone has weak support.
2. **CPU scheduling and actual submission.** VODKA [caps ordinary title priority requests][priority] on small pools, preserving time-critical audio. VIper [raises recording threads](https://github.com/Ophi0n/VIper/commit/993a964773ba8453ba7c61294bc979c5384e8352). Both address starvation. Stacking them could move latency into audio or streaming. VODKA [restored audio, submit and pacing priorities][pacing] after regressions. Its separate [FIFO worker][fifo] is **off by default**, drains at present and is disabled by GPU timing mode. Even a faster return to the title can add queued latency. [Upstream #5706](https://github.com/larpcity/larp/pull/5706) later found overlapping FPS ranges and a reset in one run.
3. **GPU overlap.** VODKA can use a [COMPUTE queue][queues] where [City uses another DIRECT queue][cq]. Both [VODKA][ctx] and [City][ca] disable title async compute when expanding beyond five recording contexts. Queue type alone cannot establish actual overlap. The local five-worker failure changed CPU parallelism, title work and instrumentation together. Isolate producer scheduling from queue choice before judging async compute.

### Removing work versus moving it

* **Submission planning.** [City][csplit] and [VIper][isplit] consider a safe split at weight 96. VIper materializes host lists under the submission lock before rejecting small calls. [VODKA][vsplit] uses 512 and at most two groups on ≤12 effective threads. Its [weight scan][vlock] can reject a small batch before locking for planning. It still has to submit. For equal, independent list weights 64+64, VIper can send a prefix while VODKA bypasses planning. At 256+256 both qualify. Measure time to first useful GPU work and lock hold time separately. An earlier small send can be worth more than its CPU cost.
* **Descriptors.** [VIper][idraw] already tracks outstanding slots and dynamic picks. [VODKA][draw] can skip a standing-table refresh when outstanding entries do not intersect this stage. It also checks list, heap, writes, moves, reach and live generation. Cached patched tables require one table, no dynamic picks and no diagnostics. A second [view cache][bytes] keys on heap, descriptor words and kind. Preserve resource lifetime, read tracking and capture side effects on hits. The [old VIper trial](https://github.com/Ophi0n/VIper/commit/2a0999416a3c75bf4bdba48fb2bb57fe9dcab193) had foreground compilation and no clean control. It does not settle this hypothesis.
* **Texture residency.** [VIper][it] selects a block size from dedicated capacity. [VODKA][vt] fixes it once using budget and target headroom. Below 10 GiB budget or 4 GiB headroom it takes 32 MiB. Otherwise it takes 64 MiB through 12 GiB and 128 MiB above. [WDDM budget](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ns-dxgi1_4-dxgi_query_video_memory_info) can shrink. Smaller blocks reduce stranded space but can multiply driver allocations. The [tiled alias path][alias] excludes AMD. [GPU detiling][gpu] covers qualifying large BC mips and moves work onto a GPU already busy for ~31 ms here.
* **Stall diagnosis.** [#352](https://github.com/skuza-oss/vodka/pull/352) recorded 1,241 vs 205 allocations and 12 vs ~740 GPU signals in comparable 0.74 s windows during a 0.5.5 freeze. On a 5090/12900K, the [0.6.2 retest](https://github.com/skuza-oss/vodka/pull/352#issuecomment-7648082851) found no giant stall in either arm. Median p99 was 26.7 vs 27.4 ms in three alternating runs each, capped at 60. Three allocation switches changed together and both retained empty heaps. Retention remains worth isolating.

## Rendering work is a benchmark variable

The 0.7.0 release adds [experimental Radeon support][amd]. The published Radeon validation mentions an integrated-GPU compute test. A [Windows compiler fault guard](https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/pipeline/compiler_guard.rs#L40-L61) can keep the process alive while an effect is missing. Check output before time.

* **Pipeline availability.** With the watchdog active, [VIper][iwait] normally waits for required work. [VODKA][vwait] can return unready for non-lasting depth-tested geometry and shadow pipelines unless `LARP_WAIT_PIPELINES=1`. Quad variants can have fallbacks. Compare a strict arm with stock. Log actual intervals and count absent draws, substitute pipelines and skipped dispatches separately. A [rounded per-frame zero][dropped] can hide omissions. A warm manifest alone proves little.
* **Radeon ordering.** [VODKA][tiles] orders even fresh tile mappings after earlier copy writes on AMD. [VIper][itiles] normally imposes this wait for unmaps. In contrast, [VODKA's ray tracing guard][unbuilt] can drop dispatches that refer to an allocated but unbuilt top-level acceleration structure (TLAS). [VIper][irt] can bind an empty one after the RT system is ready. Both shortcuts can change the image. The VODKA comment identifies `3592426e3e9142d8` on cold start. In the local warm failure that program was one of 63 pipeline entries in a reported list. No breadcrumbs identified the failing instruction. [Larp-AMD #1071](https://github.com/iceboerg00/larp-amd/pull/1071) instead limits traversal on a 7900 XT. Separate resource readiness from loop termination experimentally.
* **The difference can favor VODKA.** Our GPU reports PCI device `73DF`. Its [glass allowlist][glass] enables a prepass [VIper normally suppresses][iglass] on native Windows AMD. Check vehicle glazing as well as vegetation, shadow masks, reflections, disocclusions and distant detail. Git blob comparison of `shaders/replace/*.hlsl` finds 87/87 City files identical in VIper. VODKA has 108, 86 paths in common with City and one identical blob among those. Text differences do not quantify image differences or active shader count.
* **Arithmetic.** [VODKA's default flags][flags] include fast legacy multiplication and fast FP. Its [half conversion][half] selects the same intrinsic for [truncate][rtz] and [nearest-even][rne]. [VIper][ihalf] retains the distinction. [Bit 512][iflags] means something different here. Never transfer masks numerically.

### Independent checks performed

These are deterministic CPU models of public decisions. No claim about time saved or observed in-game artifacts follows from them.

**Rounding.** Enumerate the 8,192 consecutive binary32 encodings starting at `0x3f800000`. They lie between 1 and the next binary16 value. Truncation yields `0x3c00` throughout. The midpoint rounds to even. The 4,095 values above it require `0x3c01` for nearest rounding, including `0x3f801800`. A single deterministic conversion cannot satisfy both contracts on unrestricted inputs. Use exact representability or a verified range condition before substitution. This is a deliberately selected interval, not a population error rate.

**Upload coalescing.** I modeled the disjoint-span rules from [VIper][im] and [VODKA][vm] on 1,024 sorted writes of 64 B in one flush. Start at offset zero, advance by 64 plus the gap. Track GPU-owned ranges, with one irrelevant protected range outside the input so bridging is eligible. Each merge must fit 256 KiB and avoid protected bytes. Debit the gap against the batch budget, limiting gaps over 64 B to the first 75% of that budget. [VIper][iv] permits 512 B gaps / 512 KiB total. [VODKA][vv] permits 2,048 B / 1 MiB. No overlapping writes or large-write splits.

| Gap and ownership | VIper spans / bytes | VODKA spans / bytes |
|---|---:|---:|
| 64 B | 1 / 131,008 | 1 / 131,008 |
| 512 B | 256 / 458,752 | 3 / 588,288 |
| 768 B | 1,024 / 65,536 | 4 / 848,896 |
| 768 B, every 16th gap protected | 1,024 / 65,536 | 64 / 802,816 |
| 768 B, all gaps protected | 1,024 / 65,536 | 1,024 / 65,536 |
| 2,048 B | 1,024 / 65,536 | 640 / 851,968 |
| 2,049 B | 1,024 / 65,536 | 1,024 / 65,536 |

At 768 B this saves 1,020 spans but moves 12.95× the bytes. Each eliminated span costs 768 additional bytes. Benchmark the CPU staging cost plus copy-engine time against per-span overhead. A fixed wider gap can regress bandwidth-bound frames. Both paths disable gap bridging when ownership information is empty.

## Three experiments to run first

1. **Recover GPU time with exact shaders.** Use Core to rank measured critical-path cost multiplied by coverage. Start with repeated read-only loads and masked selects under identical predicates, inspired by [VODKA's wider load and dominance passes][flags]. Generate from public HLSL fixtures first. Reject address overflow, divergence, alias writes, boundary loads and inactive-lane changes in Verify. Use Synth for the surviving sequences. Require equal native outputs, inspect RGA scratch/VGPR changes, then use warmed paired Autolab replays. A win must survive a complete frame. Do not trade precision for occupancy.
2. **Reduce late submission without another global worker pool.** In [D3D12Multithreading][mt], replay balanced and skewed batches with independent work and one delayed list. Independently vary translation offload, promotion of the blocking batch and pre-lock rejection. Include weights 95/96/511/512. Check list order, descriptor rewrites, upload generations, audio deadlines and latency. Use [nBodyGravity][nb] to vary producer count and physical queue type independently. Timestamp both queues and fence edges. A second queue helps only where independent work overlaps and shortens the critical path.
3. **Target streaming tails and correctness.** In [D3D12Residency][res] vary retained empty heaps and ahead allocation independently at controlled budgets, burst sizes and idle periods. Repeat the gap sweep with real copy timestamps and protected sentinels. With [DXR samples][dxr], delay the copy/build fence, invert recording order and recycle a virtual address. Require the current generation, zero skipped queries and identical hit masks. Compare a resource-specific wait with a full queue drain using [D3D12 synchronization][sync]. A proven race deserves a fix even if a correct wait costs time.

For a later hardware comparison, use separate caches, identical input replay and matched **actual** render size, RT, textures, LOD, refresh, swap depth and presentation mode. Disable FG, warp and dynamic reductions. Record driver, budget, power, clocks, PSO waits, actual work and frames over 50/65 ms. Alternate warm arms in independent pairs, include streaming and camera motion, retain failures, and report paired p50/p95/p99 and display latency by run. Collect queue traces separately from clean timing runs. Use an input marker and optical measurement for an input-latency claim. Preserve the existing VIper binary and settings throughout.

[vk]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/list/thin.rs#L1-L39
[enable]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/list/thin.rs#L58-L94
[workers]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/list/thin.rs#L910-L953
[steal]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/list/thin.rs#L1030-L1159
[join]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/queue.rs#L796-L822
[priority]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-hle/src/modules/placement.rs#L663-L710
[fifo]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/submitahead.rs#L1-L73
[vsplit]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/host/sendprep.rs#L27-L97
[vlock]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/host/sendprep.rs#L443-L468
[isplit]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/host/sendprep.rs#L227-L318
[csplit]: https://github.com/larpcity/larp/blob/5b16ba563d14d868eba2a9e355187019272ecb21/crates/larp-gpu/src/host/sendprep.rs#L24-L32
[queues]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/queues.rs#L84-L126
[cq]: https://github.com/larpcity/larp/blob/5b16ba563d14d868eba2a9e355187019272ecb21/crates/larp-gpu/src/queues.rs#L75-L88
[ctx]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/apps/larp/src/subrender.rs#L38-L44
[ca]: https://github.com/larpcity/larp/blob/5b16ba563d14d868eba2a9e355187019272ecb21/apps/larp/src/subrender.rs#L38-L44
[launcher]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/launcher/src-tauri/src/config.rs#L125-L146
[draw]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/draw.rs#L6371-L6425
[bytes]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/draw.rs#L7497-L7519
[idraw]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/draw.rs#L5833-L5905
[gpu]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/detile_gpu.rs#L294-L311
[vt]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/texheap.rs#L96-L120
[it]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/texheap.rs#L78-L99
[alias]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/poolheap.rs#L537-L544
[vv]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/heapfeed.rs#L317-L348
[vm]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/heapfeed.rs#L432-L496
[iv]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/heapfeed.rs#L210-L230
[im]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/heapfeed.rs#L277-L339
[vwait]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/pipeline/make.rs#L811-L836
[iwait]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/pipeline/make.rs#L1046-L1074
[dropped]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/host.rs#L15329-L15352
[tiles]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/host.rs#L10379-L10408
[itiles]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/host.rs#L11626-L11660
[unbuilt]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/rt.rs#L1415-L1459
[irt]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/rt.rs#L1253-L1290
[glass]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-gpu/src/pipeline/make.rs#L2082-L2122
[iglass]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-gpu/src/pipeline/make.rs#L3379-L3404
[flags]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-shader/src/emit/mod.rs#L193-L243
[iflags]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-shader/src/emit/mod.rs#L280-L309
[half]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-shader/src/emit/lower.rs#L5846-L5868
[ihalf]: https://github.com/Ophi0n/VIper/blob/77a0e6300c7447d32623e84c48d00c3b0d81fac6/crates/larp-shader/src/emit/lower.rs#L8165-L8199
[rtz]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-shader/src/emit/lower.rs#L11895-L11896
[rne]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/crates/larp-shader/src/emit/lower.rs#L14623-L14626
[pacing]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/CHANGELOG.md#L304-L311
[amd]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/CHANGELOG.md#L25-L31
[origins]: https://github.com/skuza-oss/vodka/blob/ad61e45734ef790fe2de3f16e425eb566e48fc2d/CHANGELOG.md#L74-L90
[pw]: https://github.com/4lwayz/portwatch-vi/blob/f40c1add69c278aca9ddf22925146dfc835b65fb/data/community.json#L12159-L12343
[pc]: https://github.com/4lwayz/portwatch-vi/blob/f40c1add69c278aca9ddf22925146dfc835b65fb/data/community.json#L9103-L9295
[model]: https://github.com/4lwayz/portwatch-vi/blob/f40c1add69c278aca9ddf22925146dfc835b65fb/assets/js/lab-engine.js#L73-L104
[rank]: https://github.com/4lwayz/portwatch-vi/blob/f40c1add69c278aca9ddf22925146dfc835b65fb/assets/js/app.js#L505-L515
[pm]: https://github.com/GameTechDev/PresentMon/blob/main/README-CaptureApplication.md
[mt]: https://github.com/microsoft/DirectX-Graphics-Samples/tree/master/Samples/Desktop/D3D12Multithreading
[res]: https://github.com/microsoft/DirectX-Graphics-Samples/tree/master/Samples/Desktop/D3D12Residency
[nb]: https://github.com/microsoft/DirectX-Graphics-Samples/tree/master/Samples/Desktop/D3D12nBodyGravity
[dxr]: https://github.com/microsoft/DirectX-Graphics-Samples/tree/master/Samples/Desktop/D3D12Raytracing
[sync]: https://learn.microsoft.com/en-us/windows/win32/direct3d12/user-mode-heap-synchronization
