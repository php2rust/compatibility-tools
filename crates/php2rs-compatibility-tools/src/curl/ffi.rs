//! libcurl's handles as owned Rust values with safe methods.
//!
//! The safe `curl` crate does what it can here (initialisation, error texts,
//! version); its `Easy2` cannot hold a PHP handle, because it takes
//! `&mut self` for every option while a transfer borrows it, and PHP code
//! uses a handle inside the handle's own callbacks.
//!
//! **Ownership.** An [`Easy`] owns its `CURL`, its error buffer, the string
//! lists its options point to and a reference to its share handle. libcurl
//! copies every string. A list that a new one replaces is kept until the
//! next transfer starts, because the running transfer may read it.
//! A [`Multi`] owns its `CURLM` and a reference to each attached handle,
//! and detaches them before it goes. A [`Share`] lives as long as a handle
//! uses it.
//!
//! **Threads.** The types are `Send` and not `Sync`: a handle may change
//! threads, but only one thread uses it at a time. The locks around them are
//! in [`crate::curl::easy`], [`crate::curl::multi`] and [`crate::curl::share`].
//!
//! Upstream: none

use std::cell::{Cell, RefCell, UnsafeCell};
use std::ffi::{CStr, CString, c_char, c_double, c_int, c_long, c_void};
use std::ptr::{self, NonNull};
use std::sync::Arc;
use std::{slice, time};

use curl_sys::{
    CURL, CURLINFO, CURLM, CURLMcode, CURLMoption, CURLSH, CURLSHcode, CURLcode, curl_blob,
    curl_certinfo, curl_off_t, curl_slist,
};

use crate::curl::constants::{
    CURLINFO_CERTINFO, CURLINFO_COOKIELIST, CURLINFO_SSL_ENGINES, CURLSHOPT_SHARE,
    CURLSHOPT_UNSHARE,
};
use crate::curl::options;
use crate::curl::share::CurlShareHandle;

/// `CURLcode` of an option whose value has another type.
const UNKNOWN_OPTION: CURLcode = curl_sys::CURLE_UNKNOWN_OPTION;

/// The type bits of a `curl_off_t` info, which curl-sys does not declare.
const CURLINFO_OFF_T: CURLINFO = 0x60_0000;

/// A `curl_slist`.
struct SList(*mut curl_slist);

// SAFETY: the list is a plain heap structure that this value owns; nothing
// in it belongs to a thread.
unsafe impl Send for SList {}
// SAFETY: a list is not changed after `SList::new`, so any number of threads
// may read it.
unsafe impl Sync for SList {}

impl SList {
    /// The list of `items`; `None` when there is no memory.
    fn new(items: &[CString]) -> Option<Self> {
        let mut list = Self(ptr::null_mut());
        for item in items {
            // SAFETY: `list.0` is null or a list this value owns, and `item`
            // is NUL-terminated; libcurl copies it.
            let longer = unsafe { curl_sys::curl_slist_append(list.0, item.as_ptr()) };
            if longer.is_null() {
                return None;
            }
            list.0 = longer;
        }
        Some(list)
    }

    fn items(&self) -> Vec<Vec<u8>> {
        // SAFETY: `self.0` is null or the valid list this value owns.
        unsafe { slist_items(self.0) }
    }
}

impl Drop for SList {
    fn drop(&mut self) {
        // SAFETY: this value owns the list (null is allowed), and no handle
        // points to it: `Easy` keeps its lists until after its cleanup.
        unsafe { curl_sys::curl_slist_free_all(self.0) }
    }
}

/// The strings of a list.
///
/// # Safety
///
/// `node` is null or points to a valid list that nobody changes meanwhile.
unsafe fn slist_items(mut node: *const curl_slist) -> Vec<Vec<u8>> {
    let mut items = Vec::new();
    // SAFETY: `node` is null or a valid node (the caller's promise, and the
    // `next` of a valid node).
    while let Some(entry) = unsafe { node.as_ref() } {
        // SAFETY: the `data` of a node is null or a NUL-terminated string.
        items.extend(unsafe { c_bytes(entry.data) });
        node = entry.next;
    }
    items
}

/// The bytes of a C string, `None` for a null pointer.
///
/// # Safety
///
/// `text` is null or points to a NUL-terminated string.
unsafe fn c_bytes(text: *const c_char) -> Option<Vec<u8>> {
    if text.is_null() {
        return None;
    }
    // SAFETY: not null, so NUL-terminated (the caller's promise).
    Some(unsafe { CStr::from_ptr(text) }.to_bytes().to_vec())
}

type ErrorBuffer = UnsafeCell<[u8; curl_sys::CURL_ERROR_SIZE]>;

/// A `CURL` and what its options point to.
pub struct Easy {
    raw: NonNull<CURL>,
    /// `CURLOPT_ERRORBUFFER`. Boxed: libcurl keeps its address.
    error: Box<ErrorBuffer>,
    /// The lists in use, by option.
    lists: RefCell<Vec<(i64, Arc<SList>)>>,
    /// Replaced lists that a running transfer may still read.
    retired: RefCell<Vec<Arc<SList>>>,
    /// `CURLOPT_SHARE`.
    share: RefCell<Option<CurlShareHandle>>,
}

// SAFETY: libcurl allows a handle to be used from any thread, one at a time;
// `Easy` is not `Sync`, so only its owner uses it. What it owns is `Send`.
unsafe impl Send for Easy {}

impl Easy {
    /// `curl_easy_init()`; `None` when it fails.
    pub fn new() -> Option<Self> {
        curl::init();
        // SAFETY: libcurl is initialised.
        let raw = unsafe { curl_sys::curl_easy_init() };
        Self::of(raw)
    }

    /// Takes over a handle that libcurl has just made.
    fn of(raw: *mut CURL) -> Option<Self> {
        let easy = Self {
            raw: NonNull::new(raw)?,
            error: Box::new(UnsafeCell::new([0; curl_sys::CURL_ERROR_SIZE])),
            lists: RefCell::default(),
            retired: RefCell::default(),
            share: RefCell::default(),
        };
        easy.set_error_buffer();
        Some(easy)
    }

    fn set_error_buffer(&self) {
        let buffer = self.error.get().cast::<c_char>();
        // SAFETY: the option takes a buffer of `CURL_ERROR_SIZE` bytes, which
        // the box is; it lives until after the handle's cleanup.
        unsafe {
            curl_sys::curl_easy_setopt(self.raw.as_ptr(), curl_sys::CURLOPT_ERRORBUFFER, buffer)
        };
    }

    /// `curl_easy_duphandle()`, with the lists and the share handle that the
    /// copy's options point to as well.
    pub fn duplicate(&self) -> Option<Self> {
        // SAFETY: the handle is valid.
        let raw = unsafe { curl_sys::curl_easy_duphandle(self.raw.as_ptr()) };
        let copy = Self::of(raw)?;
        copy.lists.replace(self.lists.borrow().clone());
        copy.share.replace(self.share.borrow().clone());
        Some(copy)
    }

    /// The handle, for the callbacks' options in [`crate::curl::trampolines`].
    pub const fn raw(&self) -> *mut CURL {
        self.raw.as_ptr()
    }

    /// The share handle in use.
    pub fn share(&self) -> Option<CurlShareHandle> {
        self.share.borrow().clone()
    }

    /// An option with an integer value (`CURLOPTTYPE_LONG` and
    /// `CURLOPTTYPE_OFF_T`).
    #[allow(
        clippy::cast_possible_truncation,
        reason = "PHP passes an int to libcurl's long, which is 32 bits wide on Windows"
    )]
    pub fn set_int(&self, option: i64, value: i64) -> CURLcode {
        let Some(id) = options::id(option) else {
            return UNKNOWN_OPTION;
        };
        match option {
            // SAFETY: the handle is valid and libcurl reads a `long` for
            // every option below 10000.
            0..10_000 => unsafe {
                curl_sys::curl_easy_setopt(self.raw.as_ptr(), id, value as c_long)
            },
            // SAFETY: the handle is valid and libcurl reads a `curl_off_t`
            // for every option from 30000 to 39999.
            30_000..40_000 => unsafe {
                curl_sys::curl_easy_setopt(self.raw.as_ptr(), id, value as curl_off_t)
            },
            _ => UNKNOWN_OPTION,
        }
    }

    /// An option with a string value, which libcurl copies.
    pub fn set_string(&self, option: i64, value: Option<&CStr>) -> CURLcode {
        let Some(id) = options::id(option).filter(|_| options::is_string(option)) else {
            return UNKNOWN_OPTION;
        };
        let value = value.map_or(ptr::null(), CStr::as_ptr);
        // SAFETY: the handle is valid, and the option takes null or a
        // NUL-terminated string (`options::is_string`).
        unsafe { curl_sys::curl_easy_setopt(self.raw.as_ptr(), id, value) }
    }

    /// An option with binary data, which libcurl copies.
    pub fn set_blob(&self, option: i64, value: &[u8]) -> CURLcode {
        let Some(id) = options::id(option).filter(|_| (40_000..50_000).contains(&option)) else {
            return UNKNOWN_OPTION;
        };
        let blob = curl_blob {
            data: value.as_ptr().cast_mut().cast::<c_void>(),
            len: value.len(),
            flags: curl_sys::CURL_BLOB_COPY,
        };
        // SAFETY: the handle is valid, every option from 40000 takes a
        // `curl_blob`, and with `CURL_BLOB_COPY` libcurl only reads `data`
        // during the call.
        unsafe { curl_sys::curl_easy_setopt(self.raw.as_ptr(), id, &raw const blob) }
    }

    /// `CURLOPT_POSTFIELDS` with a copy of `body`.
    pub fn set_post_fields(&self, body: &[u8]) -> CURLcode {
        let Ok(size) = curl_off_t::try_from(body.len()) else {
            return curl_sys::CURLE_BAD_FUNCTION_ARGUMENT;
        };
        // SAFETY: the handle is valid and the option takes a `curl_off_t`.
        let code = unsafe {
            curl_sys::curl_easy_setopt(
                self.raw.as_ptr(),
                curl_sys::CURLOPT_POSTFIELDSIZE_LARGE,
                size,
            )
        };
        if code != curl_sys::CURLE_OK {
            return code;
        }
        // SAFETY: the handle is valid; libcurl copies as many bytes as the
        // size set above, which is the length of `body`.
        unsafe {
            curl_sys::curl_easy_setopt(
                self.raw.as_ptr(),
                curl_sys::CURLOPT_COPYPOSTFIELDS,
                body.as_ptr(),
            )
        }
    }

    /// An option with a list of strings; an empty list is none.
    pub fn set_list(&self, option: i64, items: &[CString]) -> CURLcode {
        let Some(id) = options::id(option).filter(|_| options::is_list(option)) else {
            return UNKNOWN_OPTION;
        };
        let Some(list) = SList::new(items) else {
            return curl_sys::CURLE_OUT_OF_MEMORY;
        };
        // SAFETY: the handle is valid, and the option takes null or a list
        // (`options::is_list`), which is kept below while it is in use.
        let code = unsafe { curl_sys::curl_easy_setopt(self.raw.as_ptr(), id, list.0) };
        // Kept also after a failure: libcurl may have stored it.
        let mut lists = self.lists.borrow_mut();
        let replaced = lists.iter().position(|(o, _)| *o == option);
        let replaced = replaced.map(|at| lists.swap_remove(at).1);
        lists.push((option, Arc::new(list)));
        drop(lists);
        self.retired.borrow_mut().extend(replaced);
        code
    }

    /// `CURLOPT_SHARE`. The caller has locked `share` and the share handle
    /// in use.
    pub fn set_share(&self, share: &CurlShareHandle) -> CURLcode {
        let raw = share.raw();
        // SAFETY: both handles are valid, and the share handle is kept below
        // while the option refers to it.
        let code =
            unsafe { curl_sys::curl_easy_setopt(self.raw.as_ptr(), curl_sys::CURLOPT_SHARE, raw) };
        if code == curl_sys::CURLE_OK {
            // libcurl has detached the handle from the one that is dropped
            self.share.replace(Some(share.clone()));
        }
        code
    }

    /// `curl_easy_perform()`. libcurl refuses a call from a callback of the
    /// same handle.
    pub fn perform(&self) -> CURLcode {
        // SAFETY: the handle is valid; the callbacks' user data is too (see
        // `trampolines::set`).
        unsafe { curl_sys::curl_easy_perform(self.raw.as_ptr()) }
    }

    /// Frees the lists that were replaced. Only when no transfer runs.
    pub fn free_retired_lists(&self) {
        self.retired.take();
    }

    /// `curl_easy_reset()`. Connections, the share handle and cookies stay.
    pub fn reset(&self) {
        // SAFETY: the handle is valid.
        unsafe { curl_sys::curl_easy_reset(self.raw.as_ptr()) };
        let lists = self.lists.take();
        let lists = lists.into_iter().map(|(_, list)| list);
        self.retired.borrow_mut().extend(lists);
        self.set_error_buffer();
    }

    /// `curl_easy_pause()`.
    pub fn pause(&self, flags: c_int) -> CURLcode {
        // SAFETY: the handle is valid, and so is its callbacks' user data.
        unsafe { curl_sys::curl_easy_pause(self.raw.as_ptr(), flags) }
    }

    /// `curl_easy_upkeep()`.
    pub fn upkeep(&self) -> CURLcode {
        // SAFETY: the handle is valid, and so is its callbacks' user data.
        unsafe { curl_sys::curl_easy_upkeep(self.raw.as_ptr()) }
    }

    /// The text libcurl left in the error buffer.
    pub fn error(&self) -> Vec<u8> {
        // SAFETY: libcurl writes the buffer only during its calls on this
        // handle, and none runs while this thread reads it here.
        let buffer = unsafe { &*self.error.get() };
        let text = buffer.split(|&byte| byte == 0).next();
        text.unwrap_or_default().to_vec()
    }

    /// Empties the error buffer.
    pub fn clear_error(&self) {
        // SAFETY: as in `error`; the reference ends with the statement.
        unsafe { (*self.error.get())[0] = 0 };
    }

    /// `curl_easy_getinfo()` into a `T`.
    ///
    /// # Safety
    ///
    /// libcurl writes a `T` for `info`.
    unsafe fn info<T: Copy>(&self, info: i64, initial: T) -> Option<T> {
        let id = CURLINFO::try_from(info).ok()?;
        let value = Cell::new(initial);
        // SAFETY: the handle is valid, and `value` is what libcurl writes
        // for `info` (the caller's promise).
        let code = unsafe { curl_sys::curl_easy_getinfo(self.raw.as_ptr(), id, value.as_ptr()) };
        (code == curl_sys::CURLE_OK).then(|| value.get())
    }

    /// An integer (`CURLINFO_LONG` or `CURLINFO_OFF_T`).
    #[allow(
        clippy::useless_conversion,
        reason = "libcurl's long is 32 bits wide on Windows"
    )]
    pub fn info_int(&self, info: i64) -> Option<i64> {
        match CURLINFO::try_from(info).ok()? & curl_sys::CURLINFO_TYPEMASK {
            curl_sys::CURLINFO_LONG => {
                // SAFETY: the type bits say `long`.
                unsafe { self.info::<c_long>(info, 0) }.map(i64::from)
            }
            CURLINFO_OFF_T => {
                // SAFETY: the type bits say `curl_off_t`.
                unsafe { self.info::<curl_off_t>(info, 0) }
            }
            _ => None,
        }
    }

    /// A `CURLINFO_DOUBLE`.
    pub fn info_float(&self, info: i64) -> Option<f64> {
        let id = CURLINFO::try_from(info).ok()?;
        if id & curl_sys::CURLINFO_TYPEMASK != curl_sys::CURLINFO_DOUBLE {
            return None;
        }
        // SAFETY: the type bits say `double`.
        unsafe { self.info::<c_double>(info, 0.0) }
    }

    /// A `CURLINFO_STRING`; `None` also for libcurl's null.
    pub fn info_string(&self, info: i64) -> Option<Vec<u8>> {
        let id = CURLINFO::try_from(info).ok()?;
        // CURLINFO_PRIVATE is a pointer of the application's
        if id & curl_sys::CURLINFO_TYPEMASK != curl_sys::CURLINFO_STRING
            || id == curl_sys::CURLINFO_PRIVATE
        {
            return None;
        }
        // SAFETY: the type bits say `char *`.
        let text = unsafe { self.info::<*const c_char>(info, ptr::null()) }?;
        // SAFETY: libcurl gives null or a string that stays until the next
        // call on this handle.
        unsafe { c_bytes(text) }
    }

    /// The lists `CURLINFO_COOKIELIST` and `CURLINFO_SSL_ENGINES`.
    pub fn info_list(&self, info: i64) -> Option<Vec<Vec<u8>>> {
        if !matches!(info, CURLINFO_COOKIELIST | CURLINFO_SSL_ENGINES) {
            return None;
        }
        // SAFETY: both give a `curl_slist *`.
        let list = unsafe { self.info::<*mut curl_slist>(info, ptr::null_mut()) }?;
        // The application frees both lists.
        Some(SList(list).items())
    }

    /// `CURLINFO_CERTINFO`: the lines of each certificate.
    pub fn info_certificates(&self) -> Option<Vec<Vec<Vec<u8>>>> {
        // SAFETY: the info gives a `curl_certinfo *`.
        let info = unsafe { self.info::<*const curl_certinfo>(CURLINFO_CERTINFO, ptr::null()) }?;
        // SAFETY: null, or valid until the next call on this handle.
        let Some(info) = (unsafe { info.as_ref() }) else {
            return Some(Vec::new());
        };
        let count = usize::try_from(info.num_of_certs).unwrap_or(0);
        if count == 0 || info.certinfo.is_null() {
            return Some(Vec::new());
        }
        // SAFETY: `certinfo` is an array of `num_of_certs` lists.
        let lists = unsafe { slice::from_raw_parts(info.certinfo, count) };
        let certificates = lists.iter().map(|&list| {
            // SAFETY: each is null or a valid list of libcurl's.
            unsafe { slist_items(list) }
        });
        Some(certificates.collect())
    }

    /// `curl_easy_escape()`.
    pub fn escape(&self, text: &[u8]) -> Option<Vec<u8>> {
        if text.is_empty() {
            return Some(Vec::new());
        }
        let length = c_int::try_from(text.len()).ok()?;
        let pointer = text.as_ptr().cast::<c_char>();
        // SAFETY: the handle is valid and `text` has `length` bytes.
        let escaped = unsafe { curl_sys::curl_easy_escape(self.raw.as_ptr(), pointer, length) };
        // SAFETY: null or a NUL-terminated string.
        let bytes = unsafe { c_bytes(escaped) };
        // SAFETY: libcurl made the string (null is allowed).
        unsafe { curl_sys::curl_free(escaped.cast::<c_void>()) };
        bytes
    }

    /// `curl_easy_unescape()`.
    pub fn unescape(&self, text: &[u8]) -> Option<Vec<u8>> {
        if text.is_empty() {
            return Some(Vec::new());
        }
        let length = c_int::try_from(text.len()).ok()?;
        let pointer = text.as_ptr().cast::<c_char>();
        let mut size: c_int = 0;
        // SAFETY: the handle is valid, `text` has `length` bytes and `size`
        // takes the length of the result.
        let plain = unsafe {
            curl_sys::curl_easy_unescape(self.raw.as_ptr(), pointer, length, &raw mut size)
        };
        if plain.is_null() {
            return None;
        }
        // SAFETY: the result has `size` bytes.
        let bytes = unsafe {
            slice::from_raw_parts(plain.cast::<u8>(), usize::try_from(size).unwrap_or(0))
        }
        .to_vec();
        // SAFETY: libcurl made the string, and `bytes` is a copy.
        unsafe { curl_sys::curl_free(plain.cast::<c_void>()) };
        Some(bytes)
    }
}

impl Drop for Easy {
    fn drop(&mut self) {
        // The cleanup gives connections and cookies back to the share handle
        let share = self.share.take();
        let _locked = share.as_ref().map(CurlShareHandle::lock);
        // SAFETY: this value owns the handle, no `Multi` has it (a `Multi`
        // keeps its handles alive) and no transfer runs. What the options
        // point to is dropped after this.
        unsafe { curl_sys::curl_easy_cleanup(self.raw.as_ptr()) }
    }
}

/// A finished transfer, from `curl_multi_info_read()`.
pub struct Message {
    pub kind: i64,
    pub result: CURLcode,
    /// The handle, to compare with [`Easy::raw`]; not to be used.
    pub easy: *mut CURL,
    /// How many messages are left.
    pub left: c_int,
}

/// A `CURLM`. [`crate::curl::multi`] keeps the handles that are attached to it.
pub struct Multi {
    raw: NonNull<CURLM>,
}

// SAFETY: as for `Easy`: any thread, one at a time, and not `Sync`.
unsafe impl Send for Multi {}

impl Multi {
    /// `curl_multi_init()`; `None` when it fails.
    pub fn new() -> Option<Self> {
        curl::init();
        // SAFETY: libcurl is initialised.
        let raw = unsafe { curl_sys::curl_multi_init() };
        Some(Self {
            raw: NonNull::new(raw)?,
        })
    }

    /// `curl_multi_add_handle()`.
    ///
    /// # Safety
    ///
    /// When the result is `CURLM_OK`, `easy` lives until it is removed
    /// again, and every thread that uses it has this handle locked.
    pub unsafe fn add(&self, easy: &Easy) -> CURLMcode {
        // SAFETY: both handles are valid and stay so (the caller's promise).
        unsafe { curl_sys::curl_multi_add_handle(self.raw.as_ptr(), easy.raw()) }
    }

    /// `curl_multi_remove_handle()`; libcurl refuses a handle of another
    /// multi handle, and a call from a callback.
    pub fn remove(&self, easy: &Easy) -> CURLMcode {
        // SAFETY: both handles are valid.
        unsafe { curl_sys::curl_multi_remove_handle(self.raw.as_ptr(), easy.raw()) }
    }

    /// `curl_multi_perform()`: its code and the number of transfers that
    /// still run.
    pub fn perform(&self) -> (CURLMcode, c_int) {
        let mut running = 0;
        // SAFETY: the handle is valid, as are the attached handles and the
        // user data of their callbacks (the promise of `add`).
        let code = unsafe { curl_sys::curl_multi_perform(self.raw.as_ptr(), &raw mut running) };
        (code, running)
    }

    /// `curl_multi_wait()`: its code and the number of ready descriptors.
    pub fn wait(&self, timeout: time::Duration) -> (CURLMcode, c_int) {
        let timeout = c_int::try_from(timeout.as_millis()).unwrap_or(c_int::MAX);
        let mut ready = 0;
        // SAFETY: the handle is valid; there are no extra descriptors.
        let code = unsafe {
            curl_sys::curl_multi_wait(
                self.raw.as_ptr(),
                ptr::null_mut(),
                0,
                timeout,
                &raw mut ready,
            )
        };
        (code, ready)
    }

    /// `curl_multi_info_read()`.
    pub fn read_message(&self) -> Option<Message> {
        let mut left = 0;
        // SAFETY: the handle is valid.
        let message = unsafe { curl_sys::curl_multi_info_read(self.raw.as_ptr(), &raw mut left) };
        // SAFETY: null, or valid until the next call on this handle.
        let message = unsafe { message.as_ref() }?;
        // `data` is C's union of a pointer and a `CURLcode`, which is at its
        // start: for CURLMSG_DONE, the only message, it is the code.
        let result = (&raw const message.data).cast::<CURLcode>();
        Some(Message {
            kind: i64::from(message.msg),
            // SAFETY: `result` points into `message`, which is valid, and a
            // `CURLcode` needs no more alignment than the pointer there.
            result: unsafe { result.read() },
            easy: message.easy_handle,
            left,
        })
    }

    /// An option with an integer value.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "PHP passes an int to libcurl's long, which is 32 bits wide on Windows"
    )]
    pub fn set_int(&self, option: i64, value: i64) -> CURLMcode {
        let Ok(id) = CURLMoption::try_from(option) else {
            return curl_sys::CURLM_UNKNOWN_OPTION;
        };
        match option {
            // SAFETY: the handle is valid and libcurl reads a `long` for
            // every option below 10000.
            0..10_000 => unsafe {
                curl_sys::curl_multi_setopt(self.raw.as_ptr(), id, value as c_long)
            },
            // SAFETY: the handle is valid and libcurl reads a `curl_off_t`
            // for every option from 30000 to 39999.
            30_000..40_000 => unsafe {
                curl_sys::curl_multi_setopt(self.raw.as_ptr(), id, value as curl_off_t)
            },
            _ => curl_sys::CURLM_UNKNOWN_OPTION,
        }
    }
}

impl Drop for Multi {
    fn drop(&mut self) {
        // SAFETY: this value owns the handle, and `crate::curl::multi` has removed
        // every handle that was attached.
        unsafe { curl_sys::curl_multi_cleanup(self.raw.as_ptr()) };
    }
}

/// A `CURLSH`.
pub struct Share {
    raw: NonNull<CURLSH>,
}

// SAFETY: as for `Easy`: any thread, one at a time, and not `Sync`.
unsafe impl Send for Share {}

impl Share {
    /// `curl_share_init()`; `None` when it fails.
    pub fn new() -> Option<Self> {
        curl::init();
        // SAFETY: libcurl is initialised.
        let raw = unsafe { curl_sys::curl_share_init() };
        Some(Self {
            raw: NonNull::new(raw)?,
        })
    }

    pub const fn raw(&self) -> *mut CURLSH {
        self.raw.as_ptr()
    }

    /// `CURLSHOPT_SHARE` or `CURLSHOPT_UNSHARE`.
    pub fn set(&self, option: i64, data: i64) -> CURLSHcode {
        let id = match option {
            CURLSHOPT_SHARE => curl_sys::CURLSHOPT_SHARE,
            CURLSHOPT_UNSHARE => curl_sys::CURLSHOPT_UNSHARE,
            _ => return curl_sys::CURLSHE_BAD_OPTION,
        };
        // No such data, as for any number libcurl does not know
        let data = c_int::try_from(data).unwrap_or(-1);
        // SAFETY: the handle is valid, and both options take an `int`.
        unsafe { curl_sys::curl_share_setopt(self.raw.as_ptr(), id, data) }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        // SAFETY: this value owns the handle, and no `Easy` uses it: each
        // keeps its share handle alive.
        unsafe { curl_sys::curl_share_cleanup(self.raw.as_ptr()) };
    }
}

/// `age` and `features` of `curl_version_info()`.
pub fn version_bits() -> (i64, i64) {
    curl::init();
    // SAFETY: libcurl is initialised.
    let info = unsafe { curl_sys::curl_version_info(curl_sys::CURLVERSION_NOW) };
    // SAFETY: libcurl gives a pointer to static data.
    unsafe { info.as_ref() }.map_or((0, 0), |info| {
        (i64::from(info.age), i64::from(info.features))
    })
}
