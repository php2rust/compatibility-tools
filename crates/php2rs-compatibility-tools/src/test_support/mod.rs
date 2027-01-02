//! Test helpers shared by the php2rust ports, so each repository does not
//! copy them into its `tests/common` or `tests/support`:
//!
//! - [`vectors`](mod@vectors): loading the JSON files that `oracle/recorders` and
//!   `scripts/record.sh` write into `tests/data`, and walking their data
//!   provider rows.
//! - [`assert`](mod@assert): PHPUnit's `assertSame` and `assertEquals` with PHPUnit's
//!   failure messages, and [`assert::check_rows`] for data providers.
//! - [`exception`]: PHPUnit's `expectException` and
//!   `expectExceptionMessage` for `Result`s.
//! - [`lock`]: named process-wide locks and a current-directory guard, for
//!   tests that share global state in one test process.
//!
//! The crate depends on no other compatibility-tools crate (only on
//! `serde_json`), so a repository can add it as a git dev-dependency without
//! the PHP value types.
//!
//! Upstream: none (PHPUnit 11's documented assertion rules)

pub mod assert;
pub mod exception;
pub mod lock;
pub mod vectors;

pub use assert::{
    assert_equals_by, assert_not_same, assert_same, assert_same_bytes,
    assert_string_contains_string, check_rows,
};
pub use exception::{
    Throwable, Thrown, assert_thrown_same, expect_exception, expect_exception_class,
    expect_exception_message,
};
pub use lock::{CurrentDir, GlobalLock, global_lock};
pub use serde_json::Value as Json;

pub use crate::{data_path, vectors};

/// The path of a file in the calling crate's `tests/data` directory, where
/// `scripts/record.sh` writes the recorded vectors.
///
/// ```
/// let path = php2rs_compatibility_tools::test_support::data_path!("php.json");
/// assert!(path.ends_with("/tests/data/php.json"));
/// ```
#[macro_export]
macro_rules! data_path {
    ($file:literal) => {
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/", $file)
    };
}

/// Loads (once per process) a JSON file from the calling crate's
/// `tests/data` directory: `vectors!("php.json")` is
/// `vectors::load(data_path!("php.json"))`.
#[macro_export]
macro_rules! vectors {
    ($file:literal) => {
        $crate::test_support::vectors::load($crate::data_path!($file))
    };
}
