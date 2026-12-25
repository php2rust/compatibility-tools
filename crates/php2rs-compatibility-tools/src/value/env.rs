//! `getenv()`: the environment of the process, as Rust's `std::env` has it.
//! What PHP's `putenv()` would set is not here.
//!
//! Upstream: none

use std::env;

use crate::value::{PhpArray, PhpString, Value};

/// `getenv($name)`: `None` for `false`. A name ends at its first NUL byte,
/// as in PHP.
#[must_use]
pub fn getenv(name: &[u8]) -> Option<PhpString> {
    let name = name.split(|byte| *byte == 0).next()?;
    env::vars_os()
        .find(|(found, _)| found.as_encoded_bytes() == name)
        .map(|(_, value)| PhpString::from(value.as_encoded_bytes()))
}

/// `getenv()`: every variable whose name has no space, `.` or `[`; a name
/// that is a number becomes an int key.
#[must_use]
pub fn getenv_all() -> PhpArray {
    let mut all = PhpArray::new();
    for (name, value) in env::vars_os() {
        let name = name.as_encoded_bytes();
        if !name.iter().any(|byte| matches!(byte, b' ' | b'.' | b'[')) {
            let value = PhpString::from(value.as_encoded_bytes());
            all.insert(PhpString::from(name), Value::String(value));
        }
    }
    all
}
