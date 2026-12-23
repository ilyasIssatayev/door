//! Keeps only one HTTPS request running at a time, so simultaneous requests
//! never add up to more RAM than one connection needs.
//!
//! The door check (`backend.rs`) always takes the lock, waiting if necessary:
//! the intercom rings for only ~20 s, so it must never queue behind a
//! background request's timeout. The heartbeat and table logger only try to
//! take it, and check `Busy` first, so they step aside for a door check in
//! progress and queue their own work for the next attempt.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};

static BUSY: AtomicBool = AtomicBool::new(false);
static HTTP_LOCK: Mutex<()> = Mutex::new(());

/// Pauses background HTTPS senders until dropped. Hold it while a call is being handled.
pub struct Busy;

impl Busy {
    pub fn start() -> Self {
        BUSY.store(true, Ordering::Relaxed);
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Relaxed);
    }
}

pub fn is_busy() -> bool {
    BUSY.load(Ordering::Relaxed)
}

/// Blocks until the lock is free. For the door check, which always goes first.
pub fn lock() -> MutexGuard<'static, ()> {
    HTTP_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Takes the lock only if it's free. For background senders, which skip their
/// turn rather than wait.
pub fn try_lock() -> Option<MutexGuard<'static, ()>> {
    match HTTP_LOCK.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
    }
}
