//! `CurlShareHandle` and the `curl_share_*` functions.
//!
//! Upstream: none

use std::cell::Cell;
use std::fmt;
use std::sync::{Arc, Weak};

use curl_sys::CURLSH;
use parking_lot::{ReentrantMutex, ReentrantMutexGuard};

use crate::curl::constants::{CURLSHOPT_SHARE, CURLSHOPT_UNSHARE};
use crate::curl::ffi::Share;
use crate::curl::out_of_memory;
use crate::value::numeric::int_cast;
use crate::value::{Object, PhpArray, PhpObject, PhpString, Thrown, Value};

/// PHP's `CurlShareHandle`. Copies are the same handle.
///
/// libcurl wants lock callbacks for a share handle whose users run in
/// several threads, and does not support shared connections there at all.
/// PHP sets no callbacks. Here every function that uses an easy handle holds
/// its share handle's lock, so transfers on different threads that share a
/// handle wait for each other.
#[derive(Debug, Clone)]
pub struct CurlShareHandle(Arc<ShareObject>);

/// `$a === $b`: the same handle.
impl PartialEq for CurlShareHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CurlShareHandle {}

struct ShareObject {
    this: Weak<Self>,
    cells: ReentrantMutex<ShareCells>,
}

struct ShareCells {
    share: Share,
    errno: Cell<i64>,
}

impl CurlShareHandle {
    /// The handle in a value; `None` for any other value.
    pub fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?.downcast_ref::<ShareObject>()?;
        object.this.upgrade().map(Self)
    }

    /// The handle as a PHP object.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let object: Object = self.0.clone();
        Value::Object(object)
    }

    pub(crate) fn raw(&self) -> *mut CURLSH {
        self.0.cells.lock().share.raw()
    }

    /// Holds the handle for this thread.
    pub(crate) fn lock(&self) -> ReentrantMutexGuard<'_, impl Sized> {
        self.0.cells.lock()
    }
}

impl fmt::Debug for ShareObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CurlShareHandle")
    }
}

impl PhpObject for ShareObject {
    fn class(&self) -> &'static str {
        "CurlShareHandle"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

/// `curl_share_init()`.
pub fn curl_share_init() -> Result<CurlShareHandle, Thrown> {
    let share = Share::new().ok_or_else(out_of_memory)?;
    let object = Arc::new_cyclic(|this| ShareObject {
        this: this.clone(),
        cells: ReentrantMutex::new(ShareCells {
            share,
            errno: Cell::new(0),
        }),
    });
    Ok(CurlShareHandle(object))
}

/// `curl_share_setopt($share_handle, $option, $value)`.
pub fn curl_share_setopt(
    share_handle: &CurlShareHandle,
    option: i64,
    value: &Value,
) -> Result<bool, Thrown> {
    if !matches!(option, CURLSHOPT_SHARE | CURLSHOPT_UNSHARE) {
        return Err(Thrown::new(
            "ValueError",
            "curl_share_setopt(): Argument #2 ($option) is not a valid cURL share option",
            0,
        ));
    }
    let data = int_cast(value);
    let cells = share_handle.0.cells.lock();
    let code = cells.share.set(option, data);
    cells.errno.set(i64::from(code));
    drop(cells);
    Ok(code == curl_sys::CURLSHE_OK)
}

/// `curl_share_errno($share_handle)`.
#[must_use]
pub fn curl_share_errno(share_handle: &CurlShareHandle) -> i64 {
    share_handle.0.cells.lock().errno.get()
}

/// `curl_share_strerror($error_code)`.
#[must_use]
pub fn curl_share_strerror(error_code: i64) -> PhpString {
    let code = error_code.try_into().unwrap_or(curl_sys::CURLSHcode::MAX);
    curl::ShareError::new(code).description().into()
}

/// `curl_share_close($share_handle)`: nothing, as in PHP 8.
pub const fn curl_share_close(_share_handle: &CurlShareHandle) {}
