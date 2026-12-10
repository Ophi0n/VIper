# Benchmark scripts

The A/B protocol of `docs/viper/07-protocole-de-mesure.md`, step 4, for a PC with a release package and the game. Windows PowerShell 5.1, no modules, no network. **Written on a Mac and not yet run on a game: start with the self-test.** The CI only dry-runs `Run-Bench.ps1` with `-WhatIf` on a fake package.

```powershell
Set-ExecutionPolicy -Scope Process Bypass    # this window only
.\Summarize-Bench.ps1 -SelfTest              # parses samples\ (synthetic logs) and checks the numbers

# Two builds: one unpacked package each, CI's larp-release artifact unzipped over its bin\.
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Label translator -WhatIf   # prints the runs, starts nothing
.\Run-Bench.ps1 -PackageA C:\larp-dev -PackageB C:\larp-branch -Runs 8 -Seed 1234 -Label translator
# One build, two sets of LARP_* variables (LARP_CARD_TIMES=1 on both sides adds the card's time by program).
.\Run-Bench.ps1 -Package C:\larp-dev -EnvA @{} -EnvB @{ LARP_LOOP_EXIT = 0; LARP_JOIN_EDGES = 0 } -Runs 8 -Label loop-exit
# One side alone (a reference run, a dry run): -Sides A or -Sides B.
.\Run-Bench.ps1 -Package C:\larp-dev -EnvA @{ LARP_CARD_TIMES = 1 } -Sides A -Runs 2 -Label card-times

.\Summarize-Bench.ps1 -Path bench\translator # writes summary.csv and summary.md there
```

Defaults: `-Runs 6 -Order random -Sides AB -Seconds 180 -Launcher series-s.cmd -MinDraws 2000 -OutDir bench`, and a `-Seed` drawn at random when none is given. `-Runs` counts rounds: each round runs A and B once, in an order drawn from `-Seed` (`-Order random`), or A then B (`-Order fixed`). The script prints `Order <order>, seed <seed>, <n> rounds of <sides>` before the first run. Each run starts the package's launcher, you load the same save and drive the same route, and the script closes the game `-Seconds` after the first 5-second frame line with at least `-MinDraws` draws/frame (the world is on screen), so do not count on unsaved progress. Start each package once before measuring: a build with another shader cache key recompiles for many minutes on its first start.

Each run leaves `<OutDir>\<Label>\<A|B>-<n>\play.log` and `run.json`; `run.json` keeps `label`, `side`, `run` (the round), `position` (1 or 2 within the round), `order` and `seed`, with the package, its `env`, the SHA-256 of `larp.exe`, `BUILD-INFO.txt`, the times and how the run `ended`. A label is never reused: the script stops if its folder exists.

Rounds, not runs, decide: with three runs a side no exact rank test can go below p = 0.10, so six rounds is the floor and eight to ten is better (`docs/viper/lab/recherche-mesure.md`, 5.5). The verdict comes from `viper-lab results import bench` then `viper-lab results compare` (`docs/viper/lab/resultats.md`): the import pairs A-n with B-n by label and round and keeps the seed and position in each record; the comparison gives B/A with its interval and a verdict (`improved`, `regressed`, `equivalent`, `inconclusive`) against a threshold δ, 3 % by default for the game. `summary.md` compares the sides' medians with the run-to-run spread and says "not distinguishable from noise" when the difference is inside it, a rule with no known error rate: read it as a first look. `summary.csv` has samples, median, mean, p5 and p95 for every run, side and metric. `samples\` holds invented numbers in the real line formats, nothing measured.

The script does not read `viper.plan/1` files: it draws its own order from its seed. It does not stop on a device removal and does not warm a package up; check each run's `play.log` yourself.
