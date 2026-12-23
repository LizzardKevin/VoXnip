//! A chat editor may take a moment to reclaim focus after the toolbar click.
//! Count actions (never their contents) separately from plain pointer movement.
//! A single paste worker owns this watch from discovery until delivery/cancel.
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize};

static THREAD: AtomicU32 = AtomicU32::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static ACTIONS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn thread(id: u32) {
    THREAD.store(id, Ordering::Release);
    watching(false);
}

pub(super) fn watching(active: bool) {
    ACTIONS.fetch_add(1, Ordering::Release);
    ACTIVE.store(active, Ordering::Release);
}

pub(super) fn action() {
    if ACTIVE.load(Ordering::Relaxed) {
        ACTIONS.fetch_add(1, Ordering::Release);
    }
}

pub(crate) fn actions() -> Option<usize> {
    ACTIVE
        .load(Ordering::Acquire)
        .then(|| ACTIONS.load(Ordering::Acquire))
}

pub(crate) struct Watch(u32);

impl Watch {
    pub fn start() -> Option<Self> {
        let thread = THREAD.load(Ordering::Acquire);
        (thread != 0 && unsafe { PostThreadMessageW(thread, WATCH, 1, 0) } != 0)
            .then(|| Self(thread))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if THREAD.load(Ordering::Acquire) == self.0 {
            unsafe {
                PostThreadMessageW(self.0, WATCH, 0, 0);
            }
        }
    }
}
