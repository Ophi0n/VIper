# Benchmark scripts

The A/B/A/B protocol of `docs/viper/07-protocole-de-mesure.md`, step 4, for a PC with a release package and the game. Windows PowerShell 5.1, no modules, no network. **Written on a Mac and not yet run on Windows: start with the self-test.**

```powershell
Set-ExecutionPolicy -Scope Process Bypass    # this window only
.\Summarize-Bench.ps1 -SelfTest              # parses samples\ (synthetic logs) and checks the numbers

# Two builds: one unpacked package each, CI's larp-release artifact unzipped over its bin\.
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Label translator -WhatIf   # prints the runs, starts nothing
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Label translator
# One build, two sets of LARP_* variables (LARP_CARD_TIMES=1 on both sides adds the card's time by program).
.\Run-Bench.ps1 -Package C:\larp-dev -EnvA @{} -EnvB @{ LARP_LOOP_EXIT = 0; LARP_JOIN_EDGES = 0 } -Label loop-exit

.\Summarize-Bench.ps1 -Path bench\translator # writes summary.csv and summary.md there
```

Defaults: `-Runs 3 -Seconds 180 -Launcher series-s.cmd -MinDraws 2000 -OutDir bench`. Runs go A-1, B-1, A-2, B-2, ...; each starts the package's launcher, you load the same save and drive the same route, and the script closes the game `-Seconds` after the first 5-second frame line with at least `-MinDraws` draws/frame (the world is on screen), so do not count on unsaved progress. Start each package once before measuring: a build with another shader cache key recompiles for many minutes on its first start.

`summary.md` compares the sides' medians with the run-to-run spread and says "not distinguishable from noise" when the difference is inside it; `summary.csv` has samples, median, mean, p5 and p95 for every run, side and metric. `samples\` holds invented numbers in the real line formats, nothing measured.
