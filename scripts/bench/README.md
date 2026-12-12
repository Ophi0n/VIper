# Benchmark and capture scripts

Run these scripts from `scripts/bench` in Windows PowerShell 5.1 or later. Each game trial uses the specified package launcher. Load the same save and play the same route. Choose a fresh label and warm each build before measuring.

## Paired performance runs

```powershell
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Label translator -WhatIf
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Runs 8 -Seed 1234 -Label translator
.\Summarize-Bench.ps1 -Path bench\translator
```

Use `-Package` with `-EnvA` and `-EnvB` to compare settings on one build. `-Sides A` or `-Sides B` runs a single side. By default the script runs six paired rounds, randomizes order within each round and closes the benchmark instance 180 seconds after the first frame report with at least 2,000 draws. Each run archives `play.log` and `run.json` under `<OutDir>\<Label>\<A|B>-<n>`. `-WhatIf` starts nothing and writes no run archive.

`Summarize-Bench.ps1` gives a descriptive summary. For a paired comparison with an interval and verdict, use `viper-lab results import bench` and `viper-lab results compare`. See [in-game verification](../../docs/viper/lab/autolab.md#in-game-verification).

## Short capture pilot

```powershell
$targets = '1234567890abcdef', '0123456789abcdef'
$envA = @{
    LARP_RECORD = '1234567890abcdef:p,0123456789abcdef:pa'
    LARP_RECORD_PACKAGES_DIR = 'D:\lab\fresh-pilot'
}
.\Run-Bench.ps1 -Package 'D:\lab\pkg-test' -EnvA $envA -Sides A -Runs 1 -Label capture-smoke `
    -CaptureSmokeTarget $targets -CaptureSmokeProbe 'D:\lab\bin\viper-probe.exe'
```

Use a new absolute capture folder outside the repository. The launcher must pass through `LARP_RECORD` and `LARP_RECORD_PACKAGES_DIR`. Each monitored hash uses `:p` for capture or `:pa` for capture with audit. Multiple targets require a probe that supports `check-package`.

The default deadlines are 480 seconds to menu readiness, 120 seconds from the menu to the first in-world report, then 30 seconds in the world. The pilot stops at the first fresh validated package, device removal, or expiry. A single target can also stop on an exact allowlisted refusal. Multiple targets retain refusals and keep checking within the same window. The supervisor closes only the game associated with the pilot and its launcher. Keep the archived logs and capture contents on this PC.

## Local checks

```powershell
.\Summarize-Bench.ps1 -SelfTest
.\Test-CaptureSmoke.ps1
```

Both checks use synthetic data. They do not start a game.
