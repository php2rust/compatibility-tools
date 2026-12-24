//! The `pcre.*` ini settings (`ini_set()`, `ini_get()`) and
//! `preg_last_error()`, per thread as PHP keeps them per request.
//!
//! Upstream: none

use std::cell::Cell;

/// `PREG_NO_ERROR`.
pub const PREG_NO_ERROR: i64 = 0;
/// `PREG_INTERNAL_ERROR`.
pub const PREG_INTERNAL_ERROR: i64 = 1;
/// `PREG_BACKTRACK_LIMIT_ERROR`.
pub const PREG_BACKTRACK_LIMIT_ERROR: i64 = 2;
/// `PREG_RECURSION_LIMIT_ERROR`.
pub const PREG_RECURSION_LIMIT_ERROR: i64 = 3;
/// `PREG_BAD_UTF8_ERROR`.
pub const PREG_BAD_UTF8_ERROR: i64 = 4;
/// `PREG_BAD_UTF8_OFFSET_ERROR`.
pub const PREG_BAD_UTF8_OFFSET_ERROR: i64 = 5;
/// `PREG_JIT_STACKLIMIT_ERROR`.
pub const PREG_JIT_STACKLIMIT_ERROR: i64 = 6;

/// `pcre.backtrack_limit`'s default.
pub const DEFAULT_BACKTRACK_LIMIT: u64 = 1_000_000;

thread_local! {
    static BACKTRACK_LIMIT: Cell<u64> = const { Cell::new(DEFAULT_BACKTRACK_LIMIT) };
    static JIT: Cell<bool> = const { Cell::new(true) };
    static LAST_ERROR: Cell<i64> = const { Cell::new(PREG_NO_ERROR) };
}

/// The current `pcre.backtrack_limit`.
pub fn backtrack_limit() -> u64 {
    BACKTRACK_LIMIT.get()
}

/// The current `pcre.jit`.
pub fn jit() -> bool {
    JIT.get()
}

/// `ini_get($name)` for `pcre.backtrack_limit` and `pcre.jit`; `None` for
/// any other name (this crate keeps no other setting).
pub fn ini_get(name: &str) -> Option<String> {
    match name {
        "pcre.backtrack_limit" => Some(backtrack_limit().to_string()),
        "pcre.jit" => Some(if jit() { "1" } else { "0" }.to_owned()),
        _ => None,
    }
}

/// `ini_set($name, $value)` for `pcre.backtrack_limit` and `pcre.jit`:
/// the old value, or `None` (PHP's `false`) for another name or a value
/// this port does not read (anything but decimal digits for the limit,
/// `0`/`1`/`""` for `pcre.jit`).
///
/// `pcre.jit` applies to the patterns compiled after it is set. Under a
/// `pcre.backtrack_limit` below the default every search fails: with PHP's
/// error where PHP is known to exhaust the limit, and otherwise with a
/// [`MatchError`](crate::regex::MatchError) saying the limit is not supported.
pub fn ini_set(name: &str, value: &str) -> Option<String> {
    let old = ini_get(name)?;
    match name {
        "pcre.backtrack_limit" => {
            if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            BACKTRACK_LIMIT.set(value.parse().ok()?);
        }
        _ => JIT.set(match value {
            "1" => true,
            "0" | "" => false,
            _ => return None,
        }),
    }
    Some(old)
}

/// `preg_last_error()`: the error of the last `preg_*` call on this thread.
pub fn preg_last_error() -> i64 {
    LAST_ERROR.get()
}

/// `preg_last_error_msg()`.
pub fn preg_last_error_msg() -> &'static str {
    error_msg(preg_last_error())
}

/// The message PHP gives for an error code.
pub(crate) const fn error_msg(code: i64) -> &'static str {
    match code {
        PREG_NO_ERROR => "No error",
        PREG_INTERNAL_ERROR => "Internal error",
        PREG_BACKTRACK_LIMIT_ERROR => "Backtrack limit exhausted",
        PREG_RECURSION_LIMIT_ERROR => "Recursion limit exhausted",
        PREG_BAD_UTF8_ERROR => "Malformed UTF-8 characters, possibly incorrectly encoded",
        PREG_BAD_UTF8_OFFSET_ERROR => {
            "The offset did not correspond to the beginning of a valid UTF-8 code point"
        }
        PREG_JIT_STACKLIMIT_ERROR => "JIT stack limit exhausted",
        _ => "Unknown error",
    }
}

pub(crate) fn set_last_error(code: i64) {
    LAST_ERROR.set(code);
}
