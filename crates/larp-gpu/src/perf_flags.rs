//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Each flag can be overridden without rebuilding.

use std::sync::OnceLock;

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = std::env::var_os(var)
            .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"));
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

#[inline]
fn env_opt_in(cell: &OnceLock<bool>, var: &str, label: &str, preset: Option<&str>) -> bool {
    *cell.get_or_init(|| {
        let on = match std::env::var_os(var) {
            Some(value) => value == "1" || value.eq_ignore_ascii_case("on"),
            // Older package launchers discard inherited LARP_* variables.
            None => preset.is_some_and(|name| {
                std::env::var("VIPER_PERFORMANCE")
                    .is_ok_and(|flags| flags.split(',').any(|flag| flag.trim() == name))
            }),
        };
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_FAST_HEAP_TABLES", "fast heap table cache")
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_COPY_BATCH", "copy-upload batching & coalescing")
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_VIEW_MIRROR", "descriptor view mirror fast path")
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_LIST_REUSE", "command-list reset/recycle fast path")
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "LARP_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
    )
}

#[inline]
pub(crate) fn opt_sampler_stands() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_SAMPLER_STANDS", "lock-free check of sampler table entries at a draw")
}

#[inline]
pub(crate) fn opt_input_same() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_INPUT_SAME", "vertex and index buffers set again with the same views kept as recorded")
}

#[inline]
pub(crate) fn opt_draw_tally() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_DRAW_TALLY", "draws counted per list and added to the total in batches")
}

#[inline]
pub(crate) fn opt_pipeline_keep() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_PIPELINE_KEEP", "one lock per change of pipeline for its hold and its name")
}

#[inline]
pub(crate) fn opt_card_clock() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_OPT_CARD_CLOCK", "the card's clock stands while nothing reads it")
}

/// The once-a-frame pass over the view heap's buffer views that shaders pick
/// by index (`crate::draw`, `State::heap_buffers`) finds the slots a change
/// names by where their watched ranges begin, keeps the copies it refreshes
/// from pass to pass, and asks their refreshes under one lock of the list
/// (`LARP_OPT_HEAP_PASS=1`; off by default until it has run on a card).
/// Ported from lisan-al-gaib 455698a9, which measured the pass at 1.25 ms a
/// frame against 3 to 6 before on an RX 7700 XT.
#[inline]
pub(crate) fn opt_heap_pass() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_OPT_HEAP_PASS", "the heap pass's slots found by range, its copies kept, its refreshes under one lock", Some("heap-pass"))
}

/// A mip change's host texture is made on a thread of its own from the
/// change's opening, while the title reads the levels' bytes, instead of by
/// the submission that copies them in (`crate::mips`, `LARP_TEX_AHEAD=1`;
/// off by default until it has run on a card). Ported from lisan-al-gaib
/// 18138c9b, on by default there (`LARP_TEX_AHEAD=0` turned it off): one
/// drive on an RX 7700 XT, frames over 40 ms 97 to 4, over 100 ms 7 to 0.
#[inline]
pub(crate) fn tex_ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_TEX_AHEAD", "mip changes' host textures made ahead, on a thread of their own", Some("tex-ahead"))
}

/// The pipeline workers pass over a queued pipeline with a shader whose
/// first pipeline another worker is still making, so that no two of them
/// translate or have the driver compile one shader at once
/// (`crate::pipeline::make`, `LARP_PIPELINE_SPREAD=1`; off by default: only
/// measured on NVIDIA). Ported from larpcity 1243a7b0.
#[inline]
pub(crate) fn pipeline_spread() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_PIPELINE_SPREAD", "pipeline workers take no shader another worker compiles first", None)
}

/// The fed graphics heap is written by the CPU straight into the card's
/// memory, through a `D3D12_HEAP_TYPE_GPU_UPLOAD` heap the CPU maps
/// (`LARP_FED_GPU_UPLOAD=1` turns it on; off by default until it has run on
/// a card with this port: it was ported by hand and never executed). Off where the device has no such
/// heaps (no resizable BAR), where the feed stages through upload arenas and
/// the copy queue as before: `Host::fed_buffer_in_gpu_upload_heap` says once
/// which it is and why.
///
/// The feed queues thousands of small `CopyBufferRegion`s a frame through the
/// staging arenas, and every host submission's graphics queue then waits on
/// the copy queue's fence for them: 0.85 ms a frame on a smooth 5 s window and
/// 2.1 ms on a choppy one, up to 124 ms, with the card standing idle
/// (larp-amd pull request 832). Writing the bytes where they are read removes
/// the copies, the arenas, and the cross-queue wait whole.
#[inline]
pub(crate) fn fed_gpu_upload() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_opt_in(&ON, "LARP_FED_GPU_UPLOAD", "the fed graphics heap written by the CPU in the card's memory", Some("gpu-upload"))
}

/// Streamed geometry's pieces are committed whole rather than mapped tile by
/// tile (`LARP_GEOMETRY_WHOLE=0` turns it off). Only where the card has
/// [`GEOMETRY_WHOLE_VRAM`] or more: the buffers are 256 MiB each and a drive
/// holds four.
///
/// A mapping is an operation on the graphics queue that the copy queue then
/// waits for (`Host::copies_behind_tiles`), so a piece taken or given back
/// stalls both queues: the profile showed 62.6 ms and 123.8 ms stretches of
/// "a submission sent and not begun, behind a wait for the copy queue" beside
/// "mip handles' copies" and "a submission not yet sent", at the moments the
/// title streams a new part of the map in (larp-amd pull request 832).
#[inline]
pub(crate) fn geometry_whole() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "LARP_GEOMETRY_WHOLE", "streamed geometry's pieces committed whole, not mapped tile by tile")
}

/// The card memory, in bytes, from which [`geometry_whole`] is worth it: 16 GiB.
pub(crate) const GEOMETRY_WHOLE_VRAM: u64 = 16 << 30;

/// A whole number an environment variable gives, `default` where it is not
/// set or below `least`.
fn env_number(var: &str, default: u64, least: u64) -> u64 {
    std::env::var(var).ok().and_then(|v| v.trim().parse().ok()).filter(|n| *n >= least).unwrap_or(default)
}

/// How long a mapped chunk of a reserved buffer (`crate::sparse`) stands with
/// no user before it is unmapped, in microseconds: 2 s, or
/// `LARP_SPARSE_IDLE_MS` milliseconds.
///
/// larp-amd pull request 832 raised it to 30 s on every card, for every class
/// of buffer: an unmap is an `UpdateTileMappings` on the graphics queue that
/// the copy queue's sends then wait for, and at 2 s a piece released and taken
/// again a few seconds later pays two mappings. That holds the memory of every
/// idle chunk, ray tracing's too, 28 s longer on a card whose 12 GB are full,
/// and it is not what makes the fed heap or the whole buffers work, so it
/// stays 2 s here and `LARP_SPARSE_IDLE_MS=30000` is the pull request's value.
pub(crate) fn sparse_idle_us() -> u64 {
    static US: OnceLock<u64> = OnceLock::new();
    *US.get_or_init(|| env_number("LARP_SPARSE_IDLE_MS", 2_000, 0) * 1_000)
}

/// Host lists that may stand sent ahead before the submitting thread waits
/// for the card (`crate::host`, `late_most`): 256, or `LARP_LATE_MOST` (64 or
/// more). larp-amd pull request 832 makes it 512, its profile's frames holding
/// 219 to 264 lists in the air; whether a frame here reaches 256 is the count
/// "lists in the air" of the line "submissions sent ahead per frame".
pub(crate) fn late_most() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| env_number("LARP_LATE_MOST", 256, 64) as usize)
}
