# Verify and Synth

Verify compares translation behavior at several levels. The typed IR models console instruction semantics. SMT tests check equivalence over values in the model. Independent decoder and arithmetic references challenge the model. D3D12 probes check behavior on WARP or a physical adapter.

## Verify

```powershell
cargo test --locked -p larp-shader
cargo test --locked -p viper-probe -p viper-capture
```

Set `LARP_SMT_REQUIRED=1` to fail a proof test if Z3 is missing. Set `LARP_SMT_SOLVER` to select the binary and `LARP_SMT_TIMEOUT_MS` to bound each query. Run `cargo test --locked --release -p viper-synth` to check synthesis and the exported table.

The [disagreement register](desaccords/) records which references agree, which share a source and which questions remain open. The [saved verdicts](tv/verdicts.json) belong to the translator revision recorded in that file. They do not certify every translation in the current build.

For reproduction against the historical source, use the [pinned tools and versions](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/.github/workflows/oracles.yml), [differential tests](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/crates/larp-shader/difftest/README.md) and [reduced counterexamples](https://github.com/Ophi0n/VIper/tree/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/crates/larp-shader/difftest/corpus/tv). The [archived validation report](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/validation-traductions.md) records form IDs, gaps and reproduction details.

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

`synth export` uses [the registry](synth/rules.jsonl) and [the selection](synth/selection.txt) to generate `crates/larp-shader/src/emit/synth_rules.rs`. Run it from the repository root after changing those inputs. Use `--out` to generate a comparison copy elsewhere. Test the selection with the translator suite and synthetic GPU probes, then use [Autolab](../lab/autolab.md) for exact output checks and performance measurements. An exported rule is a research candidate. The play build does not automatically enable it.

The [archived Synth integration report](https://github.com/Ophi0n/VIper/blob/bc178fc00eb6cdf35abd8d5fce492b27bad1686e/docs/viper/nuit/synth-integration.md) retains the original rule derivations, family tests and hardware test plan.
