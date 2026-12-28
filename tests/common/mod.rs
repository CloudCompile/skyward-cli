#![allow(dead_code)]

pub mod fake_skyward;
pub mod pages;

use std::sync::{Mutex, MutexGuard, OnceLock};

/// Tests that mutate process-wide environment variables take this lock so
/// they do not race each other while running in parallel.
pub fn env_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}
