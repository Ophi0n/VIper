use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::{ALIGN, lock};

const START_FRAME: u64 = 120;
const PLAN_INTERVAL: u64 = 15;
const RETRY_INTERVAL: u64 = 90;
const MAX_BACKOFF: u8 = 4;
const ATTEMPTS: u8 = 8;
const HOST_RESERVE: u64 = 512 << 20;

pub(super) fn room_in_memory(bytes: u64) -> bool {
    crate::host::available_host_memory().is_none_or(|(physical, commit)| {
        // The writer can hold a CPU copy at the same time as the readback.
        physical >= bytes && commit >= HOST_RESERVE.saturating_add(bytes.saturating_mul(2))
    })
}

pub(super) fn room_on_disk(path: &Path, bytes: u64) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let Some(dir) = path.ancestors().find(|dir| dir.is_dir()) else { return true };
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    let null = std::ptr::null_mut();
    // SAFETY: a NUL-terminated directory path and a valid output.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, null, null) };
    ok == 0 || free >= HOST_RESERVE.saturating_add(bytes)
}

#[derive(Default)]
struct Target {
    next_frame: u64,
    attempts: u8,
    written: bool,
}

pub(super) struct Schedule {
    targets: Vec<Target>,
    next_frame: u64,
    remaining: u64,
    busy: bool,
    started: Option<Instant>,
}

impl Schedule {
    pub(super) fn new(targets: usize, bytes: u64) -> Self {
        Self {
            targets: (0..targets).map(|_| Target::default()).collect(),
            next_frame: START_FRAME,
            remaining: bytes,
            busy: false,
            started: None,
        }
    }

    fn begin(&mut self, index: usize, frame: u64, room: impl FnOnce() -> bool) -> bool {
        let target = &mut self.targets[index];
        if self.busy
            || frame < self.next_frame
            || self.remaining < ALIGN
            || target.written
            || target.attempts >= ATTEMPTS
            || frame < target.next_frame
        {
            return false;
        }
        self.next_frame = frame.saturating_add(PLAN_INTERVAL);
        if !room() {
            return false;
        }
        self.busy = true;
        // Spread retries across scenes rather than using the quota on the same bind.
        target.next_frame = frame.saturating_add(RETRY_INTERVAL << target.attempts.min(MAX_BACKOFF));
        target.attempts += 1;
        true
    }

    fn reserve(&mut self, bytes: u64) -> bool {
        let Some(remaining) = self.remaining.checked_sub(bytes) else { return false };
        self.remaining = remaining;
        true
    }

    fn release(&mut self, target: usize, written: bool, refund: u64) -> bool {
        self.busy = false;
        self.remaining += refund;
        self.targets[target].written = written;
        self.remaining < ALIGN || self.targets.iter().all(|t| t.written || t.attempts >= ATTEMPTS)
    }
}

static ENDED: AtomicBool = AtomicBool::new(false);

pub(super) fn ended() -> bool {
    ENDED.load(Relaxed)
}

/// A preflight, its readback, and its write share one slot. Bytes are returned only
/// if no copies have been recorded. Abandoned lists may still own their readbacks.
pub(super) struct Attempt {
    schedule: &'static Mutex<Schedule>,
    target: usize,
    reserved: u64,
    recorded: bool,
    written: bool,
}

impl Attempt {
    pub(super) fn begin(schedule: &'static Mutex<Schedule>, target: usize, frame: u64) -> Option<Self> {
        static LIMIT: std::sync::OnceLock<Duration> = std::sync::OnceLock::new();
        let duration = LIMIT.get_or_init(|| Duration::from_secs(super::super::var("LARP_RECORD_SESSION_SECS", 0u64)));
        let mut state = schedule.try_lock().ok()?;
        if !state.busy && !duration.is_zero() && state.started.is_some_and(|t| t.elapsed() >= *duration) {
            ENDED.store(true, Relaxed);
            return None;
        }
        if !state.begin(target, frame, || room_in_memory(0)) {
            return None;
        }
        state.started.get_or_insert_with(Instant::now);
        Some(Self { schedule, target, reserved: 0, recorded: false, written: false })
    }

    pub(super) fn defer(&self) {
        let mut state = lock(self.schedule);
        let next = state.next_frame;
        let target = &mut state.targets[self.target];
        target.attempts = target.attempts.saturating_sub(1);
        target.next_frame = next;
    }

    pub(super) fn reserve(&mut self, bytes: u64) -> bool {
        if !lock(self.schedule).reserve(bytes) {
            return false;
        }
        self.reserved = bytes;
        true
    }

    pub(super) fn recorded(&mut self) {
        self.recorded = true;
    }

    pub(super) fn written(&mut self) {
        self.written = true;
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        let refund = if self.recorded { 0 } else { self.reserved };
        let ended = lock(self.schedule).release(self.target, self.written, refund);
        if ended {
            ENDED.store(true, Relaxed);
            tracing::info!("shader capture: gameplay targets or session byte budget exhausted");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gameplay_caps_attempts_and_spaces_refusals() {
        let mut schedule = Schedule::new(2, 4096);
        assert!(!schedule.begin(0, START_FRAME - 1, || true));
        assert!(!schedule.begin(0, START_FRAME, || false));
        assert_eq!(schedule.targets[0].attempts, 0);
        let first = START_FRAME + PLAN_INTERVAL;
        assert!(schedule.begin(0, first, || true));
        assert!(!schedule.begin(1, first + RETRY_INTERVAL, || true));
        assert!(!schedule.release(0, false, 0));
        assert!(!schedule.begin(1, first + PLAN_INTERVAL - 1, || true));
        assert!(schedule.begin(1, first + PLAN_INTERVAL, || true));
        assert!(!schedule.release(1, true, 0));
        let mut frame = first;
        for retry in 0..ATTEMPTS - 1 {
            frame += RETRY_INTERVAL << retry.min(MAX_BACKOFF);
            assert!(!schedule.begin(0, frame - 1, || true));
            assert!(schedule.begin(0, frame, || true));
            assert_eq!(schedule.release(0, false, 0), retry + 2 == ATTEMPTS);
        }
        assert!(!schedule.begin(0, u64::MAX, || true));
    }

    #[test]
    fn gameplay_counts_abandoned_copies_and_refunds_unrecorded_bytes() {
        let mut schedule = Schedule::new(2, 2 * ALIGN);
        assert!(schedule.begin(0, START_FRAME, || true));
        assert!(schedule.reserve(2 * ALIGN));
        assert!(!schedule.reserve(1));
        assert!(!schedule.release(0, false, 2 * ALIGN));
        assert!(schedule.begin(1, START_FRAME + PLAN_INTERVAL, || true));
        assert!(schedule.reserve(2 * ALIGN));
        assert!(schedule.release(1, false, 0));
        assert!(!schedule.begin(0, u64::MAX, || true));
    }
}
