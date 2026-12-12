# Verify and Synth

Verify compares translation behavior at several levels. The typed IR models console instruction semantics. SMT tests check equivalence over values in the model. Independent decoder and arithmetic references challenge the model. D3D12 probes check behavior on WARP or a physical adapter.

## Verify

```powershell
cargo test --locked -p larp-shader
cargo test --locked -p viper-probe -p viper-capture
```

Set `LARP_SMT_REQUIRED=1` when a proof run must fail if Z3 is absent. `LARP_SMT_SOLVER` can name the solver binary and `LARP_SMT_TIMEOUT_MS` controls its per-query limit. The full per-form run updates `tv/verdicts.json` by default. To reproduce it without replacing the checked-in evidence, set `LARP_TV_JSON` to a separate absolute output file.

```powershell
cargo test --locked --release -p larp-shader --lib vir::smt_forms::every_form -- --ignored --nocapture
cargo test --locked -p larp-shader --lib vir::synth_rules::gpu -- --nocapture
```

The [Oracles workflow](../../../.github/workflows/oracles.yml) gives the pinned independent tool versions and setup. Its decoder job dumps title-independent encodings and checks them against `llvm-mc` for `gfx1030`. Its arithmetic job compares the derived interpreter with the pinned rocjitsu implementation. The fast translator suite also consumes checked-in hardware vectors. Inspect the [disagreement register](desaccords/) for machine-readable provenance, known differences, and unresolved questions. The [differential test guide](../../../crates/larp-shader/difftest/README.md) describes the seeds and reproduction procedure.

Keep reduced executable counterexamples in [`crates/larp-shader/difftest/corpus/tv`](../../../crates/larp-shader/difftest/corpus/tv/). The [archived validation report](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/validation-traductions.md) and [oracle report](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/oracles.md) record the historical form IDs, gaps and reproduction details.

## Synth

```powershell
cargo build --locked --release -p viper-lab
$lab = (Resolve-Path .\target\release\viper-lab.exe).Path
& $lab synth list --set viper
& $lab synth run --set viper --out "$work\synth" --budget 120
& $lab synth report --out "$work\synth"
& $lab synth applies $localShaderDump --out "$work\applies"
```

`synth run` searches and proves rewrites using Z3, saves its journal, and resumes with the same settings. `synth applies` counts candidate sites in local console programs. Its site counts and static costs are evidence for choosing tests. Replay and in-game comparisons measure performance.

`synth export` uses [the registry](synth/rules.jsonl) and [the selection](synth/selection.txt) to generate `crates/larp-shader/src/emit/synth_rules.rs`. Run it from the repository root after changing those inputs. Use `--out` to generate a comparison copy elsewhere. Test the selection with the translator suite and synthetic GPU probes, then use [Autolab](../lab/autolab.md) for exact output checks and performance measurements. `LARP_SYNTH_RULES` selects rule families in the translator.

The [archived Synth integration report](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/synth-integration.md) retains the original rule derivations, family tests and hardware test plan.
