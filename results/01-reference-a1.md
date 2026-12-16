# Campaign 17 — First reference run

Step 1 paused after A-1. Warm-up reached three consecutive in-game samples with zero pipelines being created. The first attempt at A-2 stopped during startup, before entering the game world.

| A-1 metric | Value |
| --- | --- |
| Benchmark window | 180 s |
| In-game samples in the window | 34 |
| Median native frame rate | 25 FPS |
| Median frame time | 40 ms |
| Peak number of pipelines being created during the window | 0 |
| Device removal reported | No |
| Reason the benchmark ended | Window elapsed |

The run used the Series S profile at 1080p with FSR Balanced, a 60 FPS cap and frame generation off. GPU timing was enabled. The medians exclude the menu and game shutdown.

The first warm-up launch inherited a log level that filtered out too much information. A change to the lab launcher then gave the benchmark live access to the log. No variants were tested.
