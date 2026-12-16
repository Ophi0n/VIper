# VIper Autolab — RX 6700 XT

Campaign 17 began on December 10, 2026 at commit 97ade3e and stopped after step 2. Its result is the [step 1 ranking of five compute programs](01-programs.md).

## Measurements

- A-1 recorded a median of 25.0 native FPS over 180 s. Its pipeline queue stayed at zero throughout the window.
- A-2 recorded a median of 25.2 native FPS over 180 s. One of the 35 samples showed **one pipeline being created** at **174.9 s**. The combined step 1 ranking includes the full run as a documented exception to the warm-cache protocol.
- The measurement windows exclude the menu and game shutdown. The ranking reports how many samples listed each program.
- The [diagnostic capture](02-capture.md) ran for 226 s in-game on the diagnostic build. All samples showed zero pipelines being created. The recorder wrote no replayable packages.

| Program | Capture outcome |
| --- | --- |
| 191ecaed66eea3b1 | No capture event observed. Absent from the GPU timing samples during capture. |
| 90f66a7ce8cd6085 | No capture event observed. Absent from the GPU timing samples during capture. |
| 915ed81ea580a276 | No capture event observed. Present in 32 GPU timing samples during capture. |
| f8425d3c03df62a0 | Four identical rejection warnings. The descriptor resource differed from the bound resource. |
| df3aef23e6df0b24 | No capture event observed. Absent from the GPU timing samples during capture. |

## Steps skipped

- **Step 3, replay.** No capture package was available to generate and replay variants.
- **Step 4, in-game verification.** There was no capture package and no variant had qualified through replay.

## Estimates

The campaign produced no estimate of performance gains from variants.

## Post-campaign analysis

The [capture failure analysis](analyse-echec-capture.md) covers temporary descriptor resolution, indirect dispatch coverage, the visibility of the five programs and diagnostic build overhead. It draws on local data and offline checks. The step 1 ranking remains the campaign result.
