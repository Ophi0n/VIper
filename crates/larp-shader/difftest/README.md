# Differential tests of the shader translator

No GPU, no Windows, no game file: console compute programs written here are run by a reference interpreter of the console's instructions (`console.rs`) and, translated by the real translator, by a reference interpreter of the module it makes (`dxil.rs`). What the two store must be the same, dword by dword.

The files live outside `src` and are mounted by `#[cfg(test)]` `mod` lines, so the translator's source digest (the shader cache's key) does not see them. Keep it so: `cargo test -p larp-shader the_key_is_the_digest_of_the_sources_as_they_are`.

| File | What it is |
| --- | --- |
| `mod.rs`, `asm.rs`, `synthetic.rs` | the harness, the assembler, the fixtures written by hand |
| `console.rs`, `dxil.rs` | the two interpreters |
| `gen.rs` | random programs from a seed, as a tree of statements |
| `text.rs` | the same programs as text, a statement a line |
| `fuzz.rs` | the comparison of random programs, the campaign, the corpus's tests |
| `reduce.rs` | the least of a program that fails |
| `corpus/` | programs kept, each with the verdict it must have |
| `partition.rs` | the partition-invariance analysis (`src/emit/partition.rs`) against the console interpreter, and `LARP_WAVE_FLOW` |

## Every test run

`cargo test -p larp-shader` runs, besides the fixtures:

- `random_programs_match_the_console` and `plain_random_programs_match_the_console`: the programs of seeds 0 to 299, with every clean-up pass and with none;
- `the_corpus_keeps_its_verdicts`: every file of `corpus/` has the verdict it says, with the passes it says;
- `partition.rs`: the analysis' rules on programs written by hand, the metamorphic test on seeds 0 to 499, and the wave-wide form of five programs against the console.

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

Not generated at all, because the host may choose the result and `dxil.rs` then gives none: fused products (`v_fma_f32`), floats to integers, reciprocals and roots.

## The campaign

```sh
LARP_FUZZ_SEEDS=20000 cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

| Variable | Meaning | Default |
| --- | --- | --- |
| `LARP_FUZZ_SEEDS` | programs for each set of passes | 1000 |
| `LARP_FUZZ_START` | the first seed | 0 |
| `LARP_FUZZ_SECONDS` | stop each process after this long | none |
| `LARP_FUZZ_PASSES` | the sets of passes (`LARP_SHADER_OPT` values) | `default,0,1,2,4,8,16,32,64` |
| `LARP_FUZZ_REDUCE` | findings each process reduces and keeps | 16 |
| `LARP_FUZZ_KEEP` | the first words of the verdicts to reduce and keep | `disagree` |
| `LARP_FUZZ_GATE` | a switch to gate (below) | none |

One process runs for each set of passes, since a process reads `LARP_SHADER_OPT` once. The table it prints has a column for each set and a row for each verdict; the last row counts the translations a set of passes changes (compared, as text, with those made without passes), which says whether a pass ran at all. Each finding is reduced by `reduce.rs` and written to `corpus/` under a name made of its text, so the same least program is kept once.

To look at one program: `LARP_FUZZ_START=<seed> cargo test -p larp-shader --lib the_program_of_a_seed -- --ignored --nocapture` prints its text, its console code, its translation and its verdict (`LARP_FUZZ_FILE=<path>` for a program as text). To reduce a program written by hand: `LARP_FUZZ_FILE=<path> cargo test -p larp-shader --lib the_least_of_a_file -- --ignored --nocapture`.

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
- **`gen.rs` changes.** Every seed then makes another program. Files stay valid (they hold their program), but a `seed` line no longer names the program the seed makes: run the campaign over seeds 0 to 299 again.
- **`refused` and `unsupported` files** are lists of work: they fail, and are to be rewritten, when the translator or `dxil.rs` learns the construct.

## The gate of a new transformation

A new pass, or a new form the lowering emits behind a switch, is run against the same programs with the switch on:

```sh
LARP_FUZZ_SEEDS=20000 LARP_FUZZ_PASSES=default LARP_FUZZ_GATE=LARP_NEW_FORM=1 \
  cargo test -p larp-shader --release --lib fuzz::campaign -- --ignored --nocapture
```

For a new pass the setting is the passes themselves, every one and the new bit: `LARP_FUZZ_GATE=LARP_SHADER_OPT=0xff`. The test fails where a program disagrees with the switch and not without it, or where the switch changed no translation at all. It is not rejected when it prints, for N programs, 0 findings added and a count of translations that differ that is not small: a transformation that fired in a handful of programs was not tested. If the count is low, the generator does not make what the transformation looks for: add the construct to `gen.rs` first. Read the `refused` and `unsupported` rows of the gate's column too: a program the translator or `dxil.rs` does not take with the switch was not tested with it.

## What is not covered

Compute programs only, with raw buffers and root constants. No pixel, vertex or mesh stage, no image, sampler or LDS access, no scalar load from title memory, no 16-bit or 64-bit arithmetic, no operand modifier (`abs`, `neg`, SDWA, DPP), no lane move but `v_readfirstlane_b32`. A console wave of 64 run as two host waves of 32 (a host that says it has waves of 32) is not run: `dxil.rs` has no group barrier. The host is the interpreter: a driver's own compiler is not in the loop.
