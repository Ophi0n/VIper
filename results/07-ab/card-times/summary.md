# Bench card-times

- A uses the campaign package, larp.exe 07DAD6EDCA35, variables []
- B uses the campaign package, larp.exe 07DAD6EDCA35, variables [LARP_CARD_TIMES=1]

Reports kept: frame lines of 2000 draws/frame or more. A and B are medians over every kept report of the side; the spread is the largest gap between the medians of one side's runs.

| metric | A | B | B - A | % of A | spread | |
|---|---:|---:|---:|---:|---:|---|
| fps | 23.7 | 25.3 | 1.6 | 6.751 | 0 | one run: no spread |
| ms/frame | 42.1 | 39.6 | -2.5 | -5.938 | 0 | one run: no spread |
| ms preparing | 4.1 | 4.5 | 0.4 | 9.756 | 0 | one run: no spread |
| copies ms | 0 | 0 | 0 |  | 0 | one run: no spread |
| copies MB | 0.3 | 0.3 | 0 | 0 | 0 | one run: no spread |
| draws/frame | 5779 | 6203 | 424 | 7.337 | 0 | one run: no spread |
| present median ms | 39.9 | 39.9 | 0 | 0 | 0 | one run: no spread |
| present p95 ms | 52.3 | 49.7 | -2.6 | -4.971 | 0 | one run: no spread |
| present p99 ms | 58.1 | 56 | -2.1 | -3.614 | 0 | one run: no spread |
| present longest ms | 71.1 | 60.5 | -10.6 | -14.909 | 0 | one run: no spread |

Medians per run, with the 5th to 95th percentile for fps and ms/frame:

| run | reports | fps | ms/frame | ms preparing | copies ms | copies MB | draws/frame | present median ms | present p95 ms | present p99 ms | card graphics queue ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A-1 | 39 | 23.7 (20.05 to 28.12) | 42.1 (35.58 to 49.82) | 4.1 | 0 | 0.3 | 5779 | 39.9 | 52.3 | 58.1 |  |
| B-1 | 39 | 25.3 (19.19 to 28.49) | 39.6 (35.1 to 52.12) | 4.5 | 0 | 0.3 | 6203 | 39.9 | 49.7 | 56 | 29.95 |
| A-all | 39 | 23.7 (20.05 to 28.12) | 42.1 (35.58 to 49.82) | 4.1 | 0 | 0.3 | 5779 | 39.9 | 52.3 | 58.1 |  |
| B-all | 39 | 25.3 (19.19 to 28.49) | 39.6 (35.1 to 52.12) | 4.5 | 0 | 0.3 | 6203 | 39.9 | 49.7 | 56 | 29.95 |
