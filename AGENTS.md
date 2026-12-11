# Working on VIper

Think before coding. Identify the problem, define success, make the smallest change that achieves it, and verify the result. Explore aggressively, validate proportionally to risk, and deploy prudently. Judge progress by behavior and evidence. Code is the source of truth. Git is the history.

Keep changes surgical. Reuse an existing implementation when it fits. Add tests, comments, instrumentation or references when they establish an invariant, cover a meaningful risk, or make an experiment reproducible. Make reasonable reversible decisions autonomously. Use English for project-owned text and preserve localization and third-party material.

## Boundaries

- Keep title files, shader binaries and listings, captures, saves, traces, raw logs, and personal paths on the local machine. Publish aggregate measurements, program IDs and synthetic artifacts only.
- Preserve graphical fidelity. Label static estimates, solver proofs, WARP results, hardware replay and in-game measurements by their actual scope. Keep unproven or inexact variants opt-in. Exclude frame generation from native performance claims.
- Keep global wave widening (`LARP_AMD_WIDEN=all`) to offline compiler analysis. It has crashed an AMD driver compiler. Stop a GPU experiment on device loss and inspect the failure before retrying.
- Use isolated lab packages and working directories. Preserve installed builds, saves and working shader caches. Use trusted tools and source, and obtain authorization before installing software or running the game for a test.
- Use atomic Git commits and push meaningful checkpoints on a dedicated branch. Preserve history, tags and results. Changes to protected branches require authorization.

Start at [README.md](README.md) for build and test commands, then use the relevant [lab reference](docs/viper/README.md). Check the recorded capture-to-replay workflow when changing its producer, format, translator, or consumer.
