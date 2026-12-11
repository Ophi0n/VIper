# RX 6700 XT research, 11 December 2026

The existing hardware packet inventory contained 21 valid packets, representing one title shader and two distinct synthetic program IDs. One deliberately incomplete fixture failed validation.

[Capture queue](capture-queue.json) joins CardTimes, full-corpus Synth applicability, the actual RDNA 2 stage translations, and past producer outcomes. It covers 178 observed shaders. Of these, 142 pass static stage preflight. There are 24 structural blockers, four recorder-fix retries, four draw-coverage gaps, three replacement checks and one existing title replay. Live copy layout and companion stages still require a producer check. Accepted campaign 18 B-1 supplies primary timings. B-2 and B-3 only nominate exploratory targets.

Tune completed 2,400 offline evaluations across 67 shaders and retained 1,356 distinct candidate rows. On `2dc364df5d3278b8`, the composite `LARP_LEGACY_MUL_FORM=or LARP_SYNTH_RULES=mul24` reduced DXIL instructions from 4,524 to 4,330 and modeled maximum vector liveness from 66 to 63. Hardware cost and output fidelity need replay.

The packed corpus contained 19,050 unique containers and 37,777,079 reachable decoded instructions, with zero decoding failures. Operand-aware adjacent scans found 1,119,230 pairs of legacy multiplies that share an unchanged source register across 15,784 shaders. They also found 53,758 legacy multiplies immediately consuming a reciprocal, 61,180 consuming a reciprocal square root, and 4,882 consuming a square root. These are pattern counts. Rewriting them requires additional semantic and backend evidence. The two exact integer sequences from Synth had zero matches under their tested operand constraints.

## Synthesis and verification

Z3 5.5.0 ran four independent campaigns over legacy multiply, integer and lane operations, fused multiply-add, and two instruction sequences. Across 43 problems, Synth enumerated 63,709,624 candidates and made 772 solver checks. Seven proved IDs were absent from the registry. All seven depend on input preconditions. They remain experimental because frequency, applicability and AMD hardware cost have yet to justify selecting them. The 24 active translator SMT tests and four CPU checks of the exported rules passed.

## Submission and transfer

Across the same 39 warm CardTimes reports, the slowest and fastest frame-time quartiles respectively had 10.184 and 2.404 ms of graphics-queue idle time before submission. Preparing under the lock took 6.3 and 4.0 ms. Copy wait was 4.233 and 3.523 ms. Higher draw counts covary with these times. This prioritizes measuring recording and preparation stages without attributing the quartile difference to a single cause.

`29ad157` avoids retaking the mip-store lock after the first trim of each title frame. The focused concurrency tests pass. `dcf6485` adds an opt-in last-writer planner for immutable fed-heap staging buffers only. Its production tests include 10,000 byte-model comparisons. A synthetic mixed batch of roughly 800 copies took 60.3 µs through the existing planner and 42.3 µs including the opt-in preprocessing and normal replan. The direct offline planner model removed 11.3 copy-order barriers per mixed batch on average and used 6.4% fewer source bytes. Fragmentation can increase the command count. Hardware copy and gameplay measurements are pending.

## Driver and isolated hardware results

The union across the VIper and archived runner caches contains 19,070 unique complete console containers and 37,783,577 decoded instructions. The adjacent-pattern counts above cover the 19,050-container VIper cache.

Eight compute shaders have matched normalized ISA from the installed AMD compiler. Nine pixel trials failed vertex-stage auto-generation under the generic invocation. Specifying shader model 6.6 recovered two of three targeted pixel trials. On `90f66a7ce8cd6085`, the `or` guard reduces DXIL but expands AMD ISA from 7,345 to 7,702 instructions at 183 VGPRs. The Tune composite on `2dc364df5d3278b8` also expands AMD ISA, from 4,298 to 4,398. MAD24 on `60aa3af524b8e3d4` reduces AMD ISA from 14,686 to 14,276 instructions at 233 VGPRs. On `39f0e9aeb156a61c`, disabling the existing selected widening raises AMD ISA from 101,323 to 137,996 instructions and scratch from 2,480 to 4,304 bytes. The scalar-memory trial retains 101,323 instructions, 256 VGPRs and 2,480 scratch bytes. Wave-flow controls with byte-identical input shaders and root layouts reused the matched compiler result.

The RX 6700 XT throughput probe times the exact guards at 15,928 ns per iteration for `minabs` and 13,013 ns for `or` in the same synthetic dispatch shape. The one-group and limited-occupancy checks both exceeded the noise limit and do not support a latency conclusion. Individual title shaders still require replay.

Hardware replays reproduced outputs for the indirect and depth fixtures. Autolab processed the title and synthetic packets together. The title program passed A/A at 2% in both processes and none of its seven variants won. The short synthetic program failed A/A equivalence in one process. A separate restored-eight run gave equal 705 ns medians with 9.06% residual noise, so it remains inconclusive.

[Conditional Synth rules](conditional-rules.jsonl) retains all seven proved records and their preconditions. Selection requires static proof of the predicates at the relevant sites and evidence of incremental hardware benefit.

## Conditional rule coverage

The [min3 scan](min3-summary.json) uses the existing native decoder and SSA IR over all 19,070 unique shaders. It finds 1,886 reachable `v_min3_u32` sites in 84 programs with zero decode or selected SSA failures. Neither `r-c4f70e94b2519838` nor `r-6bf997ef3a73bc39` has a proven site under immediate values and same-block SSA with identical EXEC. No site even proves the small-operand bound, before asking whether the other operand is nonzero. The four carriers in accepted CardTimes B-1 account for 0.688 ms per frame for the whole shaders. Their archived gfx1031 output already uses native `v_min3_u32`. Cross-block facts may increase the lower bound. The current evidence gives no priority to adding a pass for these guards.

For the five legacy predicates, [three Z3 queries](conditional-guard-implications.smt2) establish that the conditional target operands reduce to the ordinary multiply when both input facts exclude zero and denormals. The ordered predicate additionally excludes NaN on its first operand. The existing `LARP_LEGACY_MUL_PROOFS` pass already emits the ordinary multiply for those facts. The conditional record adds no incremental DXIL rewrite at such a site.

The limited-occupancy L4 control also failed the noise threshold. A separate restored-eight A/A probe produced 705 ns on both sides, with 9.06% residual noise. The run store rejected both sides as an accepted comparison. Increasing the repeated work helped reduce noise from the single-wave scale but did not make the short replay conclusive.

The [native literal check](legacy-mode-summary.json) finds 194 sites across 50 compute shaders where both sources are normal literals, before range propagation. The five legacy predicates all hold mathematically there and the current normal-constant folding already emits the ordinary multiply. Every input shader starts with FP32 denormals flushed. The decoder found no instruction that changes the FP32 rounding or denormal mode. Only `r-d395cd0807fed068` directly matches the configured title denormal proof model. The two kept-mode records and two alternate zero-test-order records retain their original proof scopes. None of the 50 shaders intersects accepted B-1 timing coverage.

The [full default translation checkpoint](full-translation-baseline.json) covers the 19,070-container union. 19,062 shaders translated and eight compute programs were unsupported. Translations contain 91,793,604 DXIL instructions and 681,385 calls to WaveReadLaneFirst. Modeled liveness and backend register counts remain distinct measurements.

### Emitted facts

The [v_mul-only Fact census](full-fact-mul-summary.json) uses the real interval pass for 19,062 translated shaders. Eight unsupported compute programs remain covered by the native census. The pass examined 4,652,666 emitted guard sites and proved each legacy predicate at 12,109 unique source offsets in 3,549 shaders. Of the 12,109 hits, 3,903 prove both values finite and two cannot exclude NaN. All exclude subnormals. The directly compatible flushed rule has 12,109 proved hits. The kept-mode rules have zero directly compatible hits. The two alternate C2 records retain that assumption. Each of the five rules adds zero rewrites beyond the existing proof pass.

The [shared legacy-product census](full-fact-summary.json) also includes the multiply part of unfused legacy MAD/MAC, which raises the proven count from 12,109 to 12,111. The native literal count is a separate early-lowering measurement. Within accepted B-1, 108 proved sites across 37 programs correspond to 3.491 ms per frame of whole-shader work. That quantity describes coverage and supplies no gain estimate.

The [min3 emitter check](emitter-bound-summary.json) reached 1,727 unique emitted sites in 79 of the 84 min3 shaders. `Module::u32_upper_bound` proved no `b <= 1` or `c <= 1` bound. A scratch check joining completed phi bounds across blocks also proved none. The complete native census still covers all 1,886 sites, including the sites in the five refused translations.

### Capture priority

The existing legacy proof pass removes 199,150 guards and narrows 60,470 for `v_mul_legacy_f32` across the translated corpus. It changes 74 shaders from B-1, covering 7.243 ms per frame of whole-shader work. The [Core and AMD ISA join](proof-rga-priority.json) prioritizes `60aa3af524b8e3d4` and `2fe078146e7045ff` among stage-eligible packages. The proof variant lowers static AMD ISA from 14,686 to 14,476 instructions and from 65,707 to 65,301 respectively, with reported registers unchanged. The capture queue contains both programs in its existing batches.

The [scratch disjoint-range check](hot-disjoint-proof-delta.json) tested 112 hot shaders. It preserves the proven non-tiny property at select/phi joins and through abs while keeping arithmetic interval endpoints intact. The [transfer queries](conditional-join-facts.smt2) establish these local facts. Compared with the existing pass, the scratch check removed five additional guards and narrowed 293 additional guards across 34 shaders. Conditional hits rose from 127 to 132. Replay is required before using this change in the runtime.

## Corpus sequence research

The [sequence ranking](shader-sequence-ranking.json) scanned 19,070 unique shaders and 37,783,577 native instructions with no SSA failures. It matched all 102 programs timed in 39 accepted B-1 reports. Of 1,119,320 adjacent legacy multiply pairs with the same SSA factor, block and execution mask, 1,113,135 are independent and 6,185 consume the preceding product. The independent pairs occur in 90 measured shaders covering 8.739 ms per frame of whole-shader work. There are 1,647,678 second products reusing a factor within eight instructions and only 585 repeated unordered operand pairs. The shared factor's zero test is the primary reuse opportunity. The same-execution-mask census finds 159 repeated first-lane reads and 321,539 repeated conditional-select masks, with zero identical selects in that window. Both currently have lower priority than guard reuse.

The highest-density eligible compute target is `2fe078146e7045ff` with 696 independent adjacent sites and 0.279 ms per frame. `d4f7cbbbf181e452.pixel` has 204 sites, several arithmetic and control-flow motifs, and 0.214 ms per frame. [Existing AMD compiler output](sequence-isa-mix.json) shows why the filter must consider more than total ISA instructions. On `90f66a7ce8cd6085`, the global OR form raises total instructions from 7,345 to 7,702 while reducing vector instructions from 4,806 to 4,642. On `2fe078146e7045ff`, it reduces total instructions from 65,707 to 64,530 while raising VGPR use from 145 to 161. These are compiler measurements. Neither establishes dispatch time.
