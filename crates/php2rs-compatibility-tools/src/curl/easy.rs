//! `CurlHandle`: its state, its callbacks, and the functions that run and
//! read a transfer.
//!
//! Upstream: none

use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_int};
use std::io::{self, Write as _};
use std::sync::{Arc, Weak};
use std::{fmt, iter, mem};

use parking_lot::{Mutex, ReentrantMutex, ReentrantMutexGuard};

use crate::curl::constants::{
    CURL_PREREQFUNC_ABORT, CURL_PREREQFUNC_OK, CURLINFO_CAINFO, CURLINFO_CAPATH, CURLINFO_CERTINFO,
    CURLINFO_COOKIELIST, CURLINFO_DATA_IN, CURLINFO_DATA_OUT, CURLINFO_HEADER_IN,
    CURLINFO_HEADER_OUT, CURLINFO_PRIVATE, CURLINFO_SSL_DATA_IN, CURLINFO_SSL_DATA_OUT,
    CURLINFO_SSL_ENGINES, CURLOPT_CAINFO, CURLOPT_CAPATH, CURLOPT_DNS_CACHE_TIMEOUT,
    CURLOPT_MAXREDIRS, CURLOPT_NOPROGRESS, CURLOPT_PROGRESSFUNCTION, CURLOPT_VERBOSE,
    CURLOPT_XFERINFOFUNCTION, INFOS,
};
use crate::curl::ffi::Easy;
use crate::curl::multi::MultiObject;
use crate::curl::trampolines::{self, Callback};
use crate::curl::{callable, frames, int_value, out_of_memory, setopt};
use crate::value::stream::{self, Resource};
use crate::value::{Object, PhpArray, PhpObject, PhpString, Thrown, Value};

/// PHP's `CurlHandle`. Copies are the same handle.
///
/// One thread uses a handle at a time; a second one waits until the running
/// function, so also the running transfer, is over. Inside a callback the
/// thread of the transfer can use the handle again.
#[derive(Debug, Clone)]
pub struct CurlHandle(pub(crate) Arc<EasyObject>);

/// `$a === $b`: the same handle.
impl PartialEq for CurlHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CurlHandle {}

pub struct EasyObject {
    this: Weak<Self>,
    /// The multi handle it is attached to. Changes only while both handles
    /// are locked.
    pub multi: Mutex<Weak<MultiObject>>,
    cells: ReentrantMutex<EasyCells>,
}

/// Where the body, or the headers, of a response go.
#[derive(Debug, Clone)]
pub enum Output {
    /// The process's standard output.
    Stdout,
    /// The result of `curl_exec()`.
    Return,
    /// The stream of the option.
    File,
    User(Value),
    /// The headers without an option.
    Ignore,
}

/// `CURLOPT_DEBUGFUNCTION`.
#[derive(Debug, Clone, Default)]
pub enum Debug {
    #[default]
    Unset,
    /// Set to null: nothing is written any more.
    Silent,
    User(Value),
}

/// Where a request body comes from.
#[derive(Debug, Clone, Default)]
pub struct Input {
    /// `CURLOPT_READFUNCTION`.
    pub callback: Option<Value>,
    /// `CURLOPT_INFILE`.
    pub file: Option<Resource>,
}

/// The options PHP keeps itself.
#[derive(Debug, Clone)]
pub struct Handlers {
    pub body: Output,
    /// `CURLOPT_FILE`. PHP keeps it, and looks whether it is closed, also
    /// when the body goes elsewhere.
    pub body_file: Option<Resource>,
    pub headers: Output,
    /// `CURLOPT_WRITEHEADER`, as `body_file`.
    pub header_file: Option<Resource>,
    pub input: Input,
    pub progress: Option<Value>,
    pub info: Option<Value>,
    pub prereq: Option<Value>,
    pub debug: Debug,
    /// `CURLOPT_STDERR`.
    pub stderr: Option<Resource>,
    /// `CURLINFO_HEADER_OUT`.
    pub keeps_request_header: bool,
}

impl Default for Handlers {
    fn default() -> Self {
        Self {
            body: Output::Stdout,
            body_file: None,
            headers: Output::Ignore,
            header_file: None,
            input: Input::default(),
            progress: None,
            info: None,
            prereq: None,
            debug: Debug::Unset,
            stderr: None,
            keeps_request_header: false,
        }
    }
}

pub struct EasyCells {
    pub easy: Easy,
    pub errno: Cell<i64>,
    pub handlers: RefCell<Handlers>,
    /// The body for `CURLOPT_RETURNTRANSFER`.
    pub returned: RefCell<Vec<u8>>,
    /// The last request's header, for `CURLINFO_HEADER_OUT`.
    request_header: RefCell<Option<PhpString>>,
    /// `CURLOPT_PRIVATE`.
    pub private: RefCell<Option<Value>>,
    /// How many callbacks of libcurl's are running for the handle, also
    /// those that only use a stream, which can be PHP code too.
    callbacks: Cell<u32>,
}

/// Ends a callback, also when it panics.
struct Running<'a>(&'a Cell<u32>);

impl<'a> Running<'a> {
    fn start(callbacks: &'a Cell<u32>) -> Self {
        callbacks.set(callbacks.get() + 1);
        Self(callbacks)
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

impl CurlHandle {
    fn new(easy: Easy, handlers: Handlers, private: Option<Value>) -> Self {
        let handle = Self(Arc::new_cyclic(|this| EasyObject {
            this: this.clone(),
            multi: Mutex::new(Weak::new()),
            cells: ReentrantMutex::new(EasyCells {
                easy,
                errno: Cell::new(0),
                handlers: RefCell::new(handlers),
                returned: RefCell::default(),
                request_header: RefCell::default(),
                private: RefCell::new(private),
                callbacks: Cell::new(0),
            }),
        }));
        handle.install();
        handle
    }

    /// Sets the callbacks that PHP sets on a new handle.
    fn install(&self) {
        let cells = self.lock();
        for callback in [Callback::Write, Callback::Header, Callback::Read] {
            self.set_callback(&cells, callback);
        }
        self.refresh_debug(&cells);
    }

    /// Installs a callback of libcurl's that calls PHP's.
    #[expect(unsafe_code, reason = "libcurl gets a pointer to the object")]
    pub(crate) fn set_callback(&self, cells: &EasyCells, callback: Callback) {
        // SAFETY: the object owns `cells.easy` and stays in its `Arc`. Each
        // function that lets libcurl run callbacks takes the handle by
        // reference, or keeps it in a multi handle, and locks it.
        unsafe { trampolines::set(&cells.easy, callback, Arc::as_ptr(&self.0)) }
    }

    /// Points the hooks that libcurl copied from another handle to this one.
    /// Also a hook that was set to null has its function in libcurl, and
    /// would use the other handle after its end.
    #[expect(unsafe_code, reason = "libcurl gets a pointer to the object")]
    fn adopt_hooks(&self) {
        let cells = self.lock();
        // `Progress` and `Info` have the same data
        for callback in [Callback::Progress, Callback::Prereq] {
            // SAFETY: as in `set_callback`.
            unsafe { trampolines::set_data(&cells.easy, callback, Arc::as_ptr(&self.0)) };
        }
    }

    /// Chooses between libcurl's debug output and the callback.
    pub(crate) fn refresh_debug(&self, cells: &EasyCells) {
        let handlers = cells.handlers.borrow();
        let is_libcurls = matches!(handlers.debug, Debug::Unset)
            && handlers.stderr.is_none()
            && !handlers.keeps_request_header;
        drop(handlers);
        if is_libcurls {
            trampolines::remove_debug(&cells.easy);
        } else {
            self.set_callback(cells, Callback::Debug);
        }
    }

    /// Sets `CURLOPT_PROGRESSFUNCTION`, `CURLOPT_XFERINFOFUNCTION` or
    /// `CURLOPT_PREREQFUNCTION`.
    pub(crate) fn set_hook(&self, cells: &EasyCells, option: i64, function: Option<Value>) {
        let mut handlers = cells.handlers.borrow_mut();
        let (slot, callback) = match option {
            CURLOPT_PROGRESSFUNCTION => (&mut handlers.progress, Callback::Progress),
            CURLOPT_XFERINFOFUNCTION => (&mut handlers.info, Callback::Info),
            _ => (&mut handlers.prereq, Callback::Prereq),
        };
        let replaced = mem::replace(slot, function);
        drop(handlers);
        drop(replaced);
        self.set_callback(cells, callback);
    }

    /// The handle in a value; `None` for any other value.
    pub fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?.downcast_ref::<EasyObject>()?;
        object.this.upgrade().map(Self)
    }

    /// A number that no other handle has while this one exists, as
    /// `(int) $handle` in PHP, which gives small ones.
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

    /// Holds the handle for this thread, without what it is attached to.
    pub(crate) fn lock(&self) -> ReentrantMutexGuard<'_, EasyCells> {
        self.0.cells.lock()
    }

    /// Runs `f` with the handle locked, and with it the multi handle it is
    /// attached to and its share handle, whose state libcurl uses as well.
    /// The order is always multi, easy, share.
    #[expect(
        clippy::significant_drop_tightening,
        reason = "all the locks are held while `f` runs"
    )]
    pub(crate) fn with<R>(&self, f: impl FnOnce(&EasyCells) -> R) -> R {
        loop {
            let multi = self.0.multi.lock().upgrade();
            let _multi = multi.as_ref().map(|multi| multi.lock());
            let cells = self.lock();
            let attached = self.0.multi.lock().upgrade();
            if multi.as_ref().map(Arc::as_ptr) != attached.as_ref().map(Arc::as_ptr) {
                continue;
            }
            let share = cells.easy.share();
            let _share = share.as_ref().map(|share| share.lock());
            return f(&cells);
        }
    }

    /// Whether no transfer of the handle runs.
    fn is_idle(&self, cells: &EasyCells) -> bool {
        cells.callbacks.get() == 0 && self.0.multi.lock().upgrade().is_none()
    }
}

/// What happens to `CURLOPT_FILE` or `CURLOPT_WRITEHEADER`.
pub enum File {
    Keep,
    Set(Option<Resource>),
}

impl EasyCells {
    const fn is_in_callback(&self) -> bool {
        self.callbacks.get() > 0
    }

    /// Resets the streams that were closed since they were set, with PHP's
    /// warnings.
    pub fn check_streams(&self, function: &str) {
        let warn = |option: &str, default: &str| {
            frames::warn(format!(
                "{function}(): {option} resource has gone away, resetting to {default}"
            ));
        };
        let is_gone = |file: Option<&Resource>| file.is_some_and(|f| !f.is_open());

        let handlers = self.handlers.borrow().clone();
        if is_gone(handlers.body_file.as_ref()) {
            self.set_body(Output::Stdout, File::Set(None));
            warn("CURLOPT_FILE", "default");
        }
        if is_gone(handlers.header_file.as_ref()) {
            self.set_headers(Output::Ignore, File::Set(None));
            warn("CURLOPT_WRITEHEADER", "default");
        }
        if is_gone(handlers.input.file.as_ref()) {
            self.handlers.borrow_mut().input.file = None;
            warn("CURLOPT_INFILE", "default");
        }
        if is_gone(handlers.stderr.as_ref()) {
            self.handlers.borrow_mut().stderr = None;
            warn("CURLOPT_STDERR", "stderr");
        }
    }

    /// Replaces the output of the body, and `CURLOPT_FILE` when it is set.
    /// What was there may own anything, so it is dropped when the cells are
    /// free again.
    pub fn set_body(&self, body: Output, file: File) {
        let mut handlers = self.handlers.borrow_mut();
        let replaced = mem::replace(&mut handlers.body, body);
        if let File::Set(file) = file {
            handlers.body_file = file;
        }
        drop(handlers);
        drop(replaced);
    }

    /// Replaces the output of the headers, as [`Self::set_body`].
    pub fn set_headers(&self, headers: Output, file: File) {
        let mut handlers = self.handlers.borrow_mut();
        let replaced = mem::replace(&mut handlers.headers, headers);
        if let File::Set(file) = file {
            handlers.header_file = file;
        }
        drop(handlers);
        drop(replaced);
    }

    /// What `curl_exec()` gives for the body of a finished transfer.
    fn body(&self) -> Option<PhpString> {
        let returns = matches!(self.handlers.borrow().body, Output::Return);
        returns.then(|| PhpString::from(self.returned.borrow().as_slice()))
    }

    /// `curl_getinfo()` for one number; false for what is not there.
    fn info(&self, info: i64) -> Value {
        let strings = |list: Vec<Vec<u8>>| {
            let strings = list.into_iter().map(|s| Value::String(s.into()));
            Value::Array(PhpArray::list(strings))
        };
        let found = match info {
            CURLINFO_PRIVATE => self.private.borrow().clone(),
            CURLINFO_HEADER_OUT => self.request_header.borrow().clone().map(Value::String),
            CURLINFO_CERTINFO => self.easy.info_certificates().map(certificates),
            CURLINFO_COOKIELIST | CURLINFO_SSL_ENGINES => self.easy.info_list(info).map(strings),
            CURLINFO_CAINFO | CURLINFO_CAPATH => {
                // What PHP's libcurl got when it was built
                let [file, directory] = system_certificates();
                let path = if info == CURLINFO_CAINFO {
                    file
                } else {
                    directory
                };
                let path = path.as_ref().map(CString::as_bytes);
                path.map(|path| Value::String(path.into()))
            }
            _ if !INFOS.iter().any(|&(known, _)| known == info) => None,
            _ => (self.easy.info_int(info).map(Value::Int))
                .or_else(|| self.easy.info_float(info).map(Value::Float))
                .or_else(|| {
                    let text = self.easy.info_string(info);
                    text.map(|text| Value::String(text.into()))
                }),
        };
        found.unwrap_or(Value::Bool(false))
    }

    /// `curl_getinfo()` without an option.
    fn all_info(&self) -> PhpArray {
        let mut all = PhpArray::new();
        for (key, constant) in INFO_ARRAY {
            let info = INFOS.iter().find(|(_, name)| name == constant);
            let value = info.map_or(Value::Bool(false), |&(info, _)| self.info(info));
            let value = match value {
                Value::Bool(false) if *key == "request_header" => continue,
                Value::Bool(false) if *key == "content_type" => Value::Null,
                Value::Bool(false) => Value::from(""),
                value => value,
            };
            all.insert(*key, value);
        }
        all
    }
}

impl EasyObject {
    /// Calls PHP's callback; `None` when it threw, or when an exception is
    /// already on its way.
    fn call(&self, callback: &Value, arguments: impl IntoIterator<Item = Value>) -> Option<Value> {
        if frames::is_throwing() {
            return None;
        }
        let handle = CurlHandle(self.this.upgrade()?).to_value();
        let arguments: Vec<_> = iter::once(handle).chain(arguments).collect();
        callable::call(callback, &arguments)
            .map_err(frames::throw)
            .ok()
    }

    /// The int a callback returned; `default` when it threw.
    fn call_for_int(
        &self,
        callback: &Value,
        arguments: impl IntoIterator<Item = Value>,
        default: i64,
    ) -> i64 {
        self.call(callback, arguments)
            .and_then(|result| int_value(&result).map_err(frames::throw).ok())
            .unwrap_or(default)
    }

    /// Writes to an [`Output`]: the number of bytes libcurl is told.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "libcurl gets PHP's int as a size_t, and refuses a wrong one"
    )]
    fn output(
        &self,
        cells: &EasyCells,
        (output, file): (Output, Option<Resource>),
        data: &[u8],
    ) -> usize {
        match output {
            Output::Ignore => data.len(),
            Output::Stdout => {
                let mut stdout = io::stdout().lock();
                let written = stdout.write_all(data).and_then(|()| stdout.flush());
                written.map_or(0, |()| data.len())
            }
            Output::Return => {
                cells.returned.borrow_mut().extend_from_slice(data);
                data.len()
            }
            Output::File => {
                let written = file.map(|file| stream::fwrite(&file, data));
                let written = written.and_then(|written| written.map_err(frames::throw).ok());
                written.flatten().unwrap_or(0) as usize
            }
            Output::User(callback) => {
                // PHP takes the data of a callback that threw as written
                let length = data.len() as i64;
                let data = Value::String(PhpString::from(data));
                self.call_for_int(&callback, [data], length) as usize
            }
        }
    }

    /// Runs the body of a callback with the handle held for this thread.
    fn in_callback<R>(&self, f: impl FnOnce(&EasyCells) -> R) -> R {
        let run = |cells: &EasyCells| {
            let _running = Running::start(&cells.callbacks);
            f(cells)
        };
        run(&self.cells.lock())
    }

    pub fn write(&self, data: &[u8]) -> usize {
        self.in_callback(|cells| {
            let handlers = cells.handlers.borrow().clone();
            self.output(cells, (handlers.body, handlers.body_file), data)
        })
    }

    pub fn header(&self, data: &[u8]) -> usize {
        self.in_callback(|cells| {
            let handlers = cells.handlers.borrow().clone();
            self.output(cells, (handlers.headers, handlers.header_file), data)
        })
    }

    /// Fills the buffer with the next bytes of the request body: how many,
    /// or one of `CURL_READFUNC_*`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss,
        reason = "libcurl gets PHP's int as a size_t, and refuses a wrong one"
    )]
    pub fn read(&self, buffer: &mut [u8]) -> usize {
        self.in_callback(|cells| {
            let Input { callback, file } = cells.handlers.borrow().input.clone();
            let length = buffer.len() as i64;
            let data = match (callback, file) {
                (Some(callback), file) => {
                    let file = file.map_or(Value::Null, Value::Resource);
                    match self.call(&callback, [file, Value::Int(length)]) {
                        Some(Value::String(data)) => Some(data),
                        Some(Value::Int(code)) => return code as usize,
                        _ => None,
                    }
                }
                (None, Some(file)) => stream::fread(&file, length)
                    .map_err(frames::throw)
                    .ok()
                    .flatten(),
                (None, None) => None,
            };
            let data = data.unwrap_or_default();
            for (to, from) in buffer.iter_mut().zip(data.as_bytes()) {
                *to = *from;
            }
            data.len().min(buffer.len())
        })
    }

    pub fn progress(&self, callback: Callback, numbers: [i64; 4]) -> c_int {
        self.in_callback(|cells| {
            let handlers = cells.handlers.borrow().clone();
            let function = if callback == Callback::Progress {
                handlers.progress
            } else {
                handlers.info
            };
            let Some(function) = function else {
                return 0;
            };
            let result = self.call_for_int(&function, numbers.map(Value::Int), 0);
            c_int::from(result != 0)
        })
    }

    pub fn debug(&self, kind: i64, data: &[u8]) {
        self.in_callback(|cells| {
            let handlers = cells.handlers.borrow().clone();
            match handlers.debug {
                Debug::User(callback) => {
                    let data = Value::String(PhpString::from(data));
                    self.call(&callback, [Value::Int(kind), data]);
                }
                Debug::Silent => {}
                Debug::Unset if handlers.keeps_request_header => {
                    if kind == CURLINFO_HEADER_OUT {
                        cells.request_header.replace(Some(PhpString::from(data)));
                    }
                }
                Debug::Unset => {
                    // What libcurl itself writes
                    let prefix: &[u8] = match kind {
                        CURLINFO_HEADER_IN => b"< ",
                        CURLINFO_HEADER_OUT => b"> ",
                        CURLINFO_DATA_IN
                        | CURLINFO_DATA_OUT
                        | CURLINFO_SSL_DATA_IN
                        | CURLINFO_SSL_DATA_OUT => return,
                        _ => b"* ",
                    };
                    if let Some(file) = handlers.stderr
                        && let Err(thrown) = stream::fwrite(&file, &[prefix, data].concat())
                    {
                        frames::throw(thrown);
                    }
                }
            }
        });
    }

    pub fn prereq(&self, [primary_ip, local_ip]: [&[u8]; 2], ports: [i64; 2]) -> c_int {
        self.in_callback(|cells| {
            let callback = cells.handlers.borrow().prereq.clone();
            let Some(callback) = callback else {
                return 0;
            };
            let addresses = [primary_ip, local_ip].map(|ip| Value::String(ip.into()));
            let arguments = addresses.into_iter().chain(ports.map(Value::Int));
            let class = match self.call(&callback, arguments) {
                None | Some(Value::Int(CURL_PREREQFUNC_OK)) => return 0,
                Some(Value::Int(CURL_PREREQFUNC_ABORT)) => return 1,
                Some(Value::Int(_)) => "ValueError",
                Some(_) => "TypeError",
            };
            let message = "The CURLOPT_PREREQFUNCTION callback must return either \
                CURL_PREREQFUNC_OK or CURL_PREREQFUNC_ABORT";
            frames::throw(Thrown::new(class, message, 0));
            0
        })
    }
}

impl Drop for EasyObject {
    fn drop(&mut self) {
        // The cleanup of the handle may still log, which must not reach an
        // object that is going away
        let cells = self.cells.get_mut();
        trampolines::remove_debug(&cells.easy);
        cells.easy.set_int(CURLOPT_VERBOSE, 0);
    }
}

impl fmt::Debug for EasyObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CurlHandle")
    }
}

impl PhpObject for EasyObject {
    fn class(&self) -> &'static str {
        "CurlHandle"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

/// The options PHP and the crate curl give a new handle.
fn set_defaults(easy: &Easy) {
    easy.set_int(CURLOPT_NOPROGRESS, 1);
    easy.set_int(CURLOPT_VERBOSE, 0);
    easy.set_int(CURLOPT_DNS_CACHE_TIMEOUT, 120);
    easy.set_int(CURLOPT_MAXREDIRS, 20);
    set_certificates(easy);
}

/// Names the system's CA certificates.
fn set_certificates(easy: &Easy) {
    let options = [CURLOPT_CAINFO, CURLOPT_CAPATH];
    for (option, path) in options.into_iter().zip(system_certificates()) {
        if let Some(path) = path {
            easy.set_string(option, Some(path));
        }
    }
}

/// The file and the directory of the system's CA certificates. PHP's libcurl
/// gets them when it is built; the bundled one knows none.
#[cfg(all(unix, not(target_vendor = "apple")))]
fn system_certificates() -> &'static [Option<CString>; 2] {
    use std::os::unix::ffi::OsStringExt as _;
    use std::sync::LazyLock;

    static FOUND: LazyLock<[Option<CString>; 2]> = LazyLock::new(|| {
        let found = openssl_probe::probe();
        [found.cert_file, found.cert_dir].map(|path| {
            let path = path.map(|path| path.into_os_string().into_vec());
            path.and_then(|path| CString::new(path).ok())
        })
    });
    &FOUND
}

#[cfg(not(all(unix, not(target_vendor = "apple"))))]
const fn system_certificates() -> &'static [Option<CString>; 2] {
    static NONE: [Option<CString>; 2] = [None, None];
    &NONE
}

/// `curl_init($url)`.
pub fn curl_init(url: Option<&PhpString>) -> Result<CurlHandle, Thrown> {
    let easy = Easy::new().ok_or_else(out_of_memory)?;
    set_defaults(&easy);
    let handle = CurlHandle::new(easy, Handlers::default(), None);
    if let Some(url) = url {
        handle.with(|cells| setopt::set_url(cells, url))?;
    }
    Ok(handle)
}

/// `curl_close($handle)`: nothing, as in PHP 8, but refused in a callback.
pub fn curl_close(handle: &CurlHandle) -> Result<(), Thrown> {
    if handle.with(EasyCells::is_in_callback) {
        let message = "curl_close(): Attempt to close cURL handle from a callback";
        return Err(Thrown::new("Error", message, 0));
    }
    Ok(())
}

/// `curl_reset($handle)`.
pub fn curl_reset(handle: &CurlHandle) -> Result<(), Thrown> {
    handle.with(|cells| {
        if cells.is_in_callback() {
            let message = "curl_reset(): Attempt to reset cURL handle from a callback";
            return Err(Thrown::new("Error", message, 0));
        }
        frames::run(|| cells.easy.reset())?;
        // Dropped after the borrow: a callback may own anything
        drop(cells.handlers.take());
        set_defaults(&cells.easy);
        handle.install();
        Ok(())
    })
}

/// `curl_copy_handle($handle)`, and `clone $handle`: `None` is PHP's false.
#[must_use]
pub fn curl_copy_handle(handle: &CurlHandle) -> Option<CurlHandle> {
    handle.with(|cells| {
        let easy = cells.easy.duplicate()?;
        let handlers = cells.handlers.borrow().clone();
        let copy = CurlHandle::new(easy, handlers, cells.private.borrow().clone());
        copy.adopt_hooks();
        Some(copy)
    })
}

/// `curl_exec($handle)`: the body with `CURLOPT_RETURNTRANSFER`, else true;
/// false after an error.
pub fn curl_exec(handle: &CurlHandle) -> Result<Value, Thrown> {
    handle.with(|cells| {
        frames::run(|| {
            cells.check_streams("curl_exec");
            if handle.is_idle(cells) {
                cells.easy.free_retired_lists();
            }
            cells.errno.set(0);
            cells.easy.clear_error();
            cells.returned.take();
            let code = cells.easy.perform();
            cells.errno.set(i64::from(code));
            if code != curl_sys::CURLE_OK {
                return Value::Bool(false);
            }
            cells.body().map_or(Value::Bool(true), Value::String)
        })
    })
}

/// `curl_multi_getcontent($handle)`: null without
/// `CURLOPT_RETURNTRANSFER`.
#[must_use]
pub fn curl_multi_getcontent(handle: &CurlHandle) -> Option<PhpString> {
    handle.with(EasyCells::body)
}

/// `curl_errno($handle)`.
#[must_use]
pub fn curl_errno(handle: &CurlHandle) -> i64 {
    handle.with(|cells| cells.errno.get())
}

/// `curl_error($handle)`.
#[must_use]
pub fn curl_error(handle: &CurlHandle) -> PhpString {
    handle.with(|cells| {
        let errno = cells.errno.get();
        if errno == 0 {
            return PhpString::default();
        }
        let text = cells.easy.error();
        if text.is_empty() {
            curl_strerror(errno)
        } else {
            PhpString::from(text)
        }
    })
}

/// `curl_strerror($error_code)`.
#[must_use]
pub fn curl_strerror(error_code: i64) -> PhpString {
    let code = error_code.try_into().unwrap_or(curl_sys::CURLcode::MAX);
    curl::Error::new(code).description().into()
}

/// `curl_pause($handle, $flags)`: a `CURLE_*` code.
pub fn curl_pause(handle: &CurlHandle, flags: i64) -> Result<i64, Thrown> {
    let flags = flags.try_into().unwrap_or(0);
    let code = handle.with(|cells| frames::run(|| cells.easy.pause(flags)))?;
    Ok(i64::from(code))
}

/// `curl_upkeep($handle)`.
pub fn curl_upkeep(handle: &CurlHandle) -> Result<bool, Thrown> {
    handle.with(|cells| {
        let code = frames::run(|| cells.easy.upkeep())?;
        cells.errno.set(i64::from(code));
        Ok(code == curl_sys::CURLE_OK)
    })
}

/// `curl_escape($handle, $string)`: `None` is PHP's false.
#[must_use]
pub fn curl_escape(handle: &CurlHandle, string: &PhpString) -> Option<PhpString> {
    let escaped = handle.with(|cells| cells.easy.escape(string.as_bytes()));
    escaped.map(PhpString::from)
}

/// `curl_unescape($handle, $string)`: `None` is PHP's false.
#[must_use]
pub fn curl_unescape(handle: &CurlHandle, string: &PhpString) -> Option<PhpString> {
    let plain = handle.with(|cells| cells.easy.unescape(string.as_bytes()));
    plain.map(PhpString::from)
}

/// `curl_getinfo($handle, $option)`; without an option, the array.
#[must_use]
pub fn curl_getinfo(handle: &CurlHandle, option: Option<i64>) -> Value {
    handle.with(|cells| {
        option.map_or_else(
            || Value::Array(cells.all_info()),
            |option| cells.info(option),
        )
    })
}

/// The keys of `curl_getinfo()`'s array and the constant of each, in order.
const INFO_ARRAY: &[(&str, &str)] = &[
    ("url", "CURLINFO_EFFECTIVE_URL"),
    ("content_type", "CURLINFO_CONTENT_TYPE"),
    ("http_code", "CURLINFO_HTTP_CODE"),
    ("header_size", "CURLINFO_HEADER_SIZE"),
    ("request_size", "CURLINFO_REQUEST_SIZE"),
    ("filetime", "CURLINFO_FILETIME"),
    ("ssl_verify_result", "CURLINFO_SSL_VERIFYRESULT"),
    ("redirect_count", "CURLINFO_REDIRECT_COUNT"),
    ("total_time", "CURLINFO_TOTAL_TIME"),
    ("namelookup_time", "CURLINFO_NAMELOOKUP_TIME"),
    ("connect_time", "CURLINFO_CONNECT_TIME"),
    ("pretransfer_time", "CURLINFO_PRETRANSFER_TIME"),
    ("size_upload", "CURLINFO_SIZE_UPLOAD"),
    ("size_download", "CURLINFO_SIZE_DOWNLOAD"),
    ("speed_download", "CURLINFO_SPEED_DOWNLOAD"),
    ("speed_upload", "CURLINFO_SPEED_UPLOAD"),
    (
        "download_content_length",
        "CURLINFO_CONTENT_LENGTH_DOWNLOAD",
    ),
    ("upload_content_length", "CURLINFO_CONTENT_LENGTH_UPLOAD"),
    ("starttransfer_time", "CURLINFO_STARTTRANSFER_TIME"),
    ("redirect_time", "CURLINFO_REDIRECT_TIME"),
    ("redirect_url", "CURLINFO_REDIRECT_URL"),
    ("primary_ip", "CURLINFO_PRIMARY_IP"),
    ("certinfo", "CURLINFO_CERTINFO"),
    ("primary_port", "CURLINFO_PRIMARY_PORT"),
    ("local_ip", "CURLINFO_LOCAL_IP"),
    ("local_port", "CURLINFO_LOCAL_PORT"),
    ("http_version", "CURLINFO_HTTP_VERSION"),
    ("protocol", "CURLINFO_PROTOCOL"),
    ("ssl_verifyresult", "CURLINFO_PROXY_SSL_VERIFYRESULT"),
    ("scheme", "CURLINFO_SCHEME"),
    ("appconnect_time_us", "CURLINFO_APPCONNECT_TIME_T"),
    ("connect_time_us", "CURLINFO_CONNECT_TIME_T"),
    ("namelookup_time_us", "CURLINFO_NAMELOOKUP_TIME_T"),
    ("pretransfer_time_us", "CURLINFO_PRETRANSFER_TIME_T"),
    ("redirect_time_us", "CURLINFO_REDIRECT_TIME_T"),
    ("starttransfer_time_us", "CURLINFO_STARTTRANSFER_TIME_T"),
    ("posttransfer_time_us", "CURLINFO_POSTTRANSFER_TIME_T"),
    ("total_time_us", "CURLINFO_TOTAL_TIME_T"),
    ("request_header", "CURLINFO_HEADER_OUT"),
    ("effective_method", "CURLINFO_EFFECTIVE_METHOD"),
    ("capath", "CURLINFO_CAPATH"),
    ("cainfo", "CURLINFO_CAINFO"),
];

/// `CURLINFO_CERTINFO`: an array of `name => value` for each certificate.
fn certificates(certificates: Vec<Vec<Vec<u8>>>) -> Value {
    let certificates = certificates.into_iter().map(|lines| {
        let mut fields = PhpArray::new();
        for line in lines {
            if let Some(at) = line.iter().position(|&b| b == b':') {
                let name = PhpString::from(&line[..at]);
                fields.insert(name, Value::String(line[at + 1..].into()));
            }
        }
        Value::Array(fields)
    });
    Value::Array(PhpArray::list(certificates))
}

#[cfg(test)]
mod tests {
    use super::certificates;
    use crate::value::{Key, PhpArray, Value};

    /// As PHP gives libcurl's lines for a server's certificate: the name ends
    /// at the first colon.
    #[test]
    fn certificate_fields() {
        let lines = [
            "Subject:CN = localhost",
            "Start date:Dec 19 02:40:11 2026 GMT",
        ];
        let lines = lines.map(|line| line.as_bytes().to_vec());
        let Value::Array(chain) = certificates(vec![lines.to_vec()]) else {
            panic!("no array");
        };
        let mut fields = PhpArray::new();
        fields.insert("Subject", Value::from("CN = localhost"));
        fields.insert("Start date", Value::from("Dec 19 02:40:11 2026 GMT"));
        let certificate = chain.get(&Key::Int(0)).unwrap();
        assert!(certificate.identical(&Value::Array(fields)));
    }
}
