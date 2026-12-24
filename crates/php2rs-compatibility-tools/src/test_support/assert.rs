//! PHPUnit assertions with PHPUnit's failure messages, and a runner for
//! data provider rows that reports every failing row.
//!
//! `assertSame` is `===`: for Rust values that is `PartialEq` on the port's
//! own types. `assertEquals` depends on PHP's value model, so
//! [`assert_equals_by`] takes the comparison, e.g.
//! `crate::value::vectors::phpunit_equals`.
//!
//! Upstream: none (PHPUnit 11: `Assert::assertSame`, `Assert::assertEquals`,
//! `Assert::assertStringContainsString`)

use std::fmt;

/// `assertSame($expected, $actual)`.
///
/// # Panics
///
/// When the values differ.
#[track_caller]
pub fn assert_same<T: PartialEq + fmt::Debug + ?Sized>(expected: &T, actual: &T) {
    assert!(
        expected == actual,
        "Failed asserting that {actual:?} is identical to {expected:?}."
    );
}

/// `assertNotSame($expected, $actual)`.
///
/// # Panics
///
/// When the values are the same.
#[track_caller]
pub fn assert_not_same<T: PartialEq + fmt::Debug + ?Sized>(expected: &T, actual: &T) {
    assert!(
        expected != actual,
        "Failed asserting that {actual:?} is not identical to {expected:?}."
    );
}

/// `assertSame()` for PHP strings (bytes, not UTF-8): the failure message
/// shows both as text, with invalid UTF-8 escaped.
///
/// # Panics
///
/// When the bytes differ.
#[track_caller]
pub fn assert_same_bytes(expected: &[u8], actual: &[u8]) {
    assert!(
        expected == actual,
        "Failed asserting that two strings are identical.\n--- Expected\n+++ Actual\n-'{}'\n+'{}'",
        expected.escape_ascii(),
        actual.escape_ascii(),
    );
}

/// `assertEquals($expected, $actual)` with the comparison given, e.g.
/// `crate::value::vectors::phpunit_equals`.
///
/// # Panics
///
/// When `equals(expected, actual)` is false.
#[track_caller]
pub fn assert_equals_by<T: fmt::Debug + ?Sized>(
    expected: &T,
    actual: &T,
    equals: impl FnOnce(&T, &T) -> bool,
) {
    assert!(
        equals(expected, actual),
        "Failed asserting that two values are equal.\n--- Expected\n+++ Actual\n-{expected:?}\n+{actual:?}"
    );
}

/// `assertStringContainsString($needle, $haystack)`.
///
/// # Panics
///
/// When `haystack` does not contain `needle`.
#[track_caller]
pub fn assert_string_contains_string(needle: &str, haystack: &str) {
    assert!(
        haystack.contains(needle),
        "Failed asserting that '{haystack}' contains \"{needle}\"."
    );
}

/// Runs `check` on every row of a data provider, as PHPUnit runs a test
/// once per data set, and fails once at the end with every failing row's
/// name and error, instead of stopping at the first.
///
/// # Panics
///
/// When a row fails, or when there are no rows (PHPUnit reports an empty
/// data provider as an error).
#[track_caller]
pub fn check_rows<R, N, E>(
    rows: impl IntoIterator<Item = R>,
    name: impl Fn(&R) -> N,
    mut check: impl FnMut(R) -> Result<(), E>,
) where
    N: fmt::Display,
    E: fmt::Display,
{
    let mut count = 0usize;
    let mut failures = Vec::new();
    for row in rows {
        count += 1;
        let label = name(&row).to_string();
        if let Err(error) = check(row) {
            failures.push(format!("with data set {label}: {error}"));
        }
    }
    assert!(count > 0, "The data provider has no rows.");
    assert!(
        failures.is_empty(),
        "{} of {count} data sets failed:\n{}",
        failures.len(),
        failures.join("\n"),
    );
}
