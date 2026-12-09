"""UNTESTED. GPU time per title program from PIX event lists (pixtool save-event-list).

Never run on a real event list: PIX's column names are not verified. The layer's markers
(LARP_MARKERS=1) come right before each draw and dispatch, as "<kind> [<stage> <hash>, ...]";
the first timed event after a marker is charged to its programs. Each file is one playback of
the same capture; a program's time is the median over the playbacks.

Usage: python pix_events.py events-1.csv [events-2.csv ...] > programs.csv
Prints program hashes and numbers only, never a name or a value of the title's.
"""

import csv
import re
import statistics
import sys

MARKER = re.compile(r"^(draw|indexed|dispatch|mesh|indirect) \[(.*)\]$")
NAME_COLUMNS = ("Name", "Event Name", "Event")
DURATION = re.compile(r"duration", re.IGNORECASE)


def column(header, wanted):
    for name in header:
        if wanted(name):
            return name
    sys.exit(f"no such column among {header}")


def nanoseconds(name, text):
    value = float(text.replace(",", ""))
    if "(ms)" in name:
        return value * 1e6
    if "(us)" in name or "(µs)" in name:
        return value * 1e3
    return value


def playback(path):
    with open(path, newline="", encoding="utf-8-sig") as f:
        rows = list(csv.DictReader(f))
    if not rows:
        return {}
    header = list(rows[0].keys())
    name = column(header, lambda c: c in NAME_COLUMNS)
    duration = column(header, lambda c: DURATION.search(c) is not None)
    times = {}
    program = None
    for row in rows:
        marker = MARKER.match(row[name].strip())
        if marker:
            program = (marker.group(1), marker.group(2))
            continue
        if program is None or not row[duration].strip():
            continue
        entry = times.setdefault(program, [0, 0.0])
        entry[0] += 1
        entry[1] += nanoseconds(duration, row[duration])
        program = None
    return times


def main(paths):
    runs = [playback(p) for p in paths]
    programs = sorted({key for run in runs for key in run})
    out = csv.writer(sys.stdout)
    out.writerow(["kind", "programs", "events", "median_us", "min_us", "max_us", "playbacks"])
    rows = []
    for key in programs:
        totals = [run[key][1] / 1e3 for run in runs if key in run]
        events = max(run[key][0] for run in runs if key in run)
        rows.append([key[0], key[1], events, statistics.median(totals), min(totals), max(totals), len(totals)])
    for row in sorted(rows, key=lambda r: -r[3]):
        out.writerow(row[:3] + [f"{v:.3f}" for v in row[3:6]] + [row[6]])


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    main(sys.argv[1:])
