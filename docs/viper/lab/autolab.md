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
