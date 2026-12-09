//! `LARP_TRACE_DRYRUN=1`: what a level-C trace of the title's calls would
//! hold (`docs/viper/lab/capture-niveau-c.md`), counted without writing
//! anything. Each entry point the title calls counts one event and the
//! bytes its record would take: a header, then its arguments at their raw
//! size and what they point to (an upper bound: the format's integers are
//! shorter). The write-watch journal adds the title memory found written,
//! by 64 KiB page and by 4 KiB piece. `LARP_TRACE_DRYRUN=hash` also hashes
//! each piece found written, to count the bytes a store deduplicated by
//! content would add (it reads them, and slows the frame).
//!
//! Only sums are logged, per frame over a few seconds: never an address,
//! a value or a byte of the title's. Off, an entry point pays one relaxed
//! load.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// What a trace event records.
#[derive(Clone, Copy)]
#[repr(usize)]
pub enum TraceKind {
    /// A call recording into a command list.
    List,
    /// A submission of lists.
    Submit,
    /// A queue's signal or wait, a fence read or waited for on the CPU.
    Sync,
    /// The making, mapping or release of an object.
    Object,
    /// A descriptor written or copied into title memory.
    Descriptor,
    /// A reservation, a mapping or an unmapping of title memory.
    Memory,
    /// A detour in the title's code.
    Hook,
    Present,
}

const KINDS: usize = 8;
const NAMES: [&str; KINDS] = [
    "list calls",
    "submissions",
    "fences",
    "objects",
    "descriptors",
    "memory maps",
    "hooks",
    "presents",
];

/// A record's length, tag, sequence number and thread.
const HEADER: usize = 8;
/// The object a call is made on.
const HANDLE: usize = 8;
/// A descriptor as the title's memory holds it.
const DESCRIPTOR: usize = 32;
const PIECE: usize = 4096;
const PAGE: usize = 64 << 10;
/// Distinct pieces remembered for the deduplicated count, at most.
const SEEN_MOST: usize = 1 << 22;

/// 0 not read yet, 1 off, 2 on, 3 on and hashing.
static STATE: AtomicU8 = AtomicU8::new(0);

/// This frame's events and bytes per kind.
static FRAME: [[AtomicU64; 2]; KINDS] = [const { [const { AtomicU64::new(0) }; 2] }; KINDS];

/// This frame's title memory: 64 KiB pages and 4 KiB pieces found written,
/// bytes new to the deduplicated store, bytes the layer wrote into title
/// memory, fence reads that learnt nothing new.
static MEMORY: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
const PAGES: usize = 0;
const PIECES: usize = 1;
const NEW: usize = 2;
const LAYER: usize = 3;
const POLLS: usize = 4;

#[inline]
pub fn on() -> bool {
    match STATE.load(Relaxed) {
        1 => false,
        0 => read_switch(),
        _ => true,
    }
}

#[cold]
fn read_switch() -> bool {
    let value = std::env::var("LARP_TRACE_DRYRUN").unwrap_or_default();
    let state = match value.as_str() {
        "1" | "on" => 2,
        "hash" => 3,
        _ => 1,
    };
    STATE.store(state, Relaxed);
    if state > 1 {
        tracing::info!(
            hashing = state == 3,
            "trace dry run (LARP_TRACE_DRYRUN): counting what a level-C trace would hold"
        );
    }
    state > 1
}

fn hashing() -> bool {
    STATE.load(Relaxed) == 3
}

/// One event of `kind` whose arguments take `args` bytes.
#[inline]
pub fn count(kind: TraceKind, args: usize) {
    if !on() {
        return;
    }
    FRAME[kind as usize][0].fetch_add(1, Relaxed);
    FRAME[kind as usize][1].fetch_add((HEADER + args) as u64, Relaxed);
}

/// A list method whose arguments besides the list take `args` bytes.
#[inline]
pub(crate) fn list(args: usize) {
    count(TraceKind::List, HANDLE + args);
}

/// A call on an object, `args` bytes of arguments besides it.
#[inline]
pub(crate) fn object(args: usize) {
    count(TraceKind::Object, HANDLE + args);
}

/// A descriptor written into title memory, recorded as the memory write.
#[inline]
pub(crate) fn descriptor() {
    count(TraceKind::Descriptor, 8 + DESCRIPTOR);
}

/// Descriptors copied by the title, `args` bytes of arguments.
#[inline]
pub(crate) fn descriptor_copy(args: usize) {
    count(TraceKind::Descriptor, args);
}

/// A submission of `lists` lists.
#[inline]
pub(crate) fn submit(lists: u32) {
    count(TraceKind::Submit, HANDLE + 4 + lists as usize * HANDLE);
}

/// A queue's signal or wait, or a wait on the CPU: the queue or fence and
/// `args` bytes more.
#[inline]
pub(crate) fn sync(args: usize) {
    count(TraceKind::Sync, HANDLE + args);
}

/// The title read `value` from `fence`: a trace keeps a read that learnt
/// something, and merges polls that did not.
#[inline]
pub(crate) fn fence_read(fence: usize, value: u64) {
    if !on() {
        return;
    }
    static LAST: Mutex<Option<HashMap<usize, u64>>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.get_or_insert_with(HashMap::new).insert(fence, value) == Some(value) {
        MEMORY[POLLS].fetch_add(1, Relaxed);
        return;
    }
    count(TraceKind::Sync, HANDLE + 8);
}

/// Enhanced barriers: `count` groups of 16 bytes, each of global, texture
/// or buffer barriers (16, 64 and 40 bytes on PC).
#[inline]
pub(crate) fn barrier_groups(count: u32, groups: *const u8) {
    if !on() {
        return;
    }
    const SIZES: [usize; 3] = [16, 64, 40];
    let mut bytes = 4;
    for i in 0..count as usize {
        // SAFETY: the title passes `count` groups of 16 bytes: type, count, pointer.
        let (kind, n) = unsafe {
            (
                groups.add(16 * i).cast::<u32>().read_unaligned(),
                groups.add(16 * i + 4).cast::<u32>().read_unaligned(),
            )
        };
        bytes += 16 + n as usize * SIZES.get(kind as usize).copied().unwrap_or(64);
    }
    list(bytes);
}

/// The write-watch journal found these 4 KiB pieces written (their
/// addresses, in order).
pub(crate) fn found(pieces: &[usize]) {
    if !on() || pieces.is_empty() {
        return;
    }
    let mut pages = 0;
    let mut last = usize::MAX;
    for &at in pieces {
        pages += u64::from(at / PAGE != last);
        last = at / PAGE;
    }
    MEMORY[PAGES].fetch_add(pages, Relaxed);
    MEMORY[PIECES].fetch_add(pieces.len() as u64, Relaxed);
    if hashing() {
        deduplicate(pieces.iter().copied());
    }
}

/// The guards found these 64 KiB blocks of view memory written (their
/// page numbers).
pub(crate) fn found_blocks(blocks: &[usize]) {
    if !on() || blocks.is_empty() {
        return;
    }
    MEMORY[PAGES].fetch_add(blocks.len() as u64, Relaxed);
    MEMORY[PIECES].fetch_add((blocks.len() * PAGE / PIECE) as u64, Relaxed);
    if hashing() {
        deduplicate(
            blocks
                .iter()
                .flat_map(|&b| (0..PAGE / PIECE).map(move |i| b * PAGE + i * PIECE)),
        );
    }
}

/// The layer wrote `len` bytes into title memory (what shaders wrote):
/// the journal may find them too, though a trace has no need of them.
#[inline]
pub(crate) fn layer_wrote(len: usize) {
    if on() {
        MEMORY[LAYER].fetch_add(len as u64, Relaxed);
    }
}

/// Counts the bytes of the pieces at `pieces` not seen before, read
/// through the kernel so that a piece taken away meanwhile fails instead of
/// faulting.
fn deduplicate(pieces: impl Iterator<Item = usize>) {
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    static SEEN: Mutex<Option<HashSet<u64>>> = Mutex::new(None);
    let mut buffer = vec![0u8; PIECE];
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_with(HashSet::new);
    for at in pieces {
        let mut read = 0;
        // SAFETY: a buffer of `PIECE` bytes; the kernel checks the source.
        let ok = unsafe {
            ReadProcessMemory(
                GetCurrentProcess(),
                at as *const _,
                buffer.as_mut_ptr().cast(),
                PIECE,
                &mut read,
            )
        };
        if ok == 0 || read != PIECE {
            continue;
        }
        let hash = blake3::hash(&buffer);
        let key = u64::from_le_bytes(hash.as_bytes()[..8].try_into().expect("eight bytes"));
        if seen.len() < SEEN_MOST && seen.insert(key) {
            MEMORY[NEW].fetch_add(PIECE as u64, Relaxed);
        }
    }
}

/// Sums over the frames since the last line, and since the start.
struct Window {
    since: Option<Instant>,
    frames: u64,
    sums: [[u64; 2]; KINDS],
    memory: [u64; 5],
    largest: u64,
    all_frames: u64,
    all_bytes: u64,
}

static WINDOW: Mutex<Window> = Mutex::new(Window::empty());

impl Window {
    const fn empty() -> Self {
        Self {
            since: None,
            frames: 0,
            sums: [[0; 2]; KINDS],
            memory: [0; 5],
            largest: 0,
            all_frames: 0,
            all_bytes: 0,
        }
    }
}

/// What the frame's title memory adds to a trace: the pieces new to the
/// store when hashing, all the pieces otherwise.
fn memory_bytes(memory: &[u64; 5]) -> u64 {
    if hashing() {
        memory[NEW]
    } else {
        memory[PIECES] * PIECE as u64
    }
}

const LINE_EVERY: Duration = Duration::from_secs(5);

/// The title presents: the frame ends.
pub(crate) fn present() {
    if !on() {
        return;
    }
    count(TraceKind::Present, HANDLE + 4 + 72);
    let mut w = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    let mut bytes = 0;
    for (sum, now) in w.sums.iter_mut().zip(&FRAME) {
        let taken = now.each_ref().map(|c| c.swap(0, Relaxed));
        bytes += taken[1];
        sum[0] += taken[0];
        sum[1] += taken[1];
    }
    let memory = MEMORY.each_ref().map(|c| c.swap(0, Relaxed));
    for (sum, now) in w.memory.iter_mut().zip(memory) {
        *sum += now;
    }
    bytes += memory_bytes(&memory);
    w.largest = w.largest.max(bytes);
    w.frames += 1;
    w.all_frames += 1;
    w.all_bytes += bytes;
    let since = *w.since.get_or_insert_with(Instant::now);
    if since.elapsed() >= LINE_EVERY {
        line(&w);
        *w = Window {
            since: Some(Instant::now()),
            all_frames: w.all_frames,
            all_bytes: w.all_bytes,
            ..Window::empty()
        };
    }
}

fn line(w: &Window) {
    let frames = w.frames.max(1) as f64;
    let kinds: Vec<String> = NAMES
        .iter()
        .zip(&w.sums)
        .map(|(name, s)| {
            format!(
                "{name} {:.1} ({:.1} KB)",
                s[0] as f64 / frames,
                s[1] as f64 / 1e3 / frames
            )
        })
        .collect();
    let per_frame = |i: usize| w.memory[i] as f64 / frames;
    let dedup = if hashing() {
        format!(
            ", {:.2} MB of them new to a store deduplicated by content",
            per_frame(NEW) / 1e6
        )
    } else {
        String::new()
    };
    let events: u64 = w.sums.iter().map(|s| s[1]).sum();
    let memory = memory_bytes(&w.memory) as f64 / frames;
    tracing::info!(
        "trace dry run (LARP_TRACE_DRYRUN) per frame over {frames:.0} frames: {}; title memory found written {:.1} pages \
         of 64 KiB, {:.1} pieces of 4 KiB ({:.2} MB){dedup}; written by the layer into title memory {:.2} MB; fence \
         reads merged {:.1}; a trace would take {:.3} MB a frame ({:.3} MB of events), the largest frame {:.3} MB; since \
         the start {:.1} MB over {} frames",
        kinds.join(", "),
        per_frame(PAGES),
        per_frame(PIECES),
        per_frame(PIECES) * PIECE as f64 / 1e6,
        per_frame(LAYER) / 1e6,
        per_frame(POLLS),
        (events as f64 / frames + memory) / 1e6,
        events as f64 / frames / 1e6,
        w.largest as f64 / 1e6,
        w.all_bytes as f64 / 1e6,
        w.all_frames,
    );
}
