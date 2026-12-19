//! The integration tests, built as one binary: one link instead of one per
//! file. Each `tests/*.rs` file is a module.

#![allow(clippy::expect_used, reason = "test code; a panic is a test failure")]

use std::sync::LazyLock;

mod collator;
mod idn;
mod locale;
mod timezone_locale;

/// The recorded answers of `oracle/recorders/php_intl.php`.
pub fn data() -> &'static serde_json::Value {
    static DATA: LazyLock<serde_json::Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("data/intl.json")).expect("intl.json"));
    &DATA
}
