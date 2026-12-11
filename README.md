# VIper

VIper is a private research fork of [larp-amd](https://github.com/iceboerg00/larp-amd). It improves the Xbox Series shader translator and D3D12 submission path while preserving graphical fidelity. The reference PC has a Ryzen 5 5600G and a Radeon RX 6700 XT. You supply your own title files.

## Build and test

On Windows, use the repository's Rust toolchain, MSVC build tools, and a Windows SDK with DXC.

~~~powershell
cargo build --locked --release -p larp -p viper-probe -p viper-lab
cargo build --locked --release -p larp --features capture
cargo test --locked -p larp-gpu --features capture
cargo test --locked -p larp-shader -p viper-capture -p viper-record -p viper-synth
cargo test --locked -p viper-probe -p viper-lab
~~~

Both build commands write the runner to the same output path. Use the capture build for the producer and a version-matched probe and lab for offline retranslation. Z3 enables solver-backed checks and Radeon GPU Analyzer (RGA) enables optional ISA analysis.

For the Series S performance experiment, put `scripts/series-s-performance.cmd` beside `series-s.cmd` in a private package with the release build. It enables the indexed descriptor pass, mip preparation ahead of submission, and direct heap uploads where the driver supports them. Use the same render settings and turn off frame generation. Remove any comma-separated entry in the script to isolate it, or run `series-s.cmd` for the default profile. For direct runner launches, the corresponding `LARP_OPT_HEAP_PASS`, `LARP_TEX_AHEAD`, and `LARP_FED_GPU_UPLOAD` settings take precedence.

## Find the right entry point

| Work | Entry point |
| --- | --- |
| Runtime and CPU submission | larp-core, larp-hle, larp-gpu |
| Shader correctness and profitable substitutions | viper-lab verify, viper-lab synth, larp-shader |
| Capture, integrity check, replay and tuning | [Capture and Autolab](docs/viper/lab/autolab.md) |
| Repeatable runtime measurements | [Benchmark scripts](scripts/bench/README.md) |
| Hardware oracles, counterexamples and prior results | [Technical references and Git history](docs/viper/README.md) |
| Player setup and compatibility options | [Setup](docs/setup-and-quickstart.md), [configuration](docs/environment-variables.md), [troubleshooting](docs/troubleshooting-and-crashes.md) |

Use `--help` on any lab command to discover its inputs. Keep title files, saves, captures and raw analysis artifacts local.

## Credits and license

GPL-3.0-or-later. See [LICENSE](LICENSE). Based on [larp-amd](https://github.com/iceboerg00/larp-amd), [larp](https://github.com/larpcity/larp), [gamingwithhomie/larp](https://github.com/gamingwithhomie/larp), and [VIctory](https://github.com/Marvisak/VIctory). Thanks to Darner, MrEikka/jaxe, and the upstream contributors.
