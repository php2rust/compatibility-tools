//! PHP's curl extension: the `curl_*` functions over libcurl.
//!
//! Each function has PHP's name, arguments and messages; the values are
//! php2rust-value's. What PHP throws is an `Err` with the
//! [`Thrown`] exception, and its warnings go to
//! [`php2rust_value::error_handler`]. The behaviour comes from running PHP
//! 8.4.27 on the libcurl this crate is built with (README.md).
//!
//! **Handles.** [`CurlHandle`], [`CurlMultiHandle`] and [`CurlShareHandle`]
//! are references to PHP objects: a clone is the same handle, and the last
//! one frees it. A multi handle keeps the handles attached to it, and a
//! handle keeps its share handle and the values given to its options.
//!
//! **Callbacks** run on the thread of `curl_exec()`, `curl_multi_exec()` or
//! the other function that lets libcurl work, and may use the handle that
//! calls them. An exception they throw comes out of that function; until
//! then libcurl goes on without calling PHP code again, as in PHP. A panic
//! comes out the same way.
//!
//! **Threads.** PHP has none. Here every handle has a lock that a function
//! holds while it runs, so handles may move between threads and be shared;
//! a second thread waits. A callback that waits for another thread which
//! uses the same handles is a deadlock, and so are two threads that each give
//! a handle the share handle that the other's handle has.
//!
//! The code that calls libcurl is in `ffi.rs` and `trampolines.rs`.
//!
//! Upstream: none

mod callable;
#[expect(non_upper_case_globals, reason = "the names are PHP's")]
pub mod constants;
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
mod easy;
#[expect(unsafe_code, reason = "the calls into libcurl")]
#[expect(
    clippy::disallowed_types,
    reason = "a copied handle points to the string lists of the first"
)]
mod ffi;
mod frames;
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
mod multi;
mod options;
mod setopt;
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
mod share;
#[expect(unsafe_code, reason = "the functions that libcurl calls")]
mod trampolines;
mod version;

pub use easy::{
    CurlHandle, curl_close, curl_copy_handle, curl_errno, curl_error, curl_escape, curl_exec,
    curl_getinfo, curl_init, curl_multi_getcontent, curl_pause, curl_reset, curl_strerror,
    curl_unescape, curl_upkeep,
};
pub use multi::{
    CurlMultiHandle, curl_multi_add_handle, curl_multi_close, curl_multi_errno, curl_multi_exec,
    curl_multi_info_read, curl_multi_init, curl_multi_remove_handle, curl_multi_select,
    curl_multi_setopt, curl_multi_strerror,
};
pub use options::name as option_name;
use php2rust_value::numeric::int_cast;
use php2rust_value::{Thrown, Value, error_handler};
pub use setopt::{curl_setopt, curl_setopt_array};
pub use share::{
    CurlShareHandle, curl_share_close, curl_share_errno, curl_share_init, curl_share_setopt,
    curl_share_strerror,
};
pub use version::curl_version;

/// libcurl gives no new handle only when there is no memory.
fn out_of_memory() -> Thrown {
    Thrown::new("Error", "libcurl could not make a handle", 0)
}

/// `(int) $value`: the number of a handle, 1 for any other object, with the
/// warning.
fn int_value(value: &Value) -> Result<i64, Thrown> {
    if let Some(handle) = CurlHandle::from_value(value) {
        return Ok(handle.id());
    }
    if let Some(handle) = CurlMultiHandle::from_value(value) {
        return Ok(handle.id());
    }
    if let Value::Object(object) = value {
        let class = object.class();
        error_handler::warning(format!(
            "Object of class {class} could not be converted to int"
        ))?;
    }
    Ok(int_cast(value))
}
