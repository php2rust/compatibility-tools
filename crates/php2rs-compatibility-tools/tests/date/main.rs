//! The integration tests, built as one binary: one link instead of one per
//! file. Each `tests/*.rs` file is a module; the shared helpers are
//! compiled once here.

#![allow(clippy::expect_used, reason = "test code; a panic is a test failure")]

mod diff_objects;
mod from_format;
mod gap;
mod intervals;
mod list_identifiers;
mod methods;
mod objects;
mod period;
mod php_date;
mod ranges;
mod relative;
mod signed_year;
mod texts;
mod year_after_time;
mod zone_after;
mod zones;
