# 08b — Capturing high-cost programs

The capture used the package with warm caches and a release build with the capture feature enabled. The release profile used for measurements includes the short GPU removal markers.

The ranking uses the accepted instrumented runs from campaign 18. The lower bound averages the cost across all reports.

| Target program | Reports | Minimum cost (ms/frame) | Maximum cost (ms/frame) |
| --- | ---: | ---: | ---: |
| 90f66a7ce8cd6085.compute | 37 / 39 | 0.926 | 0.934 |
| 39f0e9aeb156a61c.compute | 39 / 39 | 0.476 | 0.476 |
| df3aef23e6df0b24.compute | 22 / 39 | 0.388 | 0.457 |
| 6d7fe7745ab9c6d8.compute | 39 / 39 | 0.355 | 0.355 |
| a53a7977fe762268.compute | 39 / 39 | 0.285 | 0.285 |
| 43e24028d4a1faef.pixel | 39 / 39 | 0.323 | 0.323 |
| 7c649c422f6208e4.pixel | 39 / 39 | 0.307 | 0.307 |
| 64ea0f3428db6a24.pixel | 34 / 39 | 0.295 | 0.309 |
| 43fc2af1f70920f1.pixel | 34 / 39 | 0.281 | 0.292 |
| d9fcb8a4425fc59b.pixel | 36 / 39 | 0.273 | 0.280 |

## Run validation

| Metric | Value |
| --- | --- |
| End condition | window elapsed |
| Timed window | 180 s |
| Capture binary SHA-256 | matched the pinned artifact |
| Release binary restored | SHA-256 verified |
| GPU timing | active in the log |
| Targets passed to the launcher | matched the table |
| Input enabled at the menu | observed |
| Reports showing compilation within the window | 0 of 35 |
| Peak number of pipelines compiling within the window | 0 |
| Enhanced DRED warning | absent |
| GPU removal log lines | 0 |
| Free space on drive D before capture (GiB) | 18.73 |
| Data written to the capture directory (MiB) | 0.00 |
| Manifests found | 0 |
| Unreadable manifests or unexpected formats | 0 |

Cache key

- shader cache: keyed by the outputs the translation manifest names for its programs, any other program by the translator's sources: a change to its code translates again only where it changes what is made programs=19048

- shader cache: served from the cache so far hits=20000 misses=0 verified_misses=0

## Periodic capture summary

The last summary covers 17317 presented frames. The capture counters are cumulative from the start of the session.

- 90f66a7ce8cd6085 in 3840 frames, 0 dispatched directly, 3840 indirectly, 0 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 3703 x slot 737877: a texture that is not its title resource's host copy, 137 x slot 738347: a texture that is not its title resource's host copy
- 39f0e9aeb156a61c in 3840 frames, 3840 dispatched directly, 0 indirectly, 0 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 137 x slot 737933: a texture that is not its title resource's host copy, 3703 x slot 742618: a texture that is not its title resource's host copy
- df3aef23e6df0b24 in 3840 frames, 0 dispatched directly, 3840 indirectly, 0 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 3703 x slot 737877: a texture that is not its title resource's host copy, 137 x slot 738347: a texture that is not its title resource's host copy
- 6d7fe7745ab9c6d8 in 3840 frames, 0 dispatched directly, 11345 indirectly, 0 drawn, 0 of them dropped before the hook; 11307 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 11307 x it reads title memory by address or traces structures
- a53a7977fe762268 in 3840 frames, 0 dispatched directly, 7678 indirectly, 0 drawn, 0 of them dropped before the hook; 7678 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 273 x slot 738086: a texture that is not its title resource's host copy, 7405 x slot 739269: a texture that is not its title resource's host copy
- 43e24028d4a1faef never dispatched nor drawn
- 7c649c422f6208e4 in 3840 frames, 0 dispatched directly, 0 indirectly, 3840 drawn, 0 of them dropped before the hook; 3840 plans entered, 0 packages started, 0 written, 0 lost, 0 pending; not made: 137 x slot 738328: a texture that is not its title resource's host copy, 3703 x slot 745202: a texture that is not its title resource's host copy
- 64ea0f3428db6a24 never dispatched nor drawn
- 43fc2af1f70920f1 never dispatched nor drawn
- d9fcb8a4425fc59b never dispatched nor drawn

## Changes in outcome by frame

- Program 90f66a7ce8cd6085, first frame 0. neither dispatched nor drawn
- Program 39f0e9aeb156a61c, first frame 0. neither dispatched nor drawn
- Program df3aef23e6df0b24, first frame 0. neither dispatched nor drawn
- Program 6d7fe7745ab9c6d8, first frame 0. neither dispatched nor drawn
- Program a53a7977fe762268, first frame 0. neither dispatched nor drawn
- Program 43e24028d4a1faef, first frame 0. neither dispatched nor drawn
- Program 7c649c422f6208e4, first frame 0. neither dispatched nor drawn
- Program 64ea0f3428db6a24, first frame 0. neither dispatched nor drawn
- Program 43fc2af1f70920f1, first frame 0. neither dispatched nor drawn
- Program d9fcb8a4425fc59b, first frame 0. neither dispatched nor drawn
- Program 90f66a7ce8cd6085, first frame 13369. 90f66a7ce8cd6085 dispatched indirectly, not packaged, slot 738347: a texture that is not its title resource's host copy
- Program 39f0e9aeb156a61c, first frame 13369. 39f0e9aeb156a61c dispatched directly, not packaged, slot 737933: a texture that is not its title resource's host copy
- Program df3aef23e6df0b24, first frame 13369. df3aef23e6df0b24 dispatched indirectly, not packaged, slot 738347: a texture that is not its title resource's host copy
- Program 6d7fe7745ab9c6d8, first frame 13369. 6d7fe7745ab9c6d8 dispatched indirectly, not packaged, it reads title memory by address or traces structures
- Program a53a7977fe762268, first frame 13369. a53a7977fe762268 dispatched indirectly, not packaged, slot 738086: a texture that is not its title resource's host copy
- Program 7c649c422f6208e4, first frame 13369. 7c649c422f6208e4 drawn, not packaged, slot 738328: a texture that is not its title resource's host copy
- Program 90f66a7ce8cd6085, first frame 13614. 90f66a7ce8cd6085 dispatched indirectly, not packaged, slot 737877: a texture that is not its title resource's host copy
- Program 39f0e9aeb156a61c, first frame 13614. 39f0e9aeb156a61c dispatched directly, not packaged, slot 742618: a texture that is not its title resource's host copy
- Program df3aef23e6df0b24, first frame 13614. df3aef23e6df0b24 dispatched indirectly, not packaged, slot 737877: a texture that is not its title resource's host copy
- Program a53a7977fe762268, first frame 13614. a53a7977fe762268 dispatched indirectly, not packaged, slot 739269: a texture that is not its title resource's host copy
- Program 7c649c422f6208e4, first frame 13614. 7c649c422f6208e4 drawn, not packaged, slot 745202: a texture that is not its title resource's host copy

## Writes and refusals

- Program 6d7fe7745ab9c6d8, 4 occurrences. dispatch package: not written, it reads title memory by address or traces structures
- Program 39f0e9aeb156a61c, 4 occurrences. dispatch package: not written, slot 737933: a texture that is not its title resource's host copy
- Program a53a7977fe762268, 4 occurrences. dispatch package: not written, slot 738086: a texture that is not its title resource's host copy
- Program 90f66a7ce8cd6085, 4 occurrences. dispatch package: not written, slot 738347: a texture that is not its title resource's host copy
- Program df3aef23e6df0b24, 4 occurrences. dispatch package: not written, slot 738347: a texture that is not its title resource's host copy
- Program 7c649c422f6208e4, 4 occurrences. dispatch package: not written, slot 738328: a texture that is not its title resource's host copy

## Package schemas

No recognized manifest.

Step 8c covers hash validation and the replay verdict.

## GPU timings during capture

| Median | Capture run | Campaign 18 B runs |
| --- | ---: | ---: |
| FPS | 21.80 | 25.30 |
| ms/frame | 45.900 | 39.600 |

The difference between these sessions gives a rough indication of capture overhead. The runs were unpaired.

| Target program | Reports | Minimum cost (ms/frame) | Maximum cost (ms/frame) |
| --- | ---: | ---: | ---: |
| 90f66a7ce8cd6085.compute | 39 / 39 | 0.000 | 0.000 |
| 39f0e9aeb156a61c.compute | 39 / 39 | 0.489 | 0.489 |
| df3aef23e6df0b24.compute | 39 / 39 | 0.000 | 0.000 |
| 6d7fe7745ab9c6d8.compute | 39 / 39 | 0.381 | 0.381 |
| a53a7977fe762268.compute | 39 / 39 | 0.328 | 0.328 |
| 43e24028d4a1faef.pixel | 39 / 39 | 0.337 | 0.337 |
| 7c649c422f6208e4.pixel | 39 / 39 | 0.309 | 0.309 |
| 64ea0f3428db6a24.pixel | 39 / 39 | 0.396 | 0.396 |
| 43fc2af1f70920f1.pixel | 39 / 39 | 0.283 | 0.283 |
| d9fcb8a4425fc59b.pixel | 39 / 39 | 0.327 | 0.327 |

Replay requires at least one captured package.

## Why capture failed

The final summary records **26,703 indirect dispatches**, **3,840 direct dispatches** and **3,840 draws** for the selected targets. Of **34,345 capture plans** started, **23,038** failed because the descriptor texture differed from the expected host copy. Another **11,307** failed because the program accesses game memory by address or traces structures. The remaining indirect calls were counted without entering the planning stage. No package reached the copy stage.

The indirect path in VIper 18 counts calls and starts preparing packages. For the five targets with texture mismatches, the first descriptor ownership check had already found the live resource. The second check in `view_of` requires the resolved texture to be exactly the one `host_texture` returns for the game resource. The log cannot distinguish a missing texture association from a different texture copy. The placed texture path warrants investigation because it registers a host texture with a game resource ID of zero. [Descriptor checks](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/passrec/package.rs#L238-L300) · [Placed textures](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/descriptor/host.rs#L3555-L3582)

CardTimes measured nonzero GPU time in all 39 retained reports for each of the four pixel programs that the recorder labeled “never dispatched nor drawn”. The capture counter alone cannot establish that these programs were absent from rendering. Check which draw paths the recorder covers and how it assigns shader stages. CardTimes groups timings by the last stage in the pipeline. For calls that reach its hook, the recorder uses the first monitored stage it finds. The precise difference in coverage remains unknown. [CardTimes aggregation](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/cardzones.rs#L828-L860) · [Captured stage selection](https://github.com/Ophi0n/VIper/blob/353754517d06642ffbb4cc85fecae83f9f8b9f8e/crates/larp-gpu/src/passrec/package.rs#L807-L836)
