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
   estimate of values alive at once. The values alive that the divergence model (below) predicts
   in vector registers are compared besides, against `--max-vgprs`.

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
| `LAB_UNIFORM_READONLY_LOADS` (not the card's: an assumption of the divergence model) | 1 |

## The divergence model

On RDNA 2, translated programs were measured holding scalar values in vector registers (one
program: 64 VGPRs on the console, 256 on the host). To estimate that without a card, each
program's `dxil` entry carries what a divergence (uniformity) analysis of the DXIL predicts: which
values a compiler can prove the same in every lane of a wave, and so keep in a scalar register.
The analysis is `crates/larp-shader/src/emit/bitcode/divergence.rs`, after the published ones of
LLVM and Mesa. It reads the module and changes nothing of it.

| field of `dxil` | meaning |
|---|---|
| `divergence/uniform`, `divergence/divergent` | values by type (`int`, `float`, `bool`, and `other`: handles and aggregates): one for the wave, or each lane's own |
| `divergence/branches` | conditional branches, by their condition |
| `divergence/phis` | `uniform`, or divergent by `data` (a divergent value comes in), by `sync` (only uniform values come in, behind a branch lanes take apart: a scalar the console wrote in a region lanes skip, parked in a vector register) or by `temporal` (uniform in a loop, read after lanes left the loop at different iterations) |
| `divergence/loads` | `dx.op` reads of constant buffers and views, by whether their handle and address are uniform |
| `max_live/scalar`, `max_live/vector` | of the values alive at once (`max_live/total`), those predicted in scalar and in vector registers, each at its own peak |

The report sums these over the programs, and its ranking lists `live scalar`, `live vector` and
`parked joins` (the `sync` and `temporal` phis).

What the model assumes, each of which AMD's Windows compiler may not do:

- `uniform_readonly_loads`: a read of a read-only view (the host's tables, the title's buffers and
  textures) through a uniform handle at a uniform address is uniform. Mesa's ACO and AMD's open
  LLPC make such a read a scalar load. `LAB_UNIFORM_READONLY_LOADS=0`, in the shell or in a
  strategy, counts every view read as divergent instead. Constant buffer reads follow their
  address either way.
- A handle marked non-uniform is divergent whatever its index.
- A read of a writable view or of group memory follows its address until the program stores to
  such memory with a lane's own handle, address or value; a thread's own variable is always
  divergent.
- Wave reductions (`waveReadLaneFirst`, `waveAnyTrue`, ...) are uniform; inputs, thread ids, lane
  indices, atomics and any `dx.op` the analysis does not know are divergent.
- A divergent `i1` is a lane mask, which RDNA holds in a scalar register: it counts as scalar.
- One register a value, as `max_live/total`: no scheduling, no coalescing, no spilling.

Calibration still owed. Nothing here has been compared with a compiler. Over your own dump, run
`translate --emit`, `backend rga` and `report`, then compare `dxil/max_live/vector` with
`host/vgprs` program by program, once for each value of `LAB_UNIFORM_READONLY_LOADS`. The
assumption that tracks the host better is the one to keep; if neither does, the model does not
predict this compiler and the columns should not be used to choose a strategy. Until then they
compare strategies with each other and not with the card.

The lab's own synthetic programs (`src/tests.rs`: a region under a lane mask, the same region
under a branch of the whole wave, a loop each lane leaves on its own count, a first-lane read)
as a dump, to try a run without a title:

```
VIPER_LAB_DUMP=<folder> cargo test -p viper-lab synthetic_programs_as_a_dump -- --ignored
```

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
- The divergence model's columns are predictions of a model that has met no compiler's output
  (see "Calibration still owed").
