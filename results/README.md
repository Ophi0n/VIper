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
