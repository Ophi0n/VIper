// NOT YET RUN ON ANY GPU. Designed for an RX 6700 XT (RDNA 2); no result exists.
//
// A structural probe: in a compute shader with [WaveSize(64)], is a host wave a console
// wave? The console runs a thread group as consecutive runs of 64 threads (32 without
// wave64), lane n of a wave being thread `first + n`. If the host does the same, class
// `Wave` of the typed IR has a host counterpart in compute programs: a wave-uniform value
// may be emitted as one, and a wave-wide branch kept (docs/viper/vir-design.md,
// "Target-specialised backends").
//
// Build each variant: dxc -T cs_6_6 -E main [-D WAVE=32|64] [-D THREADS_X=..] [-D THREADS_Y=..]
// [-D DIVERGE=1] wave_layout.hlsl. Run many dispatches of several groups, idle and under load.
// `viper-probe wave-layout` (apps/viper-probe) builds and runs the variants and checks the
// predicate below.
//
// Each thread stores twelve dwords at 48 * its flattened index over the dispatch (the
// last six with DIVERGE only):
//   0  SV_GroupIndex
//   4  WaveGetLaneIndex()
//   8  WaveGetLaneCount()
//   12 WaveReadLaneFirst(SV_GroupIndex)        the wave's first thread: names the wave
//   16 WaveActiveCountBits(true)               the lanes that run with it
//   20 WaveActiveMax(SV_GroupIndex) - WaveActiveMin(SV_GroupIndex)
//
// The host wave IS the console wave when, for every thread of every group of every run:
//   lane index == group index % WAVE, lane count == WAVE,
//   first == group index - group index % WAVE,
//   count == min(WAVE, threads of the group - first), spread == count - 1.
// One counterexample (a reordered wave, a wave across groups, a short wave in the middle
// of a group) settles it the other way. With DIVERGE the same is asked again inside a
// branch only odd threads take and after it: whether the wave reconverges (count back to
// the full wave at offset 44) is what makes a wave-wide branch safe to keep.
//
// Where they would live: beside the start-up probes of crates/larp-gpu/src/half_probe.rs
// (a compute pipeline made once per device, its verdict kept in a process-wide flag that
// the translator reads, as `half_convert::native` is) for the verdict the translator
// keys on, and beside crates/larp-shader/src/emit/buffer_tests.rs (Windows-only tests
// that run a translation on the adapter) for the semantic probes.

#ifndef WAVE
#define WAVE 64
#endif
#ifndef THREADS_X
#define THREADS_X 64
#endif
#ifndef THREADS_Y
#define THREADS_Y 1
#endif

RWByteAddressBuffer results : register(u0);
cbuffer Dispatch : register(b0) { uint groups_x; };

[WaveSize(WAVE)]
[numthreads(THREADS_X, THREADS_Y, 1)]
void main(uint3 group : SV_GroupID, uint index : SV_GroupIndex)
{
    uint at = 48 * ((group.x + groups_x * group.y) * THREADS_X * THREADS_Y + index);
    results.Store(at + 0, index);
    results.Store(at + 4, WaveGetLaneIndex());
    results.Store(at + 8, WaveGetLaneCount());
    results.Store(at + 12, WaveReadLaneFirst(index));
    results.Store(at + 16, WaveActiveCountBits(true));
    results.Store(at + 20, WaveActiveMax(index) - WaveActiveMin(index));
#ifdef DIVERGE
    if (index & 1)
    {
        results.Store(at + 24, WaveGetLaneIndex());
        results.Store(at + 28, WaveActiveCountBits(true));
        results.Store(at + 32, WaveReadLaneFirst(index));
    }
    results.Store(at + 36, WaveGetLaneIndex());
    results.Store(at + 40, WaveReadLaneFirst(index));
    results.Store(at + 44, WaveActiveCountBits(true));
#endif
}
