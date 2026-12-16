"""Regenerate the README figure with Python 3. No external dependencies."""

import csv
from pathlib import Path
from statistics import median

folder = Path(__file__).parent
with (folder / "passes.csv").open(newline="", encoding="utf-8") as f:
    rows = list(csv.DictReader(f))

ink, muted, grid = "#fff8f1", "#c5bdd7", "#403652"
colors = {"LarpCity": "#bba5ef", "VIper": "#ff91ab"}


def panel(height, title, description):
    return [f'''<svg xmlns="http://www.w3.org/2000/svg" width="960" height="{height}" viewBox="0 0 960 {height}" role="img" aria-labelledby="title description">
<title id="title">{title}</title>
<desc id="description">{description}</desc>
<rect width="960" height="{height}" rx="20" fill="#1c162a"/>
<g font-family="Inter, Segoe UI, Helvetica, Arial, sans-serif" style="font-variant-numeric:tabular-nums">''']


def label(x, y, value, size=18, color=ink, weight=400, anchor="start"):
    svg.append(f'<text x="{x}" y="{y}" text-anchor="{anchor}" font-size="{size}" '
               f'font-weight="{weight}" fill="{color}">{value}</text>')


def line(x1, y1, x2, y2, color=grid, width=1):
    svg.append(f'<path d="M{x1} {y1} L{x2} {y2}" stroke="{color}" stroke-width="{width}"/>')


def summary(name, metric):
    return median(float(r[metric]) for r in rows if r["runtime"] == name)


def scale(ms):
    return round(220 + (ms - 30) * 16, 2)


svg = panel(410, "Frame and GPU timings on a Radeon RX 6700 XT",
            "Lines span the median to the 99th percentile. Ticks mark the 95th. "
            "Each statistic is the median across runs. Both GPU metrics use the same scale.")
label(32, 43, "Frame time", 25, ink, 650)
label(200, 43, "Milliseconds per frame  /  lower is better", 17, muted)
columns = (735, 831, 927)
for x, header in zip(columns, ("Median", "P95", "P99")):
    label(x, 43, header, 17, muted, 600, "end")
line(32, 64, 928, 64)
for ms in range(30, 56, 5):
    x = scale(ms)
    line(x, 80, x, 180)
    label(x, 204, ms, 16, muted, 400, "middle")

for i, (name, color) in enumerate(colors.items()):
    y = 101 + i * 58
    runs = sum(r["runtime"] == name for r in rows)
    label(32, y + 7, name, 20, color, 650)
    label(187, y + 6, f"{runs} run" if runs == 1 else f"{runs} runs", 16, muted, 500, "end")
    values = [summary(name, f"frame_p{p}_ms") for p in (50, 95, 99)]
    a, b, c = map(scale, values)
    line(a, y, c, y, color, 3)
    svg.append(f'<circle cx="{a}" cy="{y}" r="7" fill="{color}"/>')
    line(b, y - 7, b, y + 7, color, 3)
    svg.append(f'<circle cx="{c}" cy="{y}" r="5" stroke="{color}" stroke-width="3" fill="#1c162a"/>')
    for x, val in zip(columns, values):
        label(x, y + 7, f"{val:.2f}", 20, ink if x == columns[0] else muted, 600, "end")

line(32, 230, 928, 230)
line(480, 254, 480, 379)
for x, metric, title in [(32, "busy", "GPU busy"), (508, "wait", "GPU wait")]:
    label(x, 274, title, 22, ink, 650)
    label(x + 420, 274, "Median  /  ms", 16, muted, 500, "end")
    for i, (name, color) in enumerate(colors.items()):
        y = 315 + i * 43
        value = summary(name, f"gpu_{metric}_p50_ms")
        label(x, y + 6, name, 18, color, 600)
        line(x + 105, y, x + 346, y, grid, 11)
        line(x + 105, y, round(x + 105 + value * 7, 2), y, color, 11)
        label(x + 420, y + 7, f"{value:.2f}", 20, ink, 600, "end")

svg.append("</g></svg>")
(folder / "frame-times.svg").write_bytes(("\n".join(svg) + "\n").encode())

with (folder / "pacing.csv").open(newline="", encoding="utf-8") as f:
    samples = list(csv.DictReader(f))

svg = panel(408, "Slowest frame in each second of two separate runs",
            "One 100-second run each, with different output buffers and texture pools. "
            "Gold marks seconds with at least one frame over 50 ms.")
label(32, 43, "Slowest frame each second", 24, ink, 650)
label(928, 43, "Different buffers and streaming limits", 17, muted, 500, "end")
line(32, 63, 928, 63)
gold = "#ffda8f"
for i, (name, color) in enumerate([("VIper", colors["VIper"]), ("Bogdy 2.4.0", "#88d6d1")]):
    series = [r for r in samples if r["runtime"] == name]
    y = 100 + i * 144
    label(32, y, name, 20, color, 650)
    label(185, y, series[0]["buffer"].replace("x", " × ") + "   /   " + series[0]["present_mode"], 17, muted)
    over = sum(int(r["over_50_ms"]) for r in series)
    label(928, y, f"{over} frames over 50 ms", 18, gold, 600, "end")
    for ms in (50, 90):
        pos = y + 106 - ms
        line(100, pos, 928, pos)
        label(84, pos + 5, f"{ms} ms", 15, muted, 400, "end")
    for r in series:
        x = round(100 + (int(r["second"]) + 0.5) * 8.28, 2)
        top = round(y + 106 - float(r["peak_ms"]), 2)
        line(x, y + 106, x, top, gold if int(r["over_50_ms"]) else color, 5)
    line(100, y + 106, 928, y + 106)
for sec in range(0, 101, 20):
    label(100 + sec * 8.28, 385, f"{sec} s", 16, muted, 400, "middle")
svg.append("</g></svg>")
(folder / "pacing.svg").write_bytes(("\n".join(svg) + "\n").encode())
