# RX 6700 XT research, 11 December 2026

The existing hardware packet inventory contained 21 valid packets, representing one title shader and two distinct synthetic program IDs. One deliberately incomplete fixture failed validation.

[Capture queue](capture-queue.json) joins CardTimes, full-corpus Synth applicability, the actual RDNA 2 stage translations, and past producer outcomes. It covers 178 observed shaders. Of these, 142 pass static stage preflight. There are 24 structural blockers, four recorder-fix retries, four draw-coverage gaps, three replacement checks and one existing title replay. Live copy layout and companion stages still require a producer check. Accepted campaign 18 B-1 supplies primary timings. B-2 and B-3 only nominate exploratory targets.

Tune completed 2,400 offline evaluations across 67 shaders and retained 1,356 distinct candidate rows. On `2dc364df5d3278b8`, the composite `LARP_LEGACY_MUL_FORM=or LARP_SYNTH_RULES=mul24` reduced DXIL instructions from 4,524 to 4,330 and modeled maximum vector liveness from 66 to 63. Hardware cost and output fidelity need replay.

The packed corpus contained 19,050 unique containers and 37,777,079 reachable decoded instructions, with zero decoding failures. Operand-aware adjacent scans found 1,119,230 pairs of legacy multiplies that share an unchanged source register across 15,784 shaders. They also found 53,758 legacy multiplies immediately consuming a reciprocal, 61,180 consuming a reciprocal square root, and 4,882 consuming a square root. These are pattern counts. Rewriting them requires additional semantic and backend evidence. The two exact integer sequences from Synth had zero matches under their tested operand constraints.
