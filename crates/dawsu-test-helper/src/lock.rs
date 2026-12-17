//! `test-helper\app.lock` (plan 3.3): one app instance owns the channel. A second instance
//! gets [`LockOutcome::InUse`], shows "Helper is open in another window" and turns its
//! channel off. The lock is an OS file lock, so it ends with the process even on a crash.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

/// Holds the lock until dropped.
#[derive(Debug)]
pub struct AppLock {
    _file: File,
}

/// The result of [`AppLock::acquire`].
#[derive(Debug)]
pub enum LockOutcome {
    Held(AppLock),
    /// Another instance holds the lock.
    InUse,
}

impl AppLock {
    /// Takes the exclusive lock on `path` (created if missing, never truncated).
    pub fn acquire(path: &Path) -> std::io::Result<LockOutcome> {
        #[cfg(feature = "test-build-marker")]
        crate::marker::keep();
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(LockOutcome::Held(AppLock { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(LockOutcome::InUse),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    #[test]
    fn a_second_app_lock_holder_is_refused_until_the_first_lets_go() {
        let scratch = Scratch::new("helper-lock");
        let path = scratch.path("app.lock");
        let first = AppLock::acquire(&path).unwrap();
        assert!(matches!(first, LockOutcome::Held(_)));
        assert!(matches!(AppLock::acquire(&path).unwrap(), LockOutcome::InUse));
        drop(first);
        assert!(matches!(AppLock::acquire(&path).unwrap(), LockOutcome::Held(_)));
    }
}
