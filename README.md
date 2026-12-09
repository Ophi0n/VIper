# larp-amd

## About this fork: VIper

*VIper — Less overhead. More power.*

VIper is an independent performance and correctness research fork of [larp-amd](https://github.com/iceboerg00/larp-amd). It works on the shader translator (Xbox Series GPU machine code to DXIL) and on the CPU submission path, with the long-term goal of 60 FPS natively on an RX 6700 XT at 1080p: no frame generation, no quality loss. Everything below the VIper section is larp-amd's own user guide and still applies.

**Status, plainly.** VIper's engineering was done on a Mac with no Windows, no AMD GPU and no game files. A first measurement campaign then ran on the owner's PC (RX 6700 XT, Ryzen 5 5600G, 16 GB; build `bd18db8`, 9 December 2026). Its in-game session ran while 26,000 to 36,000 pipelines were still compiling and with instrumentation on, so it is not a clean reference. Measured there: 45.55 ms a frame, of which the graphics queue worked 31.03 ms and stood idle 15.53 ms between its lists; the two shadow programs an earlier audit ranked first do not dominate on this card (1.03 ms a frame, and one absent from the heaviest list); `v_mul_legacy_f32` is 13.55% of the title's console instructions and AMD's compiler folds none of the translator's forms of it. Whether the card's idle time is on the frame's critical path is not measured yet. Every other figure in the documentation is labelled as measured by others, verified here (tests and CI without a GPU: every merged state up to `1f079d6` built and passed on Windows; the run for the current head `523465e` is in progress), estimated, or a hypothesis. No VIper change made after `bd18db8` has been measured in game; a second, warm-cache campaign is prepared.

Correctness work so far: a differential fuzzer of the shader translator with a corpus of reduced programs and a gate that a new translator transformation must pass (its three findings are fixed; one fix makes the translator refuse programs it used to mistranslate); a test-only typed-IR proof of concept whose wave-faithful emission matched the console on the owner's card where the per-lane one did not; a partition-invariance analysis checked by a metamorphic test on synthetic programs (its theorem is not proven); five unsound rules of the uniformity analysis found in review and fixed. The details and the status of every finding are in the French documentation linked below.

What a tester can try on the `dev` branch (build it, or take the `larp-release` artifact of a CI run, and unzip it over a package's `bin\`). Each switch is an environment variable; translator switches are part of the shader cache key, so the first start after changing one rebuilds the shaders.

| Switch | Default | What it does | Evidence |
|---|---|---|---|
| `LARP_LOOP_EXIT`, `LARP_JOIN_EDGES` | `1` on Windows | Loops leave through their own exit; fewer registers on AMD (larp-amd PR 911) | measured by others: -1.3 ms per frame on an RX 6700 XT |
| `LARP_OPT_SAMPLER_STANDS` | on | Lock-free check of sampler slots per draw | microbenchmark only; not measured in game |
| `LARP_OPT_INPUT_SAME`, `LARP_OPT_DRAW_TALLY`, `LARP_OPT_PIPELINE_KEEP`, `LARP_OPT_CARD_CLOCK` | on | Less work and fewer shared writes per draw and per submission | reviewed; not measured in game |
| `LARP_AMD_WIDEN` | `default` (`39f0e9aeb156a61c`) | AMD cards: the listed compute programs take the branches around a joined descriptor for the whole wave instead of a non-uniform handle (ported from the `missionaryj/lisan-al-gaib` fork); `off` for larp-amd's behaviour | measured by that fork's author on an RX 7700 XT: 1.20 to 0.74 ms a frame for that program; not measured here |
| `LARP_LEGACY_MUL_PROOFS` | `0` | `1` leaves out the zero tests of the console's `0 x anything = 0` multiply that a sign/zero/finiteness analysis proves unneeded; exact | rules checked, fuzz gate passed; effect on the title unknown |
| `LARP_FAST_LEGACY_MUL` | `0` | `1`: plain multiply instead of the guarded one; `guarded` (ported from the `missionaryj/lisan-al-gaib` fork): the guard kept only behind divisions, exp, log and roots. Neither is exact (`0 x inf` or NaN gives NaN, a zero by a number of the other sign gives `-0`) | upstream measurement of removing every guard: about -10% GPU time on the affected shaders; `guarded`: -11.7% GPU time on the programs that fork's author measured, fps within noise |
| `LARP_FMA_FORM` | `fmad` | Experiment: the form of the console's fused multiply-add (`fast`, `split`); none is exact unless the driver fuses | the owner's driver compiled the default form unfused (probe listings) |
| `LARP_LEGACY_MUL_FORM` | unset | Experiment: which form of the console's `0 x anything = 0` multiply the driver folds (`or`, `minabs` exact; `masked`, `fast` not exact) | exact forms proven by differential tests; the owner's driver folds none of them |
| `LARP_WAVE_FLOW` | unset | `proven`: compute-shader regions proven to store the same whatever lanes a wave holds are taken by the whole wave | checked against the interpreters only; never run on a card or through a driver compiler |
| `LARP_FED_GPU_UPLOAD` | off | `1`: the title's graphics heap written straight into card memory, no copy-queue copy (larp-amd pull request 832); needs GPU upload heaps | measured by others; never run here, hence opt-in |
| `LARP_SCALAR_MEMORY` | `0` | Uniform handles for scalar loads at proven addresses | **do not use**: not exact while the host may change a page directory entry during a list that reads it (the analysis's review fixes are in) |

Every `LARP_*` switch is described in [docs/environment-variables.md](docs/environment-variables.md). The VIper documentation, in French, is in [docs/viper/](docs/viper/README.md): where the frame time goes (now measured on the owner's card), the performance model and how it held against the measurement, the translator's information loss, alternative architectures (including a documented negative result and the wave-faithful backend), the CPU path, the lab tools, the measurement protocol and the two campaigns, the roadmap, a log of every lead tried, refuted or confirmed, partition invariance and wave-wide control flow, the card's waits, and the typed IR (its technical annex is in English: [docs/viper/vir-design.md](docs/viper/vir-design.md)). Offline tools: [apps/viper-lab](apps/viper-lab/README.md) (shader statistics, Radeon GPU Analyzer backend, card-times summaries with a critical-path section, a divergence model whose first calibration was not good enough to use, and its calibration command), `apps/viper-census` (shader container census), [crates/larp-shader/difftest](crates/larp-shader/difftest/README.md) (differential tests, fuzzer and partition tests of the translator), [apps/viper-probe](apps/viper-probe/README.md) (runs the hardware probes on a D3D12 adapter; run on the owner's RX 6700 XT), [scripts/bench](scripts/bench/README.md) (A/B benchmark scripts, not yet run on Windows as far as the project knows).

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
