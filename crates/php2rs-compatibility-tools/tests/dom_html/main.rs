//! The integration tests, built as one binary: one link instead of one per
//! file. Each `tests/*.rs` file is a module.
//!
//! Upstream: none

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    reason = "test code; a panic is a test failure"
)]

mod attribute_bytes;
mod depth;
mod encodings;
mod load_html;
