//! Locks for state that the tests of one process share: PHP's statics and
//! registries ported as process-wide state (`Type::addType()`,
//! `BinaryFileResponse::$trustXSendfileTypeHeader`, a global clock), and
//! the current directory. PHPUnit runs tests one after another; `cargo
//! test` runs them on threads, so a test that changes or relies on such
//! state holds the lock for that state.
//!
//! The locks are not reentrant: a test takes each one once. A test that
//! panics while holding a lock does not block the others (the lock's
//! poison is cleared, as the state is `()`).
//!
//! Upstream: none

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::{env, io};

fn lock_clearing_poison<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    loop {
        match mutex.lock() {
            Ok(guard) => return guard,
            // The panicking holder's guard is dropped with the error; the
            // map and the named locks have no state a panic could break.
            Err(_) => mutex.clear_poison(),
        }
    }
}

static LOCKS: Mutex<BTreeMap<String, &'static Mutex<()>>> = Mutex::new(BTreeMap::new());

/// A held [`global_lock`]; dropping it releases the lock.
#[must_use = "the lock is released when the guard is dropped"]
#[derive(Debug)]
pub struct GlobalLock {
    _guard: MutexGuard<'static, ()>,
}

/// Waits for and takes the process-wide lock called `name`. Every test
/// (in any module or file of the test binary) that uses the same name
/// runs its locked part one at a time.
///
/// ```
/// use php2rs_compatibility_tools::test_support::global_lock;
/// let _types = global_lock("doctrine/dbal Type registry");
/// // register a test type, run the assertions
/// ```
pub fn global_lock(name: &str) -> GlobalLock {
    let mutex: &'static Mutex<()> = {
        let mut locks = lock_clearing_poison(&LOCKS);
        if let Some(mutex) = locks.get(name) {
            mutex
        } else {
            let mutex = Box::leak(Box::new(Mutex::new(())));
            locks.insert(name.to_owned(), mutex);
            mutex
        }
    };
    GlobalLock {
        _guard: lock_clearing_poison(mutex),
    }
}

/// The name of the lock that [`CurrentDir`] holds.
pub const CURRENT_DIR_LOCK: &str = "php2rust-test-support: current directory";

/// The process's current directory, held by a test: `chdir()` into a
/// directory, and back to the previous one when the guard is dropped.
///
/// A test that only reads relative paths can hold it unchanged with
/// [`CurrentDir::hold`].
#[must_use = "the previous directory is restored when the guard is dropped"]
#[derive(Debug)]
pub struct CurrentDir {
    previous: PathBuf,
    _lock: GlobalLock,
}

impl CurrentDir {
    /// Waits for the other tests that hold the current directory, then
    /// `chdir($dir)`.
    pub fn enter(dir: impl AsRef<Path>) -> io::Result<Self> {
        let lock = global_lock(CURRENT_DIR_LOCK);
        let previous = env::current_dir()?;
        env::set_current_dir(dir)?;
        Ok(Self {
            previous,
            _lock: lock,
        })
    }

    /// Waits for the other tests that hold the current directory, and
    /// keeps it as it is.
    pub fn hold() -> io::Result<Self> {
        let lock = global_lock(CURRENT_DIR_LOCK);
        Ok(Self {
            previous: env::current_dir()?,
            _lock: lock,
        })
    }

    /// The directory that is restored on drop.
    pub fn previous(&self) -> &Path {
        &self.previous
    }
}

impl Drop for CurrentDir {
    fn drop(&mut self) {
        // Nothing to report to: a directory removed meanwhile stays the
        // current one, and the next `enter` moves away from it.
        let _ = env::set_current_dir(&self.previous);
    }
}
