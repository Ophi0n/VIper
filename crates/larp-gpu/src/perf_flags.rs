//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Every optimization defaults to ON; set `<FLAG>=0` or `<FLAG>=off` to
//! disable it for A/B testing without rebuilding.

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

/// The fed graphics heap is written by the CPU straight into the card's
/// memory, through a `D3D12_HEAP_TYPE_GPU_UPLOAD` heap the CPU maps
/// (`LARP_FED_GPU_UPLOAD=0` turns it off). Off where the device has no such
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
    env_bool(&ON, "LARP_FED_GPU_UPLOAD", "the fed graphics heap written by the CPU in the card's memory")
}
