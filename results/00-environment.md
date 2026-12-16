# 00 — Measurement environment

| Field | Value |
| --- | --- |
| Start date | December 10, 2026, Europe/Paris |
| Pinned commit | `353754517d06642ffbb4cc85fecae83f9f8b9f8e` |
| GPU | AMD Radeon RX 6700 XT (1002:73df, Navi 22), 12 243 MiB of dedicated memory, SM 6.8, wave sizes 32–64 |
| Integrated GPU | No active integrated adapter was enumerated. WARP appeared as a software adapter. |
| Windows driver | 32.0.21045.29003 |
| AMD Software | The previous campaign identified Adrenalin 26.11.2. The CN component reported 25.10.45.29. The current marketing version was not reconfirmed. |
| AMD DX12 compiler | `amdxc64.dll` 8.18.10.0500 from the active driver package |
| CPU and RAM | Ryzen 5 5600G, 6 cores and 12 threads, 15.91 GiB |
| System | Windows 11 Pro build 26200. Balanced power plan. Developer Mode off. HAGS status unknown because the registry value was absent. |
| Radeon Chill | ADL2 reported that Chill was disabled globally. The game-specific profile was not checked. |
| Record & Stream | `DvrEnabled = 0` |
| Rust and Cargo | 1.98.1, x86_64-pc-windows-msvc |
| Radeon GPU Analyzer | 2.15.0.30, existing installation |
| Package profile | Series S, 1920 × 1080, FSR Balanced, sharpness 0.6, 60 FPS cap, frame generation off |

CI passed at the pinned commit. The `commit:` field in each `BUILD-INFO.txt` matches the commit above. Both `viper-lab` and `viper-probe` were built from this commit with `--locked`. GitHub Actions archived

| Artifact | `profile:` field | SHA-256 of `larp.exe` |
| --- | --- | --- |
| `larp-release` | `release (cargo build --release -p larp)` | `07DAD6EDCA35536F6AE556361041F671BC626A3656B64BEA79C9E07601BB7927` |
| `larp-capture` | `release with capture (cargo build --release -p larp --features capture)` | `AA80FF650F683005DE711154CF7288C33635215870E4082065FA3D563B7DA1AB` |
| `larp-diag` | `diag (cargo build --profile diag -p larp --features diagnostics)` | `4592209F8FD4908E9E7B250B70863E0BF9960EF69058838FA376A29501F951E9` |

Capture will use the release artifact built with the capture feature. The measurement package is a copy of the warm package from campaign 17. Before the binaries were replaced, the copy contained 107 871 files totaling 2.439 GiB. The installed executable’s SHA-256 matches the release artifact. The pipeline creation list, configuration file and game selection in the copy were checked against the originals. Correctness tests and independent static calculations started while the files were being copied.

| Input from campaign 17 | Inventory |
| --- | --- |
| Dump | 19 045 CDXIL files and 19 042 DXIL files, 1.018 GiB |
| CardTimes baseline | 102 hot programs |
| Baseline runs | A-1 came from the rerun. A-2 came from the second run, with the discrepancy recorded in campaign 17. |
| Warm-up log | Available. Includes the host model probe results. |
| Warm and diagnostic packages | Both available. Only the warm package was copied. |
