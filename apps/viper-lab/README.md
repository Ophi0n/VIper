# viper-lab

Statistics of console shaders and of their translations, without the game running: the console's
machine code, the DXIL the translator writes under named strategies, and the host's machine code
where Radeon GPU Analyzer (RGA) is installed. It reads your own shader dumps and writes where you
tell it; keep both outside the repository.

Builds and runs on Windows, Linux and macOS. Only `backend rga` needs Windows and RGA.

The lab commands added since (`results`, `tune`, `console --legacy-constants`) and the rest of the
laboratory are mapped, with their status, in `docs/viper/lab/README.md` (French); their first
run on the owner's card is prepared in `docs/viper/16-campagne-laboratoire.md`.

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

   Every strategy is translated in this one process, under its own options, and writes
   `D:\lab\run\<strategy>\dxil.json` (with `--isolate`, each in a process of its own, so that a
   crash in the translator loses that strategy alone). The summary line says how many
   translations are byte for byte the dump's own `.dxil`: if `base` does not match, the host
   model below is not your card's.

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

   Which compiler: RGA's own choice by default. To compile with the installed driver's, give its
   `amdxc64.dll` (usually in the driver's folder under
   `C:\Windows\System32\DriverStore\FileRepository\`; not checked where the lab was written):

   ```powershell
   viper-lab backend rga D:\lab\run\base --rga "C:\RGA\rga.exe" --amdxc "C:\...\amdxc64.dll"
   ```

   The lab then adds `--offline --amdxc <DLL>` to RGA's line, as RGA's help asks for the two
   together. Any other RGA argument goes through as it is, once for each:
   `--rga-arg=--debug-layer --rga-arg=--dxc --rga-arg "C:\dxc"`. `isa.json` records the mode
   (`rga-default` or `amdxc`), the DLL's size and the first sixteen hex digits of its BLAKE3 (not
   its path), and the arguments passed through; the report repeats the mode and the digest.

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

## A play.log alone

```powershell
viper-lab cardtimes D:\lab\dump\play.log --out D:\lab\cardtimes
viper-lab cardtimes bench\A-1\play.log bench\A-2\play.log --programs 7a071f906f98311b,39f0e9aeb156a61c --min-draws 2000 --top 10
```

It needs no dump. For each log (`log 1`, `log 2`, ... in the order given) and for all of them
together it prints, and with `--out` writes as `cardtimes.md` and `cardtimes.json`: samples,
median, mean, 5th and 95th percentile of fps, ms/frame, ms preparing, copies ms and MB,
draws/frame, the times between presents (median, 95th, 99th, longest) and the card's two queue
sums; then, from the `LARP_CARD_TIMES` lines, the card's milliseconds a frame of each program
(those of `--programs` first, found or not, then the `--top` heaviest others), of the layer's
own work, and of the time between lists with its parts ("a submission sent and not begun", ...).
A sample is one 5-second report; reports whose frame line has fewer than `--min-draws`
draws/frame (menus, loading) are left out, as `scripts\bench\Summarize-Bench.ps1` does, whose
names and percentiles these are. Only numbers, program hashes and the layer's own names of its
work are written, never a line of the log.

From the same run's other `LARP_CARD_TIMES` lines it also prints where the title's frame stands
in the layer: the title's calls by their time inside the layer (ms a frame, calls a frame), the
waits for a frame event that slept, the title's own `Sleep` loops by call site (the offset in
its image and the milliseconds asked for: `Sleep(0)` is its spin at the fence), from a title's
signal of a fence to the fence's value by fence (ranked by signals, the address not written),
how submissions stood sent and not begun by the waits ahead of them (stretches a frame, how long
before they were sent), and the draws recorded and submissions begun by the millisecond after
the present. The lines `larp-gpu` logs every second of the copy queue, the submissions sent
ahead, the settles' waits, the relay and the presents are read as info lines with
`(LARP_CARD_TIMES)` behind their subject (a release build from `viper/gpu-waits` on, or of
larp-amd with its pull request 832) and as the debug lines of a diagnostics build; a release
build older than that does not log them. Last comes a critical path derived from the medians,
each quantity with its formula: the card busy and idle by cause, the title's calls inside the
layer, its spin and the settles (what the frame was measured waiting for the card, W), and for
each cause of idle time I_c the bounds `F - I_c` and `F - min(I_c, W)` on the frame without
it. They are bounds that assume nothing else moves, not predictions.

## Opcode counts of the console code

```powershell
viper-lab console D:\lab\dump --opcodes --out D:\lab\run
viper-lab console D:\lab\dump --opcodes --mnemonics v_mac_legacy_f32,v_mad_legacy_f32,v_fma_f32,v_fmac_f32
```

One row an opcode over all the programs given (each program once, however often the title runs
it): the decoder's mnemonic, the encoding class and opcode number as the code has them, the
count and its share of all instructions, the most frequent first; `opcodes.json` with `--out`.
With `--mnemonics`, a row for every opcode the decoder gives one of those names, zero where it
does not occur: `v_mac_legacy_f32` is VOP2 `0x6` and VOP3 `0x106`, `v_mad_legacy_f32` VOP3
`0x140`. The class and number stand whatever the right name of the opcode is. A VOP1, VOP2 or
VOPC row also counts its SDWA, DPP16 and DPP8 words (`sdwa`, `dpp16`, `dpp8`, where not zero);
`--per-program` keeps each program's counts in `opcodes.json` (`per_program`).

## The ISA catalogue

```powershell
viper-lab console D:\lab\dump --opcodes --per-program --out D:\lab\run
viper-lab cardtimes D:\lab\play.log --out D:\lab\run
viper-lab verify catalog --usage D:\lab\run\opcodes.json --cost D:\lab\run\cardtimes.json --out D:\lab\catalogue
```

Every instruction form of AMD's RDNA 2 specification, held against the decoder, the IR, the
translator, `vir/table.rs`, the console interpreter, the fuzzer and the SMT tests, with its
confidence levels and the gaps weighted by the title's use: `catalogue.json` (`viper.isa/1`),
`gaps.json` and `catalogue.md`. `--usage` and `--cost` are optional; `--tv` reads verdicts of
`viper.tv/1`. `docs/viper/nuit/catalogue.md`.

## Strategies

Built in: `base` (the translator as it runs), `no-loop-exit` (`LARP_LOOP_EXIT=0
LARP_JOIN_EDGES=0`), `opt-0` (`LARP_SHADER_OPT=0`), `fast-legacy-mul` (`LARP_FAST_LEGACY_MUL=1`,
inexact), `legacy-proofs` (`LARP_LEGACY_MUL_PROOFS=1`, exact), `legacy-guarded`
(`LARP_FAST_LEGACY_MUL=guarded`, inexact), `legacy-proofs-guarded` (both), `fma-fast` and
`fma-split` (`LARP_FMA_FORM`), `wave32` (`LARP_HOST_MAX_WAVE=32`). Your own, in a text file given with
`--strategies-file`:

```
# name: KEY=VALUE KEY=VALUE
per-lane-heap: LARP_HEAP_FIRST_LANE=0
rdna4: LAB_HOST_RDNA2=0 LAB_HOST_RDNA4=1
```

A strategy's translator switches are its own: the `LARP_*` switches the translator reads
(`larp_shader::SWITCHES`) are not taken from the shell, and the run names those it leaves there.
`dxil.json` records the settings the translator took (`settings`, every switch and host field
resolved, `docs/viper/lab/options.md`) and their BLAKE3 (`settings_digest`).

## The host model

A strategy tells the translator which card it translates for, as the layer does at start-up. The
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
`translate --emit` and `backend rga`, once for each value of `LAB_UNIFORM_READONLY_LOADS` (a
strategy `ro-divergent: LAB_UNIFORM_READONLY_LOADS=0` of your own), then:

```powershell
viper-lab calibrate D:\lab\run --isa-from D:\lab\run\base --out D:\lab\calibration
```

A folder given is a strategy's (`dxil.json` and `isa.json`), or holds such folders. A strategy
without an `isa.json` is joined with that of `--isa-from`, which is right only where it changes
the model and not the DXIL (as `ro-divergent` against `base`), and left out without the option.
For each strategy, `max_live/vector` against the host's VGPRs and `max_live/scalar` against its
SGPRs, over the programs that have both: how many, Pearson's and Spearman's correlation, the
mean and median of predicted over host, the ten programs furthest over and under, and a
verdict: "usable as an ordering" from a Spearman of 0.8, "not predictive" under 0.5,
"inconclusive" between, none under ten programs. The thresholds are provisional constants of
`src/calibrate.rs`, set before any real data. The assumption that tracks the host better is the
one to keep; if neither does, the model does not predict this compiler and the columns should
not be used to choose a strategy. Until then they compare strategies with each other and not
with the card.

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
- `--amdxc` follows the option's text in RGA's public source (`kc_parse_cmd_line.cpp`); it has
  never been passed to a real RGA, and which compiler RGA picks without it (the installed
  driver's or the one bundled with RGA) has not been observed.
- The reading of `larp shader-info --disasm` listings follows the code that prints them.
- `cardtimes` and the `LARP_CARD_TIMES` reader follow the format strings of `larp-gpu`'s
  `host.rs`, `cardzones.rs` and `framewaits.rs`, and agree with `Summarize-Bench.ps1`'s
  self-test on its synthetic samples; they have not read a real `play.log`. The critical path's
  `W` takes every `Sleep(0)` call site for the render thread's spin at the fence, which is what
  `framewaits.rs` says of the title and no run has confirmed.
- `calibrate` is arithmetic checked by hand on invented numbers; its inputs have never held a
  real compiler's statistics.
- `console --opcodes` counts what larp-shader's decoder reaches from offset 0 of each program;
  it has only met the lab's synthetic programs.
- Waves a SIMD are computed from three constants in `src/report.rs` that must be confirmed
  against AMD documentation.
- The DXIL's "values alive at once" is an estimate over the DXIL, not the compiler's register
  allocation.
- The divergence model's columns are predictions of a model that has met no compiler's output
  (see "Calibration still owed").
