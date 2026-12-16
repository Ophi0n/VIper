# 07 — CardTimes instrumentation overhead

Randomization seed **910000218**. Series S at 1080p with FSR Balanced and frame generation off.
A is the baseline. B enables detailed GPU timing.

## Run validity

| Series | Round | Order | Side | End condition | Reports kept | Peak in-game queue depth | Last three queue depths | CardTimes | GPU removed | Decision |
|---|---:|---:|---|---|---:|---:|---|---|---|---|
| card-times | 1 | 1 | A | window elapsed | 39 | 0 | 0, 0, 0 | no | no | kept |
| card-times | 1 | 2 | B | window elapsed | 39 | 0 | 0, 0, 0 | yes | no | kept |
| card-times | 2 | 1 | A | window elapsed | 39 | 0 | 0, 0, 0 | no | no | excluded (other side of the round unavailable or excluded) |
| card-times | 2 | 2 | B | window elapsed | 39 | 1 | 0, 0, 0 | yes | no | excluded (in-game reports show pipeline compilation) |
| card-times | 3 | 1 | B | window elapsed | 39 | 1 | 0, 0, 0 | yes | no | excluded (in-game reports show pipeline compilation) |
| card-times | 3 | 2 | A | window elapsed | 40 | 1 | 0, 0, 0 | no | no | excluded (in-game reports show pipeline compilation) |

The standard filter keeps reports with at least 2,000 draws per frame, including shutdown reports after the scheduled window. Both card-times A-1 (4) and card-times B-1 (4) include such reports.

## Reports with pipeline compilation during measurement

- B-2 (card-times) had 1 report with compilation at 168.7 s on the timer, with 6828 draws/frame, a queue depth of 1 and 0 dropped draws/frame.
- B-3 (card-times) had 1 report with compilation at 40.4 s on the timer, with 7312 draws/frame, a queue depth of 1 and 0 dropped draws/frame.
- A-3 (card-times) had 1 report with compilation at 46.4 s on the timer, with 6002 draws/frame, a queue depth of 1 and 0 dropped draws/frame.

## Startup before in-game sampling

| Series | Round | Side | Pipelines listed | Quad-mask variants | Target sets | Menu wait (ms) | Observed verified cache misses |
|---|---:|---|---:|---:|---:|---:|---:|
| card-times | 1 | A | 83557 | 11682 | 7 | 304561 | 0 |
| card-times | 1 | B | 83558 | 11682 | 7 | 220517 | 0 |
| card-times | 2 | A | 83562 | 13723 | 8 | 375178 | 489 |
| card-times | 2 | B | 83567 | 13723 | 8 | 209739 | 0 |
| card-times | 3 | B | 83576 | 13725 | 8 | 198986 | 0 |
| card-times | 3 | A | 83579 | 13728 | 8 | 194232 | 0 |

The verified cache miss count is the highest value logged before the first in-game report with at least 2,000 draws per frame. This gives an observed bound. The check for ongoing compilation uses the in-game reports.

## Visual check after the first run

> No visible difference

Observation recorded at the end of A-1.

## Reported route deviation

A driving collision during B-2 (run 4) may explain an unusual observation.
The exact time and the effect on the measurements are unknown.

## Treatment of rounds 2 and 3

The raw data includes pairs 2 and 3. Only pair 1 qualifies for the main warm-cache comparison. The session ended after the six scheduled runs, with no reruns.

## Median report values for accepted rounds

| Metric | A | B |
|---|---:|---:|
| ms/frame | 42.1 | 39.6 |
| fps | 23.7 | 25.3 |
| ms preparing | 4.1 | 4.5 |
| present p99 ms | 58.1 | 56 |
| present longest ms | 71.1 | 60.5 |

The longest present is the median of the maximum present times in each five-second report.

## Comparisons by round

**1 complete, valid round.** A paired comparison requires two pairs. An inconclusive verdict means that this trial could not establish the overhead.

| Metric | Pairs used | B/A | 95% CI | Test | p | Verdict at δ = 3% |
|---|---:|---:|---|---|---:|---|
| game.frame_ms | 1 (descriptive) | 0.9406 | unavailable | — | — | inconclusive |
| game.preparing_ms | 1 (descriptive) | 1.0976 | unavailable | — | — | inconclusive |
| game.fps | 1 (descriptive) | 1.0675 | unavailable | — | — | inconclusive |
| game.present_p95_ms | 1 (descriptive) | 0.9503 | unavailable | — | — | inconclusive |
| game.present_p99_ms | 1 (descriptive) | 0.9639 | unavailable | — | — | inconclusive |

The sealed viper.run/1 records contain package paths and remain local. The tables above omit those paths.

With only one valid pair, B/A describes the two runs alone. The intervals and tests from the tool remain in the local output because they cannot provide a reliable uncertainty estimate or p-value for a single pair.
