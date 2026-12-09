# viper-lab

Statistics of console shaders and of their translations, without the game running: the console's
machine code, the DXIL the translator writes under named strategies, and the host's machine code
where Radeon GPU Analyzer (RGA) is installed. It reads your own shader dumps and writes where you
tell it; keep both outside the repository.

Builds and runs on Windows, Linux and macOS. Only `backend rga` needs Windows and RGA.

```
cargo build --release -p viper-lab
```

## A full run on Windows (PowerShell)

The folders `D:\lab\dump` and `D:\lab\run` are examples.

1. Dump the shaders of a scene. From the game's folder, with the launcher you normally use:

   ```powershell
   $env:LARP_SHADER_SAVE = "D:\lab\dump"
   $env:LARP_CARD_TIMES = "1"     # optional: per-program GPU times for step 6; it costs frame time
   .\series-x.cmd
   ```

   Play the scene, quit. The run writes each program as `<hash>.<stage>.cdxil` (the console
   container) and `<hash>.<stage>.dxil` (its translation). Copy `logs\play.log` next to the dump
   if you set `LARP_CARD_TIMES`.

2. Console statistics:

   ```powershell
   viper-lab console D:\lab\dump --out D:\lab\run
   ```

3. Translate under strategies; `--emit` also writes the `.dxil` files RGA compiles:

   ```powershell
   viper-lab translate D:\lab\dump --out D:\lab\run --strategy base --strategy no-loop-exit --emit
   ```

   Each strategy runs in a process of its own and writes `D:\lab\run\<strategy>\dxil.json`. The
   summary line says how many translations are byte for byte the dump's own `.dxil`: if `base`
   does not match, the host model below is not your card's.

4. Root signatures for RGA (optional, not tried by the lab's author). One per program, named
   `<hash>.<stage>.rootsig` beside the `.dxil`:

   ```powershell
   $env:LARP_VIEW_HEAP_LIMIT = "999999"; $env:LARP_VIEW_TITLE_LIMIT = "606782"
   Get-ChildItem D:\lab\run\base\*.dxil | ForEach-Object {
     $env:LARP_ROOT_DUMP = "D:\lab\run\base\$($_.BaseName).rootsig"
     & .\bin\larp.exe translate --pipelines "D:\lab\dump\$($_.BaseName).cdxil" | Out-Null
   }
   Remove-Item Env:LARP_ROOT_DUMP
   ```

   `larp translate` applies the replacements of `shaders\replace`: for a replaced program the
   root signature is the replacement's. Without a root signature, RGA 2.9.1 and later is
   documented to make one by reflection.

5. Host machine code with RGA (experimental):

   ```powershell
   viper-lab backend rga D:\lab\run\base --rga "C:\RGA\rga.exe" --jobs 4
   ```

   For each `<hash>.<stage>.dxil` it runs
   `rga -s dx12 -c gfx1031 --cs-blob <file> [--rs-bin <rootsig>] --isa <out>\isa.txt -a <out>\stats.csv`
   (`--ps-blob`, `--vs-blob` for the other stages; mesh programs are skipped), keeps RGA's files
   and its output under `D:\lab\run\base\isa\<hash>.<stage>\`, and writes
   `D:\lab\run\base\isa.json`. A program RGA refuses is recorded with its error. To read listings
   you made yourself: `viper-lab isa <files> --out <folder>`.

6. The report:

   ```powershell
   viper-lab report D:\lab\run D:\lab\run\base --card-times D:\lab\dump\play.log
   ```

   It reads `console.json`, `dxil.json` and `isa.json` from the folders given (each at most once)
   and writes `report.json` and `report.md` in the first. Against an earlier report:

   ```powershell
   viper-lab report D:\lab\run D:\lab\run\base --baseline D:\lab\baseline\report.json
   ```

   exits with 1 when a program got worse than `--max-instructions-pct` (1), `--max-vgprs` (8) or
   `--max-dxil-pct` (2) allow, and lists regressions and improvements. Instructions and VGPRs are
   the host's where both reports have a host listing, else the DXIL's instructions and its
   estimate of values alive at once.

## Strategies

Built in: `base` (the translator as it runs), `no-loop-exit` (`LARP_LOOP_EXIT=0
LARP_JOIN_EDGES=0`), `opt-0` (`LARP_SHADER_OPT=0`), `fast-legacy-mul` (`LARP_FAST_LEGACY_MUL=1`,
inexact), `wave32` (`LARP_HOST_MAX_WAVE=32`). Your own, in a text file given with
`--strategies-file`:

```
# name: KEY=VALUE KEY=VALUE
per-lane-heap: LARP_HEAP_FIRST_LANE=0
rdna4: LAB_HOST_RDNA2=0 LAB_HOST_RDNA4=1
```

A worker inherits the environment of the shell and the strategy's variables come on top, so
unset the translator's `LARP_*` switches before a run you want to compare with another.

## The host model

A worker tells the translator which card it translates for, as the layer does at start-up. The
defaults stand for an RX 6700 XT; `dxil.json` records them. Check them against your `play.log`
(`host device: wave lanes`, `host shader probes`, `host view heaps`) and set what differs in the
shell or in a strategy:

| variable | default |
|---|---|
| `LAB_HOST_AMD`, `LAB_HOST_RDNA2` | 1 |
| `LAB_HOST_RDNA4` | 0 |
| `LARP_HOST_MAX_WAVE` | 64 |
| `LARP_VIEW_HEAP_LIMIT`, `LARP_VIEW_TITLE_LIMIT` | 999999, 606782 |
| `LAB_NATIVE_HALF`, `LAB_NATIVE_HALF_OPS`, `LAB_NATIVE_MIN_MAX` | 0 |

## What is not verified

No RGA, AMD card or game file was available where the lab was written.

- `backend rga` and the reading of RGA's listings and statistics follow RGA's public sources and
  AMD's published samples; they have never met real RGA output.
- The reading of `larp shader-info --disasm` listings follows the code that prints them.
- The `LARP_CARD_TIMES` reader follows the format strings of `larp-gpu`'s `cardzones.rs`; it has
  not read a real `play.log`.
- Waves a SIMD are computed from three constants in `src/report.rs` that must be confirmed
  against AMD documentation.
- The DXIL's "values alive at once" is an estimate over the DXIL, not the compiler's register
  allocation.
