# Contributing to VIper

Pull requests against `main` are welcome. VIper is an occasional project. I can't promise a review, a merge or a release. **Fork it if you want to move at your own pace.** You're welcome to maintain a different direction and send back just the parts that make sense here.

## A useful pull request

1. **Keep one change easy to review.** Explain the problem, what you changed and how someone else can check it. A small reproducer or a counterexample is useful on its own.
2. **Preserve working configurations.** Keep rendering quality and numerical behaviour intact. Gate a workaround on the capability or driver behaviour that requires it. State which hardware you tested and what remains unknown.
3. **Show the evidence that fits the change.** Run the relevant tests. For performance work, include the baseline commit, settings, hardware, driver and frame-time distribution. Report shader replay timings separately from gameplay. Mention any cache invalidation or new switches.

See [Build and test](README.md#build-and-test), the [source map](docs/architecture.md) and the [lab guide](docs/viper/README.md). For pipeline changes, preserve cache isolation by adapter, driver and capture mode.

## What to share

Small synthetic cases, aggregate timings and concise reproduction steps are ideal. Keep game data, saves, captures, shader dumps, executables, keys, raw logs and personal paths out of issues and patches. [Report security concerns privately](SECURITY.md).

Submit only work you can share under [GPL-3.0-or-later](LICENSE). Keep third-party licenses and attribution intact and identify the source of any port.
