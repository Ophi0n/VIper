thread_local! {
    static DESCRIPTOR_FEEDBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(super) fn with_descriptor_feedback<R>(f: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            DESCRIPTOR_FEEDBACK.set(self.0);
        }
    }
    let _restore = Restore(DESCRIPTOR_FEEDBACK.replace(true));
    f()
}

pub(super) fn descriptor_feedback() -> bool {
    DESCRIPTOR_FEEDBACK.get()
}

/// Root UAV of an instrumented compute shader, in [`super::ROOT_CBV_SPACE`].
pub const SLOT_DESCRIPTOR_FEEDBACK: u8 = 251;
/// Number of heap slot bits in the feedback bitmap.
pub const DESCRIPTOR_FEEDBACK_SLOTS: u32 = 1 << 20;
/// Zeroed bytes required at [`SLOT_DESCRIPTOR_FEEDBACK`]: the bitmap followed
/// by a dword that becomes nonzero if any access exceeds the bitmap.
pub const DESCRIPTOR_FEEDBACK_BYTES: u32 = DESCRIPTOR_FEEDBACK_SLOTS / 8 + 4;
