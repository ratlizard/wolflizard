//! Which TextEdit record, if any, the guest has made active.
//!
//! A host with no physical keyboard (the Board app's keyboard drawer) needs to
//! know when the guest is waiting for typed text, so that it can show a
//! keyboard by itself. TEActivate and TEDeactivate are the calls a program
//! makes when a text field gains and loses the insertion point (Inside
//! Macintosh: Text, 1993, pp. 2-49 to 2-50), so the record most recently
//! activated, until it is deactivated or disposed of, is the active field.
//! Cythera's text entries make exactly these calls from their focus routine
//! (TWTextEntry::FocusRoutine, the workbench's doc/functions).
//!
//! The value is kept process-wide rather than in the machine because the
//! host reads it from outside the emulator's state, and one process runs one
//! guest.

use std::sync::atomic::{AtomicU32, Ordering};

/// One active-field slot. The process has one, `ACTIVE`, which the trap and
/// import handlers write and the host reads. The test makes its own, because
/// the library's other tests run TEActivate in parallel threads and would
/// change the shared one in the middle of its checks.
struct Focus(AtomicU32);

impl Focus {
    const fn new() -> Self {
        Self(AtomicU32::new(0))
    }

    fn activated(&self, handle: u32) {
        self.0.store(handle, Ordering::Relaxed);
    }

    fn deactivated(&self, handle: u32) {
        let _ = self
            .0
            .compare_exchange(handle, 0, Ordering::Relaxed, Ordering::Relaxed);
    }

    fn active(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }

    fn reset(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
}

static ACTIVE: Focus = Focus::new();

/// TEActivate on HANDLE.
pub fn activated(handle: u32) {
    ACTIVE.activated(handle);
}

/// TEDeactivate or TEDispose on HANDLE: the field is no longer active if it
/// was the active one.
pub fn deactivated(handle: u32) {
    ACTIVE.deactivated(handle);
}

/// The active TextEdit record's handle, or 0 when no text field is active.
pub fn active() -> u32 {
    ACTIVE.active()
}

/// Forgets the active field, as when a new guest is loaded.
pub fn reset() {
    ACTIVE.reset();
}

#[cfg(test)]
mod tests {
    use super::Focus;

    #[test]
    fn a_field_is_active_from_activate_until_deactivate_or_dispose() {
        let focus = Focus::new();
        assert_eq!(focus.active(), 0);
        focus.activated(0x1000);
        assert_eq!(focus.active(), 0x1000);
        // Another record deactivated leaves the active one alone.
        focus.deactivated(0x2000);
        assert_eq!(focus.active(), 0x1000);
        focus.deactivated(0x1000);
        assert_eq!(focus.active(), 0);
        focus.activated(0x3000);
        focus.reset();
        assert_eq!(focus.active(), 0);
    }
}
