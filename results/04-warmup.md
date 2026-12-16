# 04 — Warming up the package at the menu

Warm-up completed at the menu.
The process was stopped after a close request and a 20-second wait. The game’s exit code was unavailable.

The last three queue depth readings were 0, 0, 0.

## Pipeline queue

- pipelines: those of the title's creations in earlier runs are queued listed=83557 queued=83557 quad_mask_variants=11682 their_target_sets=7 without_a_stored_shader=0 ms=5810
- pipelines: every queued one is made, the title gets its input made=95239 held_ms=484133

## Cache key

- shader cache: keyed by the translator's sources: a change to its code translates every shader again why="the cache folder has no translation manifest (larp shader-manifest writes it)"

## Translations and cache reads

- shader cache: translated so far hits=20874 misses=1 verified_misses=0
- shader cache: translated so far hits=20874 misses=10 verified_misses=0
- shader cache: translated so far hits=20874 misses=100 verified_misses=0
- shader cache: translated so far hits=20874 misses=1000 verified_misses=0
- shader cache: served from the cache so far hits=20000 misses=0 verified_misses=0

## Host model

- host device: wave lanes min=32 max=64
- host shader probes native_half=false native_half_ops=false native_min_max=true rdna4=false
- host submission paths: the fed graphics heap is written in the card's memory where gpu_upload_heaps and fed_gpu_upload (LARP_FED_GPU_UPLOAD), else staged and copied up the copy queue; streamed geometry's buffers are whole where geometry_whole (LARP_GEOMETRY_WHOLE) and the card has geometry_whole_from_mb, else mapped tile by tile; LARP_SPARSE_IDLE_MS; LARP_LATE_MOST gpu_upload_heaps=false fed_gpu_upload=false geometry_whole=true card_memory_mb=12243 geometry_whole_from_mb=16384 sparse_idle_ms=2000 late_most=256

## Translation record fields

- signature 7b23ead4c8c0301accbeb03811f62147b70d1d6f20bdef9a36f8d094e8fe7e68
- host.amd 1
- host.rdna2 1
- host.rdna4 0
- host.max_wave 64
- host.view_heap_limit 999999
- host.view_title_limit 606782
- host.native_half 0
- host.native_half_ops 0
- host.native_min_max 1

## Device removal

No device removal was reported.

## Resuming after memory pressure

The first cold start stayed at the menu for about 61 minutes. The queue peaked at 95 196 pipelines. When shutdown was requested, 8 273 remained in the queue, with 0.59 GiB free on C:, 0.53 GiB of virtual memory available and 16.61 GiB of private memory in use by the process. The window did not close within 20 seconds. Only the campaign package process was stopped, with exit code −1. The last three readings were 7 993, 7 947 and 7 903. No GPU removal or driver reset was reported.

After shutdown, C: had 6.09 GiB free and 15.01 GiB of virtual memory was available. Warm-up resumed with the same package, retaining its cache writes and settings. The menu wait time above covers the second launch. It excludes the first part of the cold start.
