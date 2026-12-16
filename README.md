<p align="center">
  <img src="docs/assets/viper.png" width="158" alt="VIper's coral and gold cobra">
</p>

<h1 align="center">VIper</h1>

<p align="center">
  A Windows D3D12 runtime for an Xbox Series title, with a shader lab you can use after the game closes.
</p>

<p align="center">
  <a href="https://github.com/Ophi0n/VIper/releases/latest">Latest release</a> ·
  <a href="#inside-the-lab">Inside the lab</a> ·
  <a href="#frame-times">Frame times</a> ·
  <a href="#build-and-test">Build and test</a> ·
  <a href="#community">Community</a>
</p>

## Inside the lab

**What would you change if you could replay the same 178 microseconds of GPU work a thousand times?**

VIper builds on LarpCity. Its experimental capture build can save a compute dispatch with its inputs and expected outputs. You can close the game, change the shader translator, then replay that exact workload on your GPU.

On a Radeon RX 6700 XT, [one captured dispatch](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/capture-couverture.md) took about **178 µs**. All seven alternative translations reproduced both outputs. None beat the original. Four took over twice as long. That was a useful result to get without playing the same scene seven more times.

| If you want to… | Start here |
| --- | --- |
| Find expensive work | [Core](scripts/capture/research-queue.json) ranks targets by measured GPU time across frames. |
| Try a different translation | [Synth and Verify](docs/viper/nuit/oracles.md) search for equivalent rewrites, check their assumptions and keep counterexamples. |
| Test it on hardware | [Autolab](docs/viper/lab/autolab.md) checks outputs, measures noise against a copy of the baseline and times variants in pairs. |

**Does a faster translation on RDNA 2 still win on another GPU?** Forks can share [rewrite rules](docs/viper/nuit/synth/rules.jsonl) and synthetic tests, then measure them against local captures. The [session script](scripts/capture/Research-Session.ps1) sets unstable samples aside so the rest of the queue can run. Capture coverage is still partial. Keep game files, captures, saves and raw logs private.

## Frame times

On one scripted camera sequence, VIper's median frame took **33.80 ms** against **40.92 ms** for standalone LarpCity. GPU busy time barely moved. The biggest change was in PresentMon's GPU wait metric, a reason to investigate scheduling before rewriting more shaders.

![LarpCity and VIper on an RX 6700 XT. Median frame times were 40.92 and 33.80 ms, with 99th percentiles of 50.44 and 38.98 ms.](docs/assets/frame-times.svg)

**One PC, one scene.** Ryzen 5 5600G · RX 6700 XT · 16 GiB · 1080p output · FSR Balanced · hardware RT on · frame generation off. Each VIper value is the median of three runs. LarpCity has one control run.

<details>
<summary>Builds, settings and measurement limits</summary>

[Standalone LarpCity](https://github.com/Ophi0n/VIper/commit/5b16ba563d14d868eba2a9e355187019272ecb21) and [VIper](https://github.com/Ophi0n/VIper/commit/77a0e6300c7447d32623e84c48d00c3b0d81fac6) used the same save, Series S profile, 60 FPS cap, object detail distance 1, eight recording workers and async compute off. VIper enabled `LARP_OPT_RECORD_PRIORITY=1` and `LARP_DEFER_CACHED_COMPUTE=1`. The first raises recording thread priority. The second defers unused cached compute pipelines and can cause a first-use hitch.

After warming the camera path, a script ran six two-second pans. PresentMon sampled the main swap chain for about 65 seconds per run. Only the initial interval was excluded. Percentiles use linear interpolation. VIper's P99 ranged from 38.30 to 46.35 ms. The GPU medians are independent and cannot be added to reconstruct a frame. Draw counts varied. These runs do not establish pixel identity, input latency or a general speedup.

[Run summaries](docs/assets/passes.csv) · [Chart generator](docs/assets/plot.py)

</details>

<details>
<summary>Victory Bogdy 2.4.0 · similar averages, different hitches</summary>

In a separate 100-second test, [VIper](https://github.com/Ophi0n/VIper/commit/bbc70ad8e5aab1aafbcd58386016f2d913264a83) averaged **29.52 FPS** and Victory Bogdy 2.4.0 (`d188cf0a`) **29.89 FPS**. VIper had fewer frames above 50 ms but the longest single frame, 87.54 ms against 79.53 ms.

![Slowest frame in each second. VIper recorded two frames above 50 ms and Bogdy recorded eighteen. Gold bars mark seconds with a long frame.](docs/assets/pacing.svg)

**The rendering conditions differed.** Same save, FSR Balanced and frame generation off. VIper presented at 1920 × 1080 with independent flip and reduced distant texture detail. Bogdy used 1920 × 1050 with composed flip. Its 1080p retry hung before measurement. One run each cannot settle which is faster.

The useful discovery was how each runtime interpreted a 3,500 MiB streaming budget. VIper capped the whole pool. Bogdy kept 3,977 MiB available and applied the target to individual categories. That inspired [VIper's opt-in streaming experiment](crates/larp-gpu/src/pager.rs) (`LARP_STREAM_NATIVE_POOL=1`). The chart predates that change.

[One-second summaries](docs/assets/pacing.csv) · Each bar is the maximum PresentMon frame time in that second, 40–140 seconds after the scheduled camera start. Run `python docs/assets/plot.py` to rebuild both figures.

</details>

<details>
<summary>VODKA · a different approach to CPU scheduling</summary>

[VODKA 0.7.0](https://github.com/Ophi0n/VIper/blob/viper/larpcity-foundation/docs/viper/vodka.md) batches calls into streams for workers to translate in parallel. VIper's measured profile instead prioritized recording threads. A useful comparison would measure the time saved at submission against the cost of copying and joining those streams.

[VODKA's published comparison](https://github.com/skuza-oss/vodka/blob/0f331e0875b1fec4acfb663a098a4d4bd7bc0fdc/README.md#performance) used version 0.4.0, a Ryzen 5 7600, RTX 3070 and DLSS Quality. There is no matched VODKA run on this Radeon.

</details>

## Build and test

On Windows x64, use [rustup](https://rustup.rs/) with the [pinned toolchain](rust-toolchain.toml), Visual Studio C++ Build Tools and a Windows SDK with DXC. Try the lab from PowerShell without any game files.

```powershell
cargo build --locked --release -p viper-lab -p viper-probe
.\target\release\viper-lab.exe synth list --set viper
.\target\release\viper-probe.exe adapters
```

<details>
<summary>Build the runtime or run the lab tests</summary>

```powershell
cargo build --locked --release -p larp
cargo test --locked --release -p viper-record -p viper-capture -p viper-synth -p viper-lab -p viper-probe
```

The [Windows update](https://github.com/Ophi0n/VIper/releases/latest) requires an existing compatible FULL package. For a source build, place `target\release\larp.exe` and the matching `target\shader-replace\` under `bin\` in a separate copy of that package. Run `configure.cmd`, then `series-s.cmd` or `series-x.cmd`. Stage this build before [building with capture](docs/viper/lab/autolab.md). Both builds write the same executable name.

The repository does not include game files. Supply your own lawfully obtained copy. VIper is independent of the game's developer and publisher.

[Package layout](docs/setup-and-quickstart.md) · [Source map](docs/architecture.md) · [Lab guide](docs/viper/README.md)

</details>

## Community

VIper began as a personal experiment. I’m sharing it because I’d love to see what you discover on different hardware.

[Pull requests](CONTRIBUTING.md) are welcome. I may publish occasional updates, but I can’t promise a review or a merge. If you want to keep building on an idea, start a fork and share it with the community.

**Feel free to fork, experiment, improve things, and take this project further than I ever could.**

**Ophion** · [Fluxer](https://fluxer.com/) `Ophion#1082` · [GitHub](https://github.com/Ophi0n)

---

[GPL-3.0-or-later](LICENSE) · [Report a security issue](SECURITY.md)

Built on the work of LarpCity, Larp-AMD, CNF, VIctory, Darner and their [contributors](AUTHORS.md).
