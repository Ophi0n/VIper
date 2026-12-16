# Capture, replay, and Autolab

Use PowerShell from the repository root. Start a game capture with a private copy of a working release package, the same revision of the capture build, and a fresh work directory outside the package and game. The examples use a Series S package and a local `$work` directory.

## Capture

```powershell
cargo build --locked --release -p viper-lab -p viper-probe
cargo build --locked --release -p larp --features capture
$lab = (Resolve-Path .\target\release\viper-lab.exe).Path
$probe = (Resolve-Path .\target\release\viper-probe.exe).Path
```

1. To choose targets, collect a warm baseline with `LARP_CARD_TIMES=1` and run `& $lab cardtimes <play.log> --out <directory>`. Rank programs by `coverage`, the cost across retained reports. Conditional medians omit reports where the program was absent.
2. Put the capture executable into `bin\larp.exe` in the private package. In a fresh shell set `LARP_D3D12_DRED=0`, `LARP_RECORD=<16-hex-hash>:p`, and `LARP_RECORD_PACKAGES_DIR` to an absolute, empty directory. Separate multiple targets with commas. `:pa` enables extra audit output. `LARP_RECORD_PACKAGES` limits packages per target and defaults to one. Preserve game settings, use a warm cache, and return to the in-world scene that uses the target.
3. Check `logs\play.log` for per-program outcomes. A package needs a `manifest.json` and all referenced blobs. A refusal or an absent program produces no replayable sample. `check-package` validates the manifest and blobs without using the GPU. Autolab also requires at least one expected output to compare.

```powershell
& $probe check-package $capture
& $probe adapters
& $probe replay $capture --adapter hardware --out "$work\verdicts.jsonl"
```

The release build with `--features capture` keeps the diagnostic build's heavy instrumentation out of the test. Stop GPU testing after a device removal or probe timeout and retain the failing logs locally.

Set `LARP_RECORD_DESCRIPTOR_FEEDBACK=1` for watched compute dispatches with unresolved direct title heap indices. A scout supplies candidate slots. A later dispatch copies candidate resources before and after execution and checks its own GPU feedback before publishing the package. A changed descriptor, unseen slot, or overflow causes a refusal. Heap-indexed samplers and dynamically indexed remapped tables are outside this mode's current coverage.

## Gameplay research

`scripts/capture/Research-Session.ps1` runs an opt-in Series S capture session with the packaged `bin/launch-research.ps1`. The launcher uses the release capture runner, honors the installed graphics settings, and forwards `LARP_RECORD*` plus the session log path in `VIPER_RESEARCH_RUN`. Place matching lab and probe executables in `bin/lab` and the runner commit on the first line of `RESEARCH-BUILD.txt`.

The [target queue](../../../scripts/capture/research-queue.json) ranks programs using measured CardTimes and exact variants. A session watches every eligible program with descriptor feedback enabled. Active replacements and quarantined programs are skipped. The recorder waits 120 presents, spaces attempts, and permits one readback at a time. Each package can use up to 128 MiB, and the session budget follows free space above the 512 MiB disk reserve. Live memory and disk checks defer attempts during pressure. Capture ends with gameplay or the optional `-CaptureSeconds` window, which starts with the first admitted attempt.

After gameplay, the script checks the packages, runs Verify's opcode coverage catalogue, and replays each baseline. Autolab times the listed variants when the baseline is exact. A nondeterministic hardware baseline quarantines that program in the work directory while other packages continue. The local `feedback.json` keeps qualified results and small consistent timing signals separately from promotion. Use `-Plan` to see the targets and quarantine, `-Resume` to finish queued packages, or `-Measure` to refresh Core's CardTimes. Hardware loss pauses GPU experiments through the local stop marker.

## Timing

```powershell
& $probe replay $capture --adapter hardware --time --aa --mode isolated --seed 7 --records "$work\isolated"
& $probe replay $capture --adapter hardware --time --aa --mode restored:4 --block-limit 8 --seed 7 --records "$work\restored"
```

- `isolated` records one timed invocation per sample. `restored:N` averages 2–16 individually timed invocations. Each restore occurs before its own timestamp pair.
- `chained:N` and `chained-barrier:N` reuse the mutated resource contents within each sample. The barrier orders UAV access between invocations. Use isolated or restored timings when the captured input bytes must be reinstated each time.
- `--restore-source vram` on `viper-probe replay` stages the packed restoration image into a GPU default-heap buffer outside timing. The default is `upload`. This is a control for restore traffic. Keep mode, block limit, seed, adapter, and clock unchanged across the comparison.
- A/A compares two copies of the baseline. Read `rounds.txt` and `records.jsonl` for the order and timing conditions when A/A is noisy. WARP and `--smoke` exercise the plumbing. The replay uses D3D12 queue timestamps. The `shader-clock` mode is unimplemented.

## Autolab

```powershell
& $lab autolab variants $capture --out "$work\variants"
& $lab autolab run $capture --probe $probe --package $package --out "$work\autolab" --seed 7
```

`autolab run` also accepts a directory of packages. It first compares captured outputs, then interleaves eligible variants and an A/A twin in at least two fresh probe processes. A winner needs faithful outputs, A/A equivalence in every process, and a paired B/A confidence interval beyond the configured threshold in every process. `--cost-of NAME=VALUE` times recognized exactness changes whose outputs differ and lists them separately from winners. Inspect `autolab.json`, `autolab.md`, and `program-options.txt`. `--mode restored:N` uses the grouped timing scope without an in-game gain estimate. For `isolated`, optional `--card-times <cardtimes.json>` gives a comparison against game timings.

## In-game verification

Use the generated PowerShell commands in `autolab.md` with `scripts/bench/Run-Bench.ps1`. Warm both sides, use the same save and route, keep `LARP_CARD_TIMES=1` on both sides, and apply `LARP_PROGRAM_OPTIONS` to B. The script records the randomized order and each round's run folders. Verify the series with the same options file.

```powershell
& $lab autolab verify $benchSeries --program-options "$work\autolab\program-options.txt" --out "$work\verify"
```

The verifier checks for pipeline compilation and for the expected per-program settings and digest. Compare the selected programs and overall frame times. Use complete paired rounds and review refusals or ambiguous verdicts before claiming a game-side gain. See the [benchmark runner](../../../scripts/bench/README.md) for command parameters.

## A measured replay

For dispatch `f8425d3c03df62a0`, the capture included four resources and two observable outputs. The original and the retranslated shader matched both output hashes on the RX 6700 XT. The hardware test used isolated dispatches, seed 41, two processes and a 2% threshold. Both A/A controls passed after 1,000 paired rounds each.

The two baseline measurements were 177.60 and 177.88 µs per dispatch. All seven variants matched the captured outputs. None passed the performance threshold. The four variants with `FMA_FORM=exact` took 2.30–2.32 times as long as baseline. These measurements cover a single dispatch and say nothing about whole-frame gains. [Archived experiment](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/capture-couverture.md)
