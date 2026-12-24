//! `CurlMultiHandle` and the `curl_multi_*` functions.
//!
//! Upstream: none

use std::cell::{Cell, RefCell};
use std::fmt;
use std::sync::{Arc, Weak};
use std::time::Duration;

use curl_sys::CURLM_OK;
use parking_lot::{ReentrantMutex, ReentrantMutexGuard};

use crate::curl::constants::{CURLMOPT_PIPELINING, CURLMOPT_PUSHFUNCTION, MULTI_OPTIONS};
use crate::curl::easy::CurlHandle;
use crate::curl::ffi::Multi;
use crate::curl::share::CurlShareHandle;
use crate::curl::{callable, frames, int_value, out_of_memory};
use crate::value::{Object, PhpArray, PhpObject, PhpString, Thrown, Value, error_handler};

/// PHP's `CurlMultiHandle`. Copies are the same handle.
///
/// It keeps the handles that are attached to it, as PHP does. A function
/// that uses it holds the locks of all of them, so one thread at a time
/// works on its transfers.
#[derive(Debug, Clone)]
pub struct CurlMultiHandle(Arc<MultiObject>);

/// `$a === $b`: the same handle.
impl PartialEq for CurlMultiHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CurlMultiHandle {}

pub struct MultiObject {
    this: Weak<Self>,
    cells: ReentrantMutex<MultiCells>,
}

pub struct MultiCells {
    multi: Multi,
    attached: RefCell<Vec<CurlHandle>>,
    errno: Cell<i64>,
}

impl MultiObject {
    /// Holds the handle for this thread, without its attached handles.
    pub fn lock(&self) -> ReentrantMutexGuard<'_, MultiCells> {
        self.cells.lock()
    }
}

/// Runs `f` with every handle of a list locked, and with each its share
/// handle.
fn with_all<R>(handles: &[CurlHandle], f: impl FnOnce() -> R) -> R {
    let cells: Vec<_> = handles.iter().map(CurlHandle::lock).collect();
    let mut shares: Vec<_> = cells
        .iter()
        .filter_map(|cells| cells.easy.share())
        .collect();
    // One order for every thread
    shares.sort_by_key(CurlShareHandle::raw);
    let _shares: Vec<_> = shares.iter().map(|share| share.lock()).collect();
    f()
}

impl CurlMultiHandle {
    /// The handle in a value; `None` for any other value.
    pub fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?.downcast_ref::<MultiObject>()?;
        object.this.upgrade().map(Self)
    }

    /// A number that no other multi handle has while this one exists, as
    /// [`CurlHandle::id`].
    #[must_use]
    pub fn id(&self) -> i64 {
        Arc::as_ptr(&self.0).cast::<()>().addr().cast_signed() as i64
    }

    /// The handle as a PHP object.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let object: Object = self.0.clone();
        Value::Object(object)
    }

    /// Runs `f` with the handle and its attached handles locked.
    fn with<R>(&self, f: impl FnOnce(&MultiCells) -> R) -> R {
        let run = |cells: &MultiCells| {
            let attached = cells.attached.borrow().clone();
            with_all(&attached, || f(cells))
        };
        run(&self.0.lock())
    }
}

impl MultiCells {
    /// Detaches a handle when libcurl does: a `CURLM_*` code.
    fn remove(&self, handle: &CurlHandle) -> i64 {
        let code = handle.with(|cells| self.multi.remove(&cells.easy));
        if code == CURLM_OK {
            let mut attached = self.attached.borrow_mut();
            let at = attached.iter().position(|h| Arc::ptr_eq(&h.0, &handle.0));
            let removed = at.map(|at| attached.remove(at));
            drop(attached);
            if let Some(removed) = removed {
                *removed.0.multi.lock() = Weak::new();
            }
        }
        i64::from(code)
    }
}

impl Drop for MultiObject {
    fn drop(&mut self) {
        let cells = &*self.cells.get_mut();
        let attached = cells.attached.borrow().clone();
        // All of them first: while a handle is attached, a function of it
        // may touch the state of this one
        with_all(&attached, || {
            for handle in &attached {
                // What a callback throws now has nowhere to go, as in PHP
                let _ = frames::run(|| cells.remove(handle));
            }
        });
    }
}

impl fmt::Debug for MultiObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CurlMultiHandle")
    }
}

impl PhpObject for MultiObject {
    fn class(&self) -> &'static str {
        "CurlMultiHandle"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

/// `curl_multi_init()`.
pub fn curl_multi_init() -> Result<CurlMultiHandle, Thrown> {
    let multi = Multi::new().ok_or_else(out_of_memory)?;
    Ok(CurlMultiHandle(Arc::new_cyclic(|this| MultiObject {
        this: this.clone(),
        cells: ReentrantMutex::new(MultiCells {
            multi,
            attached: RefCell::default(),
            errno: Cell::new(0),
        }),
    })))
}

/// `curl_multi_add_handle($multi_handle, $handle)`: a `CURLM_*` code.
#[expect(unsafe_code, reason = "libcurl keeps a pointer to the handle")]
pub fn curl_multi_add_handle(
    multi_handle: &CurlMultiHandle,
    handle: &CurlHandle,
) -> Result<i64, Thrown> {
    multi_handle.with(|multi| {
        handle.with(|cells| {
            frames::run(|| {
                cells.check_streams("curl_multi_add_handle");
                cells.returned.take();
                // SAFETY: `attached` keeps the handle alive until `remove`,
                // and from now on every function that uses it locks this
                // multi handle first (`CurlHandle::with`).
                let code = unsafe { multi.multi.add(&cells.easy) };
                if code == CURLM_OK {
                    multi.attached.borrow_mut().push(handle.clone());
                    handle.0.multi.lock().clone_from(&multi_handle.0.this);
                }
                multi.errno.set(i64::from(code));
                i64::from(code)
            })
        })
    })
}

/// `curl_multi_remove_handle($multi_handle, $handle)`: a `CURLM_*` code.
pub fn curl_multi_remove_handle(
    multi_handle: &CurlMultiHandle,
    handle: &CurlHandle,
) -> Result<i64, Thrown> {
    multi_handle.with(|multi| {
        let code = frames::run(|| multi.remove(handle))?;
        multi.errno.set(code);
        Ok(code)
    })
}

/// `curl_multi_close($multi_handle)`: detaches every handle. The multi
/// handle can be used again, as in PHP 8.
pub fn curl_multi_close(multi_handle: &CurlMultiHandle) -> Result<(), Thrown> {
    multi_handle.with(|multi| {
        let attached = multi.attached.borrow().clone();
        frames::run(|| {
            for handle in &attached {
                multi.remove(handle);
            }
        })
    })
}

/// `curl_multi_exec($multi_handle, $still_running)`: a `CURLM_*` code.
/// `still_running` is also set when a callback threw.
pub fn curl_multi_exec(
    multi_handle: &CurlMultiHandle,
    still_running: &mut i64,
) -> Result<i64, Thrown> {
    multi_handle.with(|multi| {
        frames::run(|| {
            let (code, running) = multi.multi.perform();
            *still_running = i64::from(running);
            multi.errno.set(i64::from(code));
            i64::from(code)
        })
    })
}

/// `curl_multi_select($multi_handle, $timeout)`: the number of ready
/// sockets, -1 after an error.
pub fn curl_multi_select(multi_handle: &CurlMultiHandle, timeout: f64) -> Result<i64, Thrown> {
    /// The seconds whose milliseconds fit an int.
    const MAX: f64 = 2_147_484.0;
    if !(0.0..=MAX).contains(&timeout) {
        let message = "curl_multi_select(): Argument #2 ($timeout) must be between 0 and 2147484";
        return Err(Thrown::new("ValueError", message, 0));
    }
    multi_handle.with(|multi| {
        let (code, ready) = frames::run(|| multi.multi.wait(Duration::from_secs_f64(timeout)))?;
        multi.errno.set(i64::from(code));
        let is_ok = code == CURLM_OK;
        Ok(if is_ok { i64::from(ready) } else { -1 })
    })
}

/// `curl_multi_info_read($multi_handle, $queued_messages)`: `None` is PHP's
/// false, and then `queued_messages` stays as it is. Sets the handle's
/// [`curl_errno`](crate::curl::curl_errno).
pub fn curl_multi_info_read(
    multi_handle: &CurlMultiHandle,
    queued_messages: &mut i64,
) -> Option<PhpArray> {
    multi_handle.with(|multi| {
        let message = multi.multi.read_message()?;
        *queued_messages = i64::from(message.left);

        let result = i64::from(message.result);
        let mut info = PhpArray::new();
        info.insert("msg", Value::Int(message.kind));
        info.insert("result", Value::Int(result));
        let attached = multi.attached.borrow();
        let mut attached = attached.iter();
        if let Some(handle) = attached.find(|handle| handle.lock().easy.raw() == message.easy) {
            handle.lock().errno.set(result);
            info.insert("handle", handle.to_value());
        }
        Some(info)
    })
}

/// `curl_multi_errno($multi_handle)`.
#[must_use]
pub fn curl_multi_errno(multi_handle: &CurlMultiHandle) -> i64 {
    multi_handle.0.lock().errno.get()
}

/// `curl_multi_strerror($error_code)`.
#[must_use]
pub fn curl_multi_strerror(error_code: i64) -> PhpString {
    let code = error_code.try_into().unwrap_or(curl_sys::CURLMcode::MAX);
    curl::MultiError::new(code).description().into()
}

/// `curl_multi_setopt($multi_handle, $option, $value)`.
pub fn curl_multi_setopt(
    multi_handle: &CurlMultiHandle,
    option: i64,
    value: &Value,
) -> Result<bool, Thrown> {
    let refuse = |class: &str, message: &str| {
        let message = format!("curl_multi_setopt(): Argument #2 ($option) {message}");
        Err(Thrown::new(class, message, 0))
    };
    if option == CURLMOPT_PUSHFUNCTION {
        if let Err(reason) = callable::check(value) {
            let option = "a valid callback for option CURLMOPT_PUSHFUNCTION";
            return refuse("TypeError", &format!("must be {option}, {reason}"));
        }
        let message = "php2rs-compatibility-tools does not support CURLMOPT_PUSHFUNCTION";
        return Err(Thrown::new("LogicException", message, 0));
    }
    if !MULTI_OPTIONS.iter().any(|&(known, _)| known == option) {
        return refuse("ValueError", "is not a valid cURL multi option");
    }
    let mut number = int_value(value)?;
    if option == CURLMOPT_PIPELINING && number & 1 == 1 {
        let message = "curl_multi_setopt(): CURLPIPE_HTTP1 is no longer supported";
        error_handler::warning(message)?;
        number &= !1;
    }
    Ok(multi_handle.with(|multi| {
        let code = multi.multi.set_int(option, number);
        multi.errno.set(i64::from(code));
        code == CURLM_OK
    }))
}
