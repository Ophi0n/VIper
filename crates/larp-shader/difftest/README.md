# Differential tests of the shader translator

No GPU, no Windows, no game file: console compute programs written here are run by a reference interpreter of the console's instructions (`console.rs`) and, translated by the real translator, by a reference interpreter of the module it makes (`dxil.rs`). What the two store must be the same, dword by dword.

The files live outside `src` and are mounted by `#[cfg(test)]` `mod` lines, so the translator's source digest (the shader cache's key) does not see them. Keep it so: `cargo test -p larp-shader the_key_is_the_digest_of_the_sources_as_they_are`.

| File | What it is |
| --- | --- |
| `mod.rs`, `asm.rs`, `synthetic.rs` | the harness, the assembler, the fixtures written by hand |
| `console.rs`, `dxil.rs` | the two interpreters |
| `gen.rs` | random programs from a seed, as a tree of statements; the generators (below) |
| `text.rs` | the same programs as text, a statement a line |
| `fuzz.rs` | the comparison of random programs, the campaign, the corpus's tests |
| `census.rs` | the campaign's account: what was compared and how, coverage, JSON |
| `metamorphic.rs` | programs transformed without changing what they store |
| `reduce.rs` | the least of a program that fails |
| `corpus/` | programs kept, each with the verdict it must have |
| `partition.rs` | the partition-invariance analysis (`src/emit/partition.rs`) against the console interpreter, and `LARP_WAVE_FLOW` |
| `pool.rs` | the spec generator's instructions, derived from `vir/table.rs`: their forms, weights, special values and counterexamples |
| `oracle.rs` | a second console that runs the table's entries (`vir/interp.rs`), with the host's choices it may take |
| `properties.rs` | the campaigns' findings as properties for the solver (`vir/smt_forms.rs`) |

## Every test run

`cargo test -p larp-shader` runs, besides the fixtures:

- `random_programs_match_the_console` and `plain_random_programs_match_the_console`: the programs of seeds 0 to 299, with every clean-up pass and with none;
- `swarm_programs_match_the_console`: the swarm's seeds 0 to 299 (with fused products and source modifiers);
- `spec_programs_match_the_table`: the spec generator's seeds 0 to 299, held to the table's console;
- `the_two_consoles_store_the_same_of_generated_programs` (`oracle.rs`), `the_spec_generator_makes_the_pool_in_programs` (`pool.rs`), `the_generators_make_the_programs_they_made` (`gen.rs`: the classic, full and swarm programs are those of before, seed for seed), `the_quick_findings_are_decided` (`properties.rs`, with z3);
- `the_corpus_keeps_its_verdicts`: every file of `corpus/` has the verdict it says, with the passes it says;
- `metamorphic.rs`: every transformation leaves what the console stores as it was, and the variants of 60 programs agree with the console and with their programs' translations;
- `partition.rs`: the analysis' rules on programs written by hand, the metamorphic test on seeds 0 to 499, and the wave-wide form of five programs against the console.

## The generators

A seed's bits from 32 name the generator (`gen.rs` `Features`): below 2^32 the classic one (the programs made before fused products and source modifiers, seed for seed: the corpus's `seed` lines stay true), from `0x1_0000_0000` every feature, from `0x2_0000_0000` the swarm, whose seeds each turn every feature on or off by a toss (instruction classes, the region shapes and loops, loads and the scratch column, modifiers, waves of 64, partial groups). The campaign takes `LARP_FUZZ_GEN=classic|full|swarm` (`full` by default) and counts `LARP_FUZZ_START` within it.

From `0x3_0000_0000` the spec generator: every feature, its instructions drawn from `pool.rs`, which derives them from the vir table (`vir/table.rs`, 210 entries) in the encodings `vir/smt_forms.rs` validates (VOP1, VOP2, VOP3 and VOP3B, VOP3P, VOPC to VCC, to an SGPR mask or to EXEC, SOP1, SOP2, SOPC), those the translator takes, weighted by the title's census (`docs/viper/nuit/catalogue/usage-2026-12-09-rx6700xt.json`). Its constants and its dispatches lean to each instruction's special values (the edges of the table's primitives) and to the inputs of every SMT counterexample kept (`corpus/tv/`, `docs/viper/nuit/tv/verdicts.json`): a change to those files changes the spec programs of a seed. Beyond the others it makes compares to SGPR masks (`s20`, `s22`) read by `v_cndmask_b32`, carries and regions, carries in and out by VCC or a mask, regions a `v_cmpx` heads (`cmpx`), the clamp and the output modifier, the halves of `v_fma_mix_f32`, and conversions to integers behind a range guard. Its marks: `.clamp`, `.omodN`, `.hiN`/`.selN` (`op_sel_hi`/`op_sel`), `.sdstN` (a carry's SGPR), `.e64` (the VOP3 form of a VOP1, VOP2 or VOPC opcode), `.guard`. `LARP_FUZZ_GEN=spec`.

A spec program is held to `oracle.rs`, a console that runs the table's entries (the branches, raw buffer accesses and the region's 64-bit mask operations are the runner's own); where `console.rs` runs it too, the two consoles are compared and a difference is the decision `the two consoles differ`. The table fixes answers the host is free in: the known areas below that are of the table's console are told by running it with the translation's choice (`oracle.rs` `Freedoms`). Metamorphic variants are not made of spec programs.

The console interpreter has no source modifiers: it runs `gen.rs` `reference`, the same program with a modified source moved to `v9` to `v11` and its sign bit cleared then flipped, and, where the translation writes a fused product as FMad (`LARP_FMA_FORM=fmad`, the default), `v_fma_f32`/`v_fmac_f32` as `v_mad_f32`/`v_mac_f32` (a product rounded, then a sum: the host's FMad unfused, which `dxil.rs` runs). An instruction with modifiers is named after them, a bit a source: `v_fma_f32.neg1.abs4` is `v_fma_f32 v, -s0, s1, |s2|`.

## The partition analysis

`programs_proven_invariant_store_the_same_in_any_waves` runs each program of the generator on the console interpreter with its group cut into waves eight ways (the console's waves; waves of 32, 16, 7 and 1 lanes; three of them with the threads shuffled: `Console::width`, `Console::order`) and holds the analysis to it: a program it calls invariant must store the same every way. One wave32 seed in four gets a waterfall loop behind its body, one in eight a first-lane read alone (the generator makes neither).

```sh
LARP_PARTITION_SEEDS=12000 cargo test -p larp-shader --release --lib programs_proven_invariant -- --nocapture
```

The table it prints counts the programs by verdict and first reason, apart those that stored the same in every partition and those that did not: a row of `Invariant` with a count in the second column is a fault of the analysis (the test fails and prints the least such program: keep it as `partition/<name>.txt`, a corpus file whose `verdict` line is the analysis' verdict, which `the_programs_kept_have_their_verdicts` replays; none has been found yet); the rows of other verdicts with a count in the first column are what the analysis does not prove though the runs show no difference.

`LARP_WAVE_FLOW=proven` is gated as any switch (below). With it `judge` also holds the wave-wide form of a program to its per-lane form on host waves of 1, 7, 16, 32 and 64 lanes, the threads in order and shuffled (`Host::order`): the two must store the same everywhere.

## Verdicts

| Verdict | Meaning |
| --- | --- |
| `agree` | the same stores on every dispatch and every host wave size tried |
| `disagree: <kind>: ...` | a finding: `stores` differ (`stores behind a first-lane read of no lane` where the console run read the first lane of an empty EXEC, kept apart so that it does not hide the others: the corpus has the programs that showed it, refused since the translator tells such a read from one it can make); a value the host may choose reaches a store (`undefined`); the module does not run (`module`); the translator panicked (`panic`) or did not finish in 20 s (`hang`) |
| `known: <area>` | a difference the documentation has, told apart as below |
| `refused: <construct>` | the translator does not take the program (`ShaderError::Unsupported`): not a failure |
| `unsupported: <operation>` | `dxil.rs` lacks an operation the translation calls: work for the interpreter, not a finding |

The known areas, and how each is handled:

- **Denormals.** Both interpreters keep them. A program whose console run read or made one in a float operation agrees under that choice only: `known: float operations on denormals`. Most programs with float arithmetic are of this kind; they are compared exactly all the same.
- **First-lane reads on host waves that are not the console's.** A translation that requires no wave size and has wave operations must agree on the console's wave size; it is run on the others too, and a difference there, in a program with a `v_readfirstlane_b32`, is `known`.
- **A scalar the wave writes under a branch each lane takes alone** (`structure.rs`; `docs/viper/03-traducteur.md`, 3.2.1). The generator reads no such scalar (`gen.rs` `alike` checks any program for it), but in one seed of eight, on purpose. There a difference is `known` where the translation stores what the console stores when each thread is a wave of its own.
- **The loop limit.** The generator makes no loop that long. A program written by hand with one (`corpus/known-loop-limit.txt`) is `known`.
- **Fused products.** Where the translation writes them as FMad (`LARP_FMA_FORM=fmad`, the default), compared as an FMad that rounds twice (`gen.rs` `reference`, `oracle.rs` `Freedoms::unfused`), the host's freedom that `dxil.rs` takes: `known: fused products, compared as an FMad that rounds twice` where the stores agree. Under the other forms both consoles round once (`f32::mul_add`), as the console does, and so do the legacy multiply-adds the table's console reads fused under `LARP_LEGACY_FMA=fused`.
- **The sign of a NaN a modifier negates.** The translation writes `-x` as `-0 - x` (LLVM 3.7 has no `fneg`); the console flips the sign bit of a NaN too, `dxil.rs` keeps it. `known` where the stores are those of the console running `-x` as `-0 - x` (`reference(case, true)`): `corpus/known-negated-nan.txt`.
- **Which zero FMin and FMax give.** DXIL leaves it to the host and `dxil.rs` makes it undefined (`v_med3_f32` is FMin and FMax). `known` where the module runs with them ordered as the console orders them (`dxil.rs` `ordered_zeros`), a host choice.
- **The bits of a NaN result.** Where every dword that differs is a NaN on both sides: DXIL leaves sign, payload and quieting to the host.
- Of the table's console only, each told by running it with the translation's choice: **the output modifier where output denormals are kept** (O1: the guide ignores it there; the translation takes the title's MODE, scales and makes a zero +0), **`v_fract_f32` kept below 1** (F3), **the minimum or maximum of two NaNs** (N2: the table takes the second as it is, the others the first quieted), **the high half of an inline constant read as a half** (H2: the translation reads 0), **the NaN of a fused product whose product is invalid** (`0 × ∞ + NaN` rounded once: the table gives the addend's, `dxil.rs` and `console.rs` the product's; integer operations carry its bits to the stores), and several of them at once.

The classic, full and swarm generators make no float-to-integer conversion, reciprocal or root, no clamp and no output modifier; the spec generator makes them, a conversion behind its range guard (`v_max_f32`, `v_min_f32`) since out of range the host chooses and `dxil.rs` gives none.

## The campaign

```sh
LARP_FUZZ_SEEDS=20000 cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

| Variable | Meaning | Default |
| --- | --- | --- |
| `LARP_FUZZ_SEEDS` | programs for each set of passes | 1000 |
| `LARP_FUZZ_GEN` | the generator: `classic`, `full`, `swarm` or `spec` | `full` |
| `LARP_FUZZ_START` | the first seed, within the generator's (a seed from 2^32 as it is) | 0 |
| `LARP_FUZZ_SECONDS` | stop each process after this long | none |
| `LARP_FUZZ_PASSES` | the sets of passes (`LARP_SHADER_OPT` values) | `default,0,1,2,4,8,16,32,64` |
| `LARP_FUZZ_REDUCE` | findings each process reduces and keeps | 16 |
| `LARP_FUZZ_KEEP` | the first words of the verdicts to reduce and keep | `disagree` |
| `LARP_FUZZ_GATE` | a switch to gate (below) | none |
| `LARP_FUZZ_META` | metamorphic variants of each program (below) | 0 |
| `LARP_FUZZ_SUMMARY` | where the JSON account goes | `target/difftest/campaign-<generator>-<first seed>-<seeds>-<time>.json` |

One process runs for each set of passes, since a process reads `LARP_SHADER_OPT` once. The first table it prints has a column for each set and a row for each verdict; its last row counts the translations a set of passes changes (compared, as text, with those made without passes), which says whether a pass ran at all. Each finding is reduced by `reduce.rs` and written to `corpus/` under a name made of its text, so the same least program is kept once.

The second table is `census.rs`'s account, never to be read as one share: the programs not compared (refused, an operation `dxil.rs` does not run, invalid, a translator that panicked or hung), and of those compared the disagreements, the agreements in every dword with no host choice, those under a host choice only (denormals kept, FMad unfused), and those where a known area excused dwords (with the share of the stored dwords compared and equal); the runs (a dispatch on a host wave size) and those exact; coverage: instructions of the table generated, compared, in a program that agreed fully; pairs of instructions one after the other; forms of programs; and the translator's decisions seen (each `dx.op` called and kind of instruction, from `bitcode/stats.rs`; the legacy products' fates; uniform and divergent branches and loads; a wave size required; a fused product left as FMad or not). The JSON (`viper.fuzz/1`) has all of it by set, with the counts by instruction, pair, form, decision and swarm feature, the findings' seeds and the commit.

To look at one program: `LARP_FUZZ_START=<seed> cargo test -p larp-shader --lib the_program_of_a_seed -- --ignored --nocapture` prints its text, its console code, its translation and its verdict (`LARP_FUZZ_FILE=<path>` for a program as text, `LARP_FUZZ_VARIANT=<n>` for its metamorphic variant). To reduce a program written by hand: `LARP_FUZZ_FILE=<path> cargo test -p larp-shader --lib the_least_of_a_file -- --ignored --nocapture`.

To show that a change of the translator leaves its output as it was: `LARP_FUZZ_GEN=<generator> LARP_FUZZ_SEEDS=<n> cargo test -p larp-shader --release --lib the_digests_of_the_seeds -- --ignored --nocapture` prints, for each seed and three hosts (plain, RDNA 2 with waves of 64, waves of 32), the BLAKE3 of the DXIL `emit` makes, every retry included, under the switches of the environment. Run it on both builds and compare the lines.

`reductions_with_and_without_features` (ignored) reduces programs of a verdict both by the tree alone and by their swarm features first (`reduce.rs` `fewer_features`, the generator's choices reduced as Hypothesis does), and prints what each leaves and the tests each took. On the sign of a negated NaN the tree alone does as well with fewer tests, so the campaign reduces by the tree only.

## Metamorphic variants

`LARP_FUZZ_META=<n>` judges `n` variants of each program besides it (`metamorphic.rs`): one to three transformations that keep, bit for bit, what every thread stores: registers renamed (`v1` and `v4` hold the same dword at the start), independent statements reordered, statements of the program under a uniform branch that never holds or in a loop of no round (both on root constants the translator cannot know), a vector instruction on both sides of a masked region, statements under a branch that always holds, in a loop of one round or a mask of every lane. A transformation that writes VCC or SCC is made where the program writes it again before reading it. Not used, for they are not exact: `x + 0`, float operands swapped (which NaN comes out, N2), `x * 1`.

The account adds a table by transformation: variants, compared, those that disagree, those that disagree where their program does not (kept in `corpus/`), those the translator refuses where it translates their program, those the console stores otherwise of (a transformation that is not exact: a fault of `metamorphic.rs`), and those whose translation stores otherwise than their program's on host waves of 1, 32 and 64 lanes (which the console comparison does not see where a known area excuses it).

## The corpus

A file is a program as text (`text.rs` has the grammar) under a head:

```text
# where it comes from
seed 0x1d7
passes default
verdict refused: a lane mask read as data
```

`seed` is there where the campaign made the program from that seed; `passes` is the `LARP_SHADER_OPT` the verdict is of.

- **A finding is fixed.** `the_corpus_keeps_its_verdicts` fails: the file says `disagree` and is now `agree`. Change its verdict line to `verdict agree` and keep the file: it is a regression test from then on.
- **The quick test finds a new one.** It names the seed. Run the campaign on it (`LARP_FUZZ_START=<seed> LARP_FUZZ_SEEDS=1`), commit the file it writes, and the quick test passes again: a finding is allowed there only while the corpus holds a `disagree` file with its seed.
- **The campaign writes several files for one fault.** Each is another least program. Keep the smallest that shows it and delete the others.
- **`gen.rs` changes.** Every seed of the generator changed then makes another program. Files stay valid (they hold their program), but a `seed` line no longer names the program the seed makes: run the campaign over seeds 0 to 299 again. A change meant for the full and swarm generators only leaves the classic seeds as they were (a feature off draws nothing).
- **`refused` and `unsupported` files** are lists of work: they fail, and are to be rewritten, when the translator or `dxil.rs` learns the construct.

## The gate of a new transformation

A new pass, or a new form the lowering emits behind a switch, is run against the same programs with the switch on:

```sh
LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_GATE=LARP_NEW_FORM=1 \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

For a new pass the setting is the passes themselves, every one and the new bit: `LARP_FUZZ_GATE=LARP_SHADER_OPT=0xff`. The test fails where a program disagrees with the switch and not without it, or where the switch changed no translation at all. It is not rejected when it prints, for N programs, 0 findings added and a count of translations that differ that is not small: a transformation that fired in a handful of programs was not tested. If the count is low, the generator does not make what the transformation looks for: add the construct to `gen.rs` first. Read the `refused` and `unsupported` rows of the gate's column too: a program the translator or `dxil.rs` does not take with the switch was not tested with it; and the decisions of the account's JSON (`legacy product proved to need no test`, `wave-wide form`, `fused product as FMad`...): they say how many programs took the path the switch opens. `LARP_FUZZ_META=1` holds the switch to the metamorphic variants too.

`dxil.rs` neither fuses a product nor gives fast-math flags their meaning (a NaN or an infinity under `nnan`/`ninf` is not made undefined): `LARP_FMA_FORM=fast` and `split` round twice there and are held to the console's single rounding, so their gates fail where the two roundings show.

## What is not covered

Compute programs only, with raw buffers and root constants. No pixel, vertex or mesh stage, no image, sampler or LDS access (`dxil.rs` has no thread-group memory nor barrier, the console interpreter no `ds_*`, `image_*` or sampler instruction), no scalar load from title memory (so `LARP_SCALAR_MEMORY` is not exercised), no 16-bit (but the halves of `v_fma_mix_f32` and the f16 conversions) or 64-bit arithmetic, no SDWA or DPP, no lane move but `v_readfirstlane_b32` (`v_readlane_b32` and `v_writelane_b32` have no table entry), no scalar buffer load (`s_buffer_load_dword`, which `console.rs` lacks), no `v_div_fmas_f32` (finding F4 open), no conversion to an integer from an SGPR (its range guard is a vector one). A console wave of 64 run as two host waves of 32 (a host that says it has waves of 32) is not run: `dxil.rs` has no group barrier. The host is the interpreter: a driver's own compiler is not in the loop.
