"""UNTESTED. GPU time per title program in a RenderDoc capture, and with DXIL substituted.

Never run: written from RenderDoc's Python API documentation (FetchCounters, BuildTargetShader,
ReplaceResource, RemoveReplacement), see docs/viper/lab/capture-niveau-c.md, "Niveau B". Runs in
RenderDoc's own Python (qrenderdoc's shell, or a Python with the renderdoc module on its path).

The capture is of a release build with LARP_MARKERS=1: a marker "<kind> [<stage> <hash>, ...]"
before every draw and dispatch names the title's programs. Each draw or dispatch is charged to
the last marker before it. For each file <hash>.<stage>.dxil given with --replace (the names of
shaders/replace), the program's shader is replaced by that DXIL in every event it runs, the
counters fetched again, and the replacement removed.

Usage: python renderdoc_programs.py frame.rdc [--repeats N] [--replace a.pixel.dxil ...]
Prints program hashes and numbers only.
"""

import argparse
import csv
import os
import statistics
import sys

import renderdoc as rd

STAGES = {
    "vertex": rd.ShaderStage.Vertex,
    "pixel": rd.ShaderStage.Pixel,
    "compute": rd.ShaderStage.Compute,
    "mesh": rd.ShaderStage.Mesh,
}
KINDS = ("draw ", "indexed ", "dispatch ", "mesh ", "indirect ")


def open_capture(path):
    rd.InitialiseReplay(rd.GlobalEnvironment(), [])
    cap = rd.OpenCaptureFile()
    if cap.OpenFile(path, "", None) != rd.ResultCode.Succeeded:
        sys.exit(f"cannot open {path}")
    if not cap.LocalReplaySupport():
        sys.exit("this capture cannot be replayed here")
    result, controller = cap.OpenCapture(rd.ReplayOptions(), None)
    if result != rd.ResultCode.Succeeded:
        sys.exit(f"cannot replay {path}: {result}")
    return cap, controller


def programs_by_event(controller):
    """Event id of each draw and dispatch -> the marker text before it."""
    found = {}
    marker = None

    def walk(actions):
        nonlocal marker
        for action in actions:
            name = action.customName or ""
            if action.flags & rd.ActionFlags.SetMarker and name.startswith(KINDS):
                marker = name
            elif action.flags & (rd.ActionFlags.Drawcall | rd.ActionFlags.Dispatch) and marker:
                found[action.eventId] = marker
                marker = None
            walk(action.children)

    walk(controller.GetRootActions())
    return found


def durations(controller):
    counter = rd.GPUCounter.EventGPUDuration
    if counter not in controller.EnumerateCounters():
        sys.exit("no EventGPUDuration counter on this replay")
    return {r.eventId: r.value.d * 1e6 for r in controller.FetchCounters([counter])}


def per_program(controller, events, repeats):
    runs = [durations(controller) for _ in range(repeats)]
    totals = {}
    for run in runs:
        sums = {}
        for event, program in events.items():
            sums[program] = sums.get(program, 0.0) + run.get(event, 0.0)
        for program, us in sums.items():
            totals.setdefault(program, []).append(us)
    return {p: statistics.median(us) for p, us in totals.items()}


def replace(controller, events, path):
    """Substitutes the DXIL at `path` for its program; returns a callable that undoes it."""
    hash_, stage = os.path.basename(path).split(".")[:2]
    wanted = f"{stage} {hash_}"
    first = next((e for e, p in sorted(events.items()) if wanted in p), None)
    if first is None:
        sys.exit(f"no event runs {wanted}")
    controller.SetFrameEvent(first, True)
    original = controller.GetPipelineState().GetShader(STAGES[stage])
    with open(path, "rb") as f:
        dxil = f.read()
    built, errors = controller.BuildTargetShader(
        "main", rd.ShaderEncoding.DXIL, dxil, rd.ShaderCompileFlags(), STAGES[stage]
    )
    if built == rd.ResourceId.Null():
        sys.exit(f"{path} refused: {errors}")
    controller.ReplaceResource(original, built)

    def undo():
        controller.RemoveReplacement(original)
        controller.FreeTargetResource(built)

    return wanted, undo


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("capture")
    parser.add_argument("--repeats", type=int, default=5)
    parser.add_argument("--replace", nargs="*", default=[])
    args = parser.parse_args()
    cap, controller = open_capture(args.capture)
    events = programs_by_event(controller)
    base = per_program(controller, events, args.repeats)
    out = csv.writer(sys.stdout)
    out.writerow(["programs", "variant", "median_us"])
    for program, us in sorted(base.items(), key=lambda kv: -kv[1]):
        out.writerow([program, "translated", f"{us:.3f}"])
    for path in args.replace:
        wanted, undo = replace(controller, events, path)
        timed = per_program(controller, events, args.repeats)
        undo()
        for program, us in timed.items():
            if wanted in program:
                out.writerow([program, os.path.basename(path), f"{us:.3f}"])
    controller.Shutdown()
    cap.Shutdown()
    rd.ShutdownReplay()


if __name__ == "__main__":
    main()
