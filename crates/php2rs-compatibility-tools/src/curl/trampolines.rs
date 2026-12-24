//! The functions that libcurl calls, which call PHP's.
//!
//! Each gets a pointer to the [`EasyObject`] as its user data. The function
//! that started libcurl (`curl_exec()`, `curl_multi_exec()`, ...) holds the
//! object alive and locked on this thread. The lock is reentrant and the
//! cells are never borrowed while PHP code runs, so a callback may use its
//! own handle.
//!
//! The bodies run in [`frames::guard`]: no panic reaches libcurl.
//!
//! Upstream: none

use std::ffi::{CStr, c_char, c_double, c_int, c_void};
use std::{ptr, slice};

use curl_sys::{CURL, curl_infotype, curl_off_t};

use crate::curl::easy::EasyObject;
use crate::curl::ffi::Easy;
use crate::curl::frames;

type InfoCallback =
    extern "C" fn(*mut c_void, curl_off_t, curl_off_t, curl_off_t, curl_off_t) -> c_int;
type PrereqCallback = extern "C" fn(*mut c_void, *mut c_char, *mut c_char, c_int, c_int) -> c_int;

/// `CURLOPT_XFERINFOFUNCTION`, `CURLOPT_PREREQFUNCTION` and
/// `CURLOPT_PREREQDATA`, which curl-sys does not have.
const XFERINFOFUNCTION: curl_sys::CURLoption = 20219;
const PREREQFUNCTION: curl_sys::CURLoption = 20312;
const PREREQDATA: curl_sys::CURLoption = 10313;

/// Which callback [`set`] installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Callback {
    Write,
    Header,
    Read,
    Progress,
    Info,
    Debug,
    Prereq,
}

/// Sets the user data of a callback, and leaves its function as it is.
///
/// # Safety
///
/// `object` is the object that owns `easy`, or will own it when libcurl is
/// called next; it does not move, and it is alive and locked by the running
/// thread whenever libcurl runs callbacks of `easy`.
pub unsafe fn set_data(easy: &Easy, callback: Callback, object: *const EasyObject) {
    let data = object.cast_mut().cast::<c_void>();
    let data_option = match callback {
        Callback::Write => curl_sys::CURLOPT_WRITEDATA,
        Callback::Header => curl_sys::CURLOPT_HEADERDATA,
        Callback::Read => curl_sys::CURLOPT_READDATA,
        Callback::Progress | Callback::Info => curl_sys::CURLOPT_PROGRESSDATA,
        Callback::Debug => curl_sys::CURLOPT_DEBUGDATA,
        Callback::Prereq => PREREQDATA,
    };
    // SAFETY: the handle is valid and the option takes a pointer that only
    // the callbacks below use, which the caller keeps valid for them.
    unsafe { curl_sys::curl_easy_setopt(easy.raw(), data_option, data) };
}

/// Installs a callback with its user data.
///
/// # Safety
///
/// As for [`set_data`].
pub unsafe fn set(easy: &Easy, callback: Callback, object: *const EasyObject) {
    let raw = easy.raw();
    // SAFETY: the caller's promise.
    unsafe { set_data(easy, callback, object) };
    match callback {
        Callback::Write => {
            let function: curl_sys::curl_write_callback = write;
            // SAFETY: the function has the option's type.
            unsafe { curl_sys::curl_easy_setopt(raw, curl_sys::CURLOPT_WRITEFUNCTION, function) }
        }
        Callback::Header => {
            let function: curl_sys::curl_write_callback = header;
            // SAFETY: the function has the option's type.
            unsafe { curl_sys::curl_easy_setopt(raw, curl_sys::CURLOPT_HEADERFUNCTION, function) }
        }
        Callback::Read => {
            let function: curl_sys::curl_read_callback = read;
            // SAFETY: the function has the option's type.
            unsafe { curl_sys::curl_easy_setopt(raw, curl_sys::CURLOPT_READFUNCTION, function) }
        }
        Callback::Progress => {
            let function: curl_sys::curl_progress_callback = progress;
            // SAFETY: the function has the option's type.
            unsafe { curl_sys::curl_easy_setopt(raw, curl_sys::CURLOPT_PROGRESSFUNCTION, function) }
        }
        Callback::Info => {
            let function: InfoCallback = info;
            // SAFETY: the function has the option's type.
            unsafe { curl_sys::curl_easy_setopt(raw, XFERINFOFUNCTION, function) }
        }
        Callback::Debug => {
            let function: curl_sys::curl_debug_callback = debug;
            // SAFETY: the function has the option's type.
            unsafe { curl_sys::curl_easy_setopt(raw, curl_sys::CURLOPT_DEBUGFUNCTION, function) }
        }
        Callback::Prereq => {
            let function: PrereqCallback = prereq;
            // SAFETY: the function has the option's type.
            unsafe { curl_sys::curl_easy_setopt(raw, PREREQFUNCTION, function) }
        }
    };
}

/// Leaves the debug output to libcurl, which writes it to the process's
/// standard error.
pub fn remove_debug(easy: &Easy) {
    let null = ptr::null_mut::<c_void>();
    // SAFETY: the handle is valid, and null removes the function.
    unsafe { curl_sys::curl_easy_setopt(easy.raw(), curl_sys::CURLOPT_DEBUGFUNCTION, null) };
}

/// The object behind a callback's user data.
///
/// # Safety
///
/// `data` is the user data of a callback that libcurl is running, and the
/// result is not used after the callback.
const unsafe fn object<'a>(data: *mut c_void) -> &'a EasyObject {
    // SAFETY: the pointer given to `set`, whose caller keeps the object
    // alive and in place; only shared references to it exist.
    unsafe { &*data.cast::<EasyObject>() }
}

/// The bytes of a callback's argument.
///
/// # Safety
///
/// `bytes` is null or points to `length` bytes that stay valid and unchanged
/// during the callback.
const unsafe fn bytes<'a>(bytes: *const c_char, length: usize) -> &'a [u8] {
    if bytes.is_null() {
        return &[];
    }
    // SAFETY: the caller's promise.
    unsafe { slice::from_raw_parts(bytes.cast::<u8>(), length) }
}

extern "C" fn write(data: *mut c_char, size: usize, count: usize, user: *mut c_void) -> usize {
    let length = size * count;
    frames::guard(0, || {
        // SAFETY: libcurl passes the user data of `set`.
        let object = unsafe { object(user) };
        // SAFETY: libcurl passes `size * count` bytes.
        object.write(unsafe { bytes(data, length) })
    })
}

extern "C" fn header(data: *mut c_char, size: usize, count: usize, user: *mut c_void) -> usize {
    let length = size * count;
    frames::guard(0, || {
        // SAFETY: libcurl passes the user data of `set`.
        let object = unsafe { object(user) };
        // SAFETY: libcurl passes `size * count` bytes.
        object.header(unsafe { bytes(data, length) })
    })
}

extern "C" fn read(buffer: *mut c_char, size: usize, count: usize, user: *mut c_void) -> usize {
    let length = size * count;
    frames::guard(curl_sys::CURL_READFUNC_ABORT, || {
        // SAFETY: libcurl passes a buffer for `size * count` bytes.
        unsafe { ptr::write_bytes(buffer, 0, length) };
        // SAFETY: the bytes were initialised above, and nobody else uses
        // the buffer during the callback.
        let buffer = unsafe { slice::from_raw_parts_mut(buffer.cast::<u8>(), length) };
        // SAFETY: libcurl passes the user data of `set`.
        unsafe { object(user) }.read(buffer)
    })
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "libcurl counts bytes in these doubles, and PHP passes them as ints"
)]
extern "C" fn progress(
    user: *mut c_void,
    download_total: c_double,
    downloaded: c_double,
    upload_total: c_double,
    uploaded: c_double,
) -> c_int {
    let numbers = [download_total, downloaded, upload_total, uploaded].map(|n| n as i64);
    frames::guard(1, || {
        // SAFETY: libcurl passes the user data of `set`.
        unsafe { object(user) }.progress(Callback::Progress, numbers)
    })
}

extern "C" fn info(
    user: *mut c_void,
    download_total: curl_off_t,
    downloaded: curl_off_t,
    upload_total: curl_off_t,
    uploaded: curl_off_t,
) -> c_int {
    let numbers = [download_total, downloaded, upload_total, uploaded];
    frames::guard(1, || {
        // SAFETY: libcurl passes the user data of `set`.
        unsafe { object(user) }.progress(Callback::Info, numbers)
    })
}

extern "C" fn debug(
    _handle: *mut CURL,
    kind: curl_infotype,
    data: *mut c_char,
    length: usize,
    user: *mut c_void,
) -> c_int {
    frames::guard(0, || {
        // SAFETY: libcurl passes the user data of `set`.
        let object = unsafe { object(user) };
        // SAFETY: libcurl passes `length` bytes.
        object.debug(i64::from(kind), unsafe { bytes(data, length) });
        0
    })
}

extern "C" fn prereq(
    user: *mut c_void,
    primary_ip: *mut c_char,
    local_ip: *mut c_char,
    primary_port: c_int,
    local_port: c_int,
) -> c_int {
    frames::guard(1, || {
        // SAFETY: libcurl passes a NUL-terminated string.
        let primary_ip = unsafe { CStr::from_ptr(primary_ip) };
        // SAFETY: libcurl passes a NUL-terminated string.
        let local_ip = unsafe { CStr::from_ptr(local_ip) };
        let addresses = [primary_ip.to_bytes(), local_ip.to_bytes()];
        let ports = [primary_port, local_port].map(i64::from);
        // SAFETY: libcurl passes the user data of `set`.
        unsafe { object(user) }.prereq(addresses, ports)
    })
}
