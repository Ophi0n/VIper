# larp-amd

## About this fork: VIper

VIper is an independent performance and correctness research fork of [larp-amd](https://github.com/iceboerg00/larp-amd). It works on the shader translator (Xbox Series GPU machine code to DXIL) and on the CPU submission path, with the long-term goal of 60 FPS natively on an RX 6700 XT at 1080p: no frame generation, no quality loss. Everything below the VIper section is larp-amd's own user guide and still applies.

**Status, plainly.** All VIper engineering so far was done on a Mac with no Windows, no AMD GPU and no game files. Almost every performance figure in its documentation is either measured by other people (cited from upstream issues and pull requests) or an estimate. What this project has verified itself: type-checks; unit, differential and fuzz tests run without a GPU; and four green GitHub Actions runs on Windows (release and diagnostics builds, full workspace test suite, no GPU) for commits `e01f4d3`, `18aa212`, `fd855bb` and `0fe51a6` (the run for `53f9323` is in progress). No VIper change has been measured in the game yet; a first measurement campaign on an RX 6700 XT is prepared, not run.

Correctness work so far: a differential fuzzer of the shader translator (540,000 random console programs, three findings still open, a corpus of reduced programs, and a gate that a new translator transformation must pass), a test-only typed-IR proof of concept that derives its tools from one instruction table and found further discrepancies (open), five unsound rules of the uniformity analysis found in review and fixed, and a wave-faithful backend shown exact on synthetic programs by interpreters only. The details and the status of every finding are in the French documentation linked below.

What a tester can try on the `dev` branch (build it, or take the `larp-release` artifact of a CI run, and unzip it over a package's `bin\`). Each switch is an environment variable; translator switches are part of the shader cache key, so the first start after changing one rebuilds the shaders.

| Switch | Default | What it does | Evidence |
|---|---|---|---|
| `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES` | `1` on Windows | Loops leave through their own exit; fewer registers on AMD (larp-amd PR 911) | measured by others: -1.3 ms per frame on an RX 6700 XT |
| `LARP_OPT_SAMPLER_STANDS` | on | Lock-free check of sampler slots per draw | microbenchmark only; not measured in game |
| `LARP_OPT_INPUT_SAME`, `LARP_OPT_DRAW_TALLY`, `LARP_OPT_PIPELINE_KEEP`, `LARP_OPT_CARD_CLOCK` | on | Less work and fewer shared writes per draw and per submission | reviewed; not measured in game |
| `LARP_LEGACY_MUL_FORM` | unset | Experiment: which form of the console's `0 x anything = 0` multiply the driver folds (`or`, `minabs` exact; `masked`, `fast` not exact) | exact forms proven by differential tests; driver effect unknown |
| `LARP_FAST_LEGACY_MUL` | `0` | Plain multiply instead of the guarded one; not exact | upstream measurement of removing every guard: about -10% GPU time on the affected shaders |
| `LARP_SCALAR_MEMORY` | `0` | Uniform handles for scalar loads at proven addresses | **do not use**: not exact while the host may change a page directory entry during a list that reads it (the analysis's review fixes are in) |

Every `LARP_*` switch is described in [docs/environment-variables.md](docs/environment-variables.md). The VIper documentation, in French, is in [docs/viper/](docs/viper/README.md): where the frame time goes, the performance model, the translator's information loss, alternative architectures (including a documented negative result and the wave-faithful backend), the CPU path, the lab tools, the measurement protocol and campaign, the roadmap, a log of every lead tried, the partition-invariance design note and the typed IR (its technical annex is in English: [docs/viper/vir-design.md](docs/viper/vir-design.md)). Offline tools: [apps/viper-lab](apps/viper-lab/README.md) (shader statistics, Radeon GPU Analyzer backend, card-times summaries, an uncalibrated divergence model and its calibration command), `apps/viper-census` (shader container census), [crates/larp-shader/difftest](crates/larp-shader/difftest/README.md) (differential tests and fuzzer of the translator), [apps/viper-probe](apps/viper-probe/README.md) (runs the hardware probes on a D3D12 adapter; never run on a GPU yet, its first run is CI on WARP), [scripts/bench](scripts/bench/README.md) (A/B benchmark scripts, not yet run on Windows).

---

larp is a compatibility layer that runs Xbox Series titles natively on Windows, from files you supply. **larp-amd** is a fork of it that runs well on **AMD Radeon** cards (RX 6000, RX 7000, RX 9000), and it works on NVIDIA and Intel too.

**This repository contains no game files, code or assets.** You supply your own. larp-amd is not affiliated with or endorsed by any game developer or publisher.

**[⬇ Download the latest release](https://github.com/iceboerg00/larp-amd/releases/latest)** — one zip, ready to run.

---

## Quick start

1. **Unpack** the zip into a new, empty folder. Updating? Use a new folder too and copy your old `data\` folder into it (your saves and settings).
2. **Open `launcher.cmd`.**
3. On the **Start** tab: **Browse...** to the folder with your files, then press **"Use the recommended settings for this PC"**.
4. Press **Start game**.

The first start builds the shaders for your card once. That takes 10–30 minutes, and the panel at the top counts it; nothing is frozen. Later starts take seconds.

While running: **F10** opens the graphics settings (the same as the launcher's Graphics tab), **F9** shows the frame rate and memory use.

| Your card | Console the launcher picks |
|---|---|
| 12 GB or more | Xbox Series X: the full picture |
| 8–10 GB | Xbox Series S: lower detail, textures one level down |

Laptops and PCs with a CPU's built-in graphics: in **Windows Settings → System → Display → Graphics**, set `bin\larp.exe` to **High performance**.

---

## The launcher

| Tab | What is there |
|---|---|
| **Start** | Folder with your files, recommended settings for your PC, console, language |
| **Graphics** | Resolution (ultrawide included), display, frame-rate cap, upscaler, frame generation, low latency, detail |
| **Controls** | Mouse and keyboard, button prompts (key caps, PlayStation, Xbox), your keys |
| **Problems** | One fix per symptom, expert settings apart, one button back to the defaults |

Every setting says what it does under it. Options that do nothing on your card are hidden.

**Frame generation:** Intel XeSS 2x by default, on every card. FSR 2x is one pick away and is then paced by AMD's own swap chain.

---

## Something goes wrong?

| Symptom | What to do |
|---|---|
| Crash while the shaders are built (RX 9000, `amdxc64.dll`) | Fixed in 4.6. Using an older build? Set **Problems → Shader wave width → 32**. |
| Crash right after the shaders, or later: `exit -2005270523` (the graphics card lost) | Keep **Problems → GPU crash data** on: larp learns from the crash and the next start avoids it. Still happening? Send the logs. |
| Short stutters while driving | **Problems → Pipeline wait → 8 ms** |
| Map or pause menu stays blue (8 GB cards) | Fixed in 4.6; else set `stream_budget = default` in `options.ini` |
| FSR frame generation stutters, flickers or shows black frames | **Problems → Frame generation pacing → larp**, and turn off AMD Adrenalin's global Anti-Lag for larp |
| "memory allocation of ... bytes failed" | Set Windows' page file to "System managed" (larp needs about 11 GB) |
| RX 5000, Vega or GTX 10 cards | Not supported: mesh shaders are needed (RX 6000 / RTX 2000 or newer) |

**Reporting a bug:** in the launcher press **"Zip logs for a report"** (your Windows user name is taken out) and attach the zip to an [issue](https://github.com/iceboerg00/larp-amd/issues), with your card, driver version, CPU, RAM and the console you play as.

> ⚠️ **Never run commands or scripts posted in issue comments**, especially lines with `iex`, `irm` or `powershell`. Bot accounts post malware here disguised as fixes. Real fixes come in a release.

---

## Building from source

Windows 10/11 x64, Rust (`rust-toolchain.toml` picks the version), Visual Studio 2022 C++ build tools and the Windows SDK (`dxc.exe`).

```powershell
cargo build --release -p larp
```

Copy `target\release\larp.exe` into the `bin\` folder of a release package. Every `LARP_*` switch is listed in [docs/environment-variables.md](docs/environment-variables.md).

---

## Credits and license

- **[larp](https://github.com/larpcity/larp)** and the **[gamingwithhomie/larp](https://github.com/gamingwithhomie/larp)** fork this one builds on, with their contributors.
- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and contributors, the base of larp.
- **[Darner](https://github.com/tyr0nsur/Darner)** (DualSense, button prompts, mouse camera) and **MrEikka/jaxe** (RX 6000 fixes).
- Everyone whose pull requests are in larp-amd: see the [contributors](https://github.com/iceboerg00/larp-amd/graphs/contributors) and each release's notes.

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE).
