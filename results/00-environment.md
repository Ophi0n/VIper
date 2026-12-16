# Campaign 17 — Environment

| Setting | Value |
| --- | --- |
| Date | 2026-12-10 |
| Commit under test | 97ade3e34ceaa1294a37d8fc0db6dadff14381e9 |
| CI | Archived run passed |
| Packages | larp-release used the release profile. larp-diag used the diag profile with diagnostics enabled. Both BUILD-INFO files listed the pinned commit. |
| GPU | Radeon RX 6700 XT, 12 GiB |
| Driver | 32.0.21045.29003 |
| AMD Software | Local component version 25.10.45.29. Campaign 15 recorded Adrenalin 26.11.2. |
| CPU | Ryzen 5 5600G, 6 cores, 12 threads |
| Visible memory | 15.91 GiB |
| Windows | Windows 11 Pro, build 26200 |
| Rust and Cargo | 1.98.1, x86_64-pc-windows-msvc |
| HAGS | Unknown. The HwSchMode preference was absent. |
| Developer Mode | Disabled |
| iGPU | Windows showed no iGPU. The BIOS setting was not checked. |
| Radeon Chill | ADL reported that Chill was disabled globally. No application profile was checked. |
| Record & Stream | The DvrEnabled user preference was set to 0 before warm-up. Automatic captures were already disabled. |
| Benchmark profile | Series S, 1920 × 1080, FSR Balanced, sharpness 0.6, 60 FPS cap, frame generation off, default directional shadows |
| Storage | Game files on SSD. Benchmark packages, logs and caches on HDD. All runs used the same locations. |

The local release builds of viper-lab and viper-probe used Cargo in locked mode. The compiler reported a mismatch between the translation manifest and the source files. The cache key uses the source files. The builds and the synthetic Summarize-Bench test passed. This step included no in-game measurements.
