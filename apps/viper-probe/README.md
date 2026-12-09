# viper-probe

Runs small compute shaders on a D3D12 adapter and reads their output back, to decide what
VIper cannot settle on paper: whether a host wave is a console wave (`wave_layout.hlsl`), and
whether the card computes what the typed IR's table says (`semantic_probe.hlsl`). The design
is in `docs/viper/vir-design.md`, section 6; the campaign it serves is
`docs/viper/11-campagne-de-mesure.md`, step 3b, and its missing tooling, items 1 and 2.

**Nothing here has run on a GPU.** It was written on a machine without Windows: the D3D12
code is type-checked for `x86_64-pc-windows-msvc` and no more. Its first execution is the
repository's CI, on WARP; its second is the card. An error of the tool on either is a result
to record.

## What the machine needs

Windows 10 or 11 with the card's driver, the Rust toolchain of `rust-toolchain.toml`, and a
Windows SDK with `dxc.exe` and `dxil.dll`: the dxc that builds the layer's replacement shaders
(`cs_6_6`) builds the probes. The compiler is the one `DXC` names, else the newest under
`C:\Program Files (x86)\Windows Kits\10\bin\<version>\x64`, else `dxc` on the path, the rule of
`apps/larp/build.rs` and of the CI. Nothing is downloaded. Radeon GPU Analyzer is needed only
for the listing step, which this tool does not make.

## The commands, in the order of the campaign

`$W` is the campaign's work folder, `$RGA` its `rga.exe`.

```powershell
cargo build --locked --release -p viper-probe
$P = "target\release\viper-probe.exe"

# 1. What there is. Expect the RX 6700 XT first, shader model 6.6 or more, waves of 32 to 64 lanes.
& $P adapters

# 2. The tool's own tests on the card (and on WARP): bindings, read-back, the probes' plumbing.
cargo test --locked -p viper-probe -- --nocapture

# 3. Are host waves console waves?
& $P wave-layout --out $W\wave-layout

# 4. Does the card compute what the table says? (The rows file may be UTF-16, as Windows
#    PowerShell's `>` writes it, and may hold the test harness's own lines.)
New-Item -ItemType Directory -Force $W\probes | Out-Null
$env:VIR_PROBES_DUMP = "1"
cargo test --locked -p larp-shader --lib the_probes_cover_the_table -- --nocapture > $W\probes\expected.txt
Remove-Item Env:VIR_PROBES_DUMP
& $P semantic --rows $W\probes\expected.txt --out $W\semantic

# 5. The proof of concept's two emissions, on the card.
$env:VIR_EMIT_DUMP = "$W\vir-emit"
cargo test --locked -p larp-shader --lib vir::tests::dump_the_emissions -- --ignored
Remove-Item Env:VIR_EMIT_DUMP
Get-ChildItem $W\vir-emit\*.compute.dxil | ForEach-Object {
  $cases = $_.FullName -replace '-(per_lane|wave)-(any|wave32)\.compute\.dxil$', '.cases.txt'
  & $P run-dxil $_.FullName --cases $cases --out "$($_.FullName).stores.txt"
}
```

Every command takes `--adapter hardware` (the default: the fastest adapter that is not
software), `--adapter warp`, or `--adapter <n>` with a number of `adapters`. With
`LARP_D3D12_DEBUG` set and the Graphics Tools installed, the debug layer is on and a refused
pipeline's error carries its messages.

`run` is the general form, for a probe written later:

```powershell
& $P run probe.hlsl --define WAVE=64 --groups 5,3 --constants 5 --input rows.txt --out-dwords 11520 --row 12 --out $W\probe.txt
```

It compiles with `dxc -T cs_6_6 -E main -D ..` (`--profile`, `--entry`), binds four dwords of
root constants at `b0`, the dwords of `--input` as a raw buffer at `t0` and a zeroed raw buffer
of `--out-dwords` dwords at `u0`, dispatches once, and writes `u0` in hexadecimal, `--row`
dwords a line, with `<out>.json` (the rows again, the adapter, dxc's version), `<out>.dxil`
and `<out>.rootsig` beside it. These three bindings, all in space 0, are all it knows.

## GPU experiments

`experiment` runs a timed experiment from a JSON spec (or a built-in one, which
`experiments` lists: L0 to L11) on a persistent D3D12 session: timestamps, interleaved
rounds with a reference kernel, a stopping rule, kernels checked by RGA when `--rga` is
given and validated against a CPU reference, results as `viper.run/1` records.
`--plan-only` writes the plan and the kernels on any system; `--smoke` is the plumbing on
WARP. Everything is in `docs/viper/lab/laboratoire-gpu.md`, with the commands of the first
validation on the card.

```powershell
& $P experiment L2 --rga $RGA --amdxc $AMDXC --condition clocks=normal --out $W\L2
```

## The listing check is not made here

The runner cannot see which instruction the driver emitted. A semantic row says something of
a table entry only if the variant compiled to the instruction named beside its `PROBE == n`:
that is read in a listing, a separate step, for each blob the runner leaves:

```powershell
& $RGA -s dx12 -c gfx1031 --cs-blob $W\semantic\probe_4.dxil --rs-bin $W\semantic\probe_4.rootsig --isa $W\semantic\probe_4.isa -a $W\semantic\probe_4.csv
```

(`--rs-bin` is the root signature the runner used; RGA 2.9.1 and later is documented to make
one itself without it.) The same holds for `wave-layout`'s blobs (`wave_layout-w64-8x8.dxil`
and the others) and for the proof of concept's containers, which `viper-lab backend rga
$W\vir-emit --rs-bin <a .rootsig run-dxil wrote>` reads as a folder. RGA compiles with the
`amdxc64.dll` it ships unless told otherwise: its listing is the card's only if that is the
installed driver's compiler.

## What each verdict means

**`wave-layout`** runs `wave_layout.hlsl` for waves of 32 and 64, in groups of 64x1, 8x8,
16x16, 8x4 and 96x1 threads, with and without the branch (`DIVERGE`), idle and under load: 40
variants, each 8 dispatches of 5x3 groups. Per variant it says whether every thread was where
a console wave has it (lane index = group index modulo the wave size, waves being consecutive
runs of the group, the wave whole again after the branch), or the first counterexample. Its
last lines are `host waves coincide with console waves: yes`, `no` or `inconclusive`, and why.

- `yes`: on this card and driver, a compute program declared with the console's `WaveSize`
  runs on console waves. The hardware-matched level of the wave-faithful backend
  (`vir-design.md` 2.4 and 3.3, last paragraphs) becomes available there: class `Wave` has a
  host counterpart, masks are numbers through the ballot, and a program the eligibility
  predicate refuses (finding W1) can still be emitted exactly. It is evidence from the
  shapes and dispatches run, not a proof, and says nothing of pixel programs.
- `no`: one counterexample settles it. The wave-faithful backend stays limited to programs
  the predicate accepts; everything else stays per lane.
- `inconclusive`: a variant did not run or left a malformed read-back, or the adapter is a
  software one. Nothing changes; the per-variant lines say what to fix.

**`semantic`** runs the 48 variants over the rows of the dump (576 a variant; a uniform
variant takes a dispatch a row) and prints a line per table entry: `agree on n rows`,
`DISAGREE on k of n rows` with the first row's inputs, expected and obtained values and how
many of the k depend on NaN behaviour, `not compared` (probes 35 and 36: the table gives no
single answer, the results are written for the hand comparison), `not run`, and `not
reachable` with the reason for the entries no variant reaches. `semantic-results.txt` has
every row as `probe n a b c expected got`.

- `agree`, and the listing shows the named instruction: the entry's provenance may say
  "verified on hardware" for the rows run, under the float mode this driver sets.
- `agree` without that listing: nothing is known of the entry; record which instruction the
  driver chose.
- `DISAGREE`: a finding against the entry, or against the reading of the listing. The
  expected value is never edited without a source.

**Finding N2** has its own lines at the end: for `v_min_f32` and `v_max_f32` of two NaNs, in
the rows where the table (the second operand's bits) and `difftest/console.rs` (0x7fc00000)
differ, how many rows gave each answer, then `N2: this adapter gives the table's answer`, `..
difftest/console.rs's answer`, or `not settled`. It settles N2 for the console only if the
listing of probes 4 and 5 shows `v_min_f32` and `v_max_f32`, and only as far as the PC
driver's MODE is the console's: the IEEE bit both interpreters leave out is the driver's
choice here, and the runner cannot read it.

**`run-dxil`** says per case whether the container stores what the console interpreter
stores. Expected on the card: the eligible program, both forms, every case; the two
grouping-dependent programs, per lane: differ (finding W1); wave-faithful with `wave32`:
equal only if host waves are console waves, which is the `wave-layout` verdict asked again
on a real program. The `any` containers leave the wave size to the driver.

## Limitations

- Only type-checked, as said above. What the first run must confirm: that a root signature
  of four root constants and two root views runs the probes as their HLSL declares them;
  that an upload buffer serves as the root view `t0`; that WARP offers shader model 6.6 and
  accepts `[WaveSize(n)]` for its own lane count (the tests skip, and say so, where it does
  not); that `IDXGIFactory6` lists the card first; that `dxc --version` answers; and that
  the validator and the drivers take the proof of concept's containers.
- The instruction is never seen (above). MODE, NaN payloads and denormal handling are the PC
  driver's, not the console's.
- "Under load" is this process keeping the same device busy with another compute pipeline
  on a second queue and thread. Whether the two met on the card is not measured, and no
  graphics work or other process takes part. No load is put on a software adapter (two
  threads on one WARP device have hung the repository's GPU tests), so this path first runs
  on the card, never in the CI.
- A root view has no bound: a shader that stores past `--out-dwords` writes outside the
  buffer, and one that reads past `--input` reads outside it.
- A uniform variant's result is thread 0's; the other 63 are not compared. Its rows share
  one output buffer in one command list: a dispatch that stored nothing would read as the
  row before it.
- The first-lane variant (33) is held against waves of consecutive threads, of the first
  lane count of the adapter's range that fits: it assumes what `wave-layout` asks.
- A container dxc left unhashed (no `dxil.dll` beside it) gets the translator's own hash.
- A run that does not end in 120 s is given up; its objects are then never released.
- The `wave32` containers need an adapter that runs waves of 32; WARP refuses them.
- WARP's answers are not the card's: the tests print them, the verdicts ignore them.

## Tests

`cargo test -p viper-probe` runs everywhere: the command line, the text formats, the
wave-layout predicate and verdict on synthetic read-backs, the comparison with the table and
the N2 summary, and the laboratory's portable half (specs, plans, statistics, workloads and
their CPU references, the RGA listing checker, records, the L4 translations). On Windows it
also runs, on the hardware adapter and WARP (those there are):
the adapter list; a trivial shader that exercises the three bindings; `wave_layout.hlsl` on
the adapter's smallest wave, asserting well-formed records and printing the layout; a few
semantic rows, asserting the integer variants and printing the float ones; the eligible
program's two containers against the console's stores; and, on WARP, the measurement
session and every experiment in `--smoke` form. No device, no shader model 6.6 or no
dxc: said, skipped. What these tests find goes to standard error as `viper-probe: ..` lines,
past the harness's capture, so that a CI log has it without `--nocapture`.

`fixtures/` holds what those tests run, written by the two dumps above at the commit that
added them: `rows.txt` (every seventh row of twelve variants, every row of probes 4 and 5),
and the eligible program's `any` containers with their cases. They are snapshots; write them
again after a change to the table or to the emission.
