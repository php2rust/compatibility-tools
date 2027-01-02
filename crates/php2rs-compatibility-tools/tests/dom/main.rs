//! The integration tests, built as one binary: one link instead of one per
//! file. Each `tests/*.rs` file is a module; the shared helpers are
//! compiled once here.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test code; a panic is a test failure"
)]

mod charsets;
mod modern;
mod parse;
mod schema;
mod schema_all_extension;
mod schema_boolean;
mod schema_extension;
mod schema_include;
mod schema_integer;
mod schema_length;
mod schema_namechar;
mod schema_nested_choice;
mod schema_token;
