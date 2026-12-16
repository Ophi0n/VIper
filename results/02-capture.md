# Campaign 17 — Diagnostic capture

The diagnostic package from commit 97ade3e warmed up with an isolated cache. The queue briefly stopped draining before entry into the city, then resumed and reached three consecutive in-game samples with zero pipelines being created. The capture run then started with the same package.

The capture recorded 42 in-game samples over 226 s. The median was **4.7 FPS**. The peak number of pipelines being created across those samples was zero. No device removal was reported. Logging in the diagnostic build was already limited to informational messages and targeted recorder traces. The graphics settings and Series S profile stayed the same.

| Program | Capture outcome | Median GPU time per frame during capture |
| --- | --- | ---: |
| 191ecaed66eea3b1 | No capture event observed. | Absent from samples |
| 90f66a7ce8cd6085 | No capture event observed. | Absent from samples |
| 915ed81ea580a276 | No capture event observed. | 0.873 ms across 32 samples |
| f8425d3c03df62a0 | Four identical rejection warnings. The descriptor resource differed from the bound resource. | 0.980 ms across 2 samples |
| df3aef23e6df0b24 | No capture event observed. | Absent from samples |

The recorder wrote no replayable packages. A program's presence in GPU timings does not prove that it reached a capture event. These results cannot establish how the step 3 variants perform. The logs and detailed calibration measurements remain local.
