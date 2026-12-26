//! Stream resources: `fopen()` on `php://memory`, `php://temp`, `data:`
//! URIs (RFC 2397) and files, `tmpfile()`, and the stream functions
//! `fread()`, `fwrite()`, `fseek()`, `ftell()`, `rewind()`, `feof()`,
//! `fflush()`, `fstat()`, `fclose()`, `stream_get_contents()`,
//! `stream_get_meta_data()`, `stream_get_line()`, `stream_set_timeout()`,
//! `stream_set_blocking()`, `is_resource()` and `get_resource_type()`,
//! and contexts (`stream_context_create()`,
//! `stream_context_get_default()`, `stream_context_set_option()`,
//! `stream_context_set_options()`, `stream_context_get_options()`). A
//! stream, and a context, is a [`Value::Resource`]. User wrappers are in
//! [`crate::value::stream_wrapper`].
//!
//! Each function answers what PHP 8.4.27 answers in the oracle
//! (tests/data/streams.json, `oracle/recorders/php_value_streams.php`),
//! including the warnings and notices it raises. These go to the error
//! handler ([`crate::value::error_handler`]), and what it throws is the
//! function's [`Thrown`]; they are also kept per thread for
//! [`take_warnings()`], handled or not. The handler runs when the function
//! is done with the stream, so it may use the stream. [`fopen()`] cannot
//! say what a handler throws, so its errors only go to the list:
//! [`fopen_with_context()`] calls the handler. A closed stream gives PHP's
//! `TypeError` ("supplied resource is not a valid stream resource") as a
//! [`Thrown`].
//!
//! Not copied: PHP's read buffer (so `unread_bytes` is always 0, and a
//! file another process changes is read as it is now), `php://temp`
//! moving to a file past its memory limit (not visible to these
//! functions), context parameters, filters, other wrappers (`php://stdin`,
//! `http://` and others are refused with [`Unsupported`]) and resource
//! ids as PHP numbers them: ids here count up from 4 in each process (PHP
//! CLI gives 1 to 3 to `STDIN`, `STDOUT` and `STDERR`), and other
//! resources PHP opens are not counted.
//!
//! A wrapper this module does not have may come from another crate: a
//! [`CustomStream`] ([`Resource::custom()`]) answers the stream functions
//! for its stream, and [`register_url_opener()`] or
//! [`register_context_opener()`] gives `fopen()` the URLs of a scheme
//! (PHP's `http://` wrapper: the module `http_stream`). Such
//! streams answer as their crate says; this module only hands them the
//! calls.
//!
//! Upstream: none

use std::cell::{OnceCell, RefCell};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};
use std::{env, fmt, mem, process, str};

use crate::value::array::{Key, PhpArray};
use crate::value::dateparse::Unsupported;
use crate::value::error_handler::{self, ErrorLevel};
use crate::value::stream_wrapper::{self, Answer, Located, MethodError, UserStream, undefined};
use crate::value::string::PhpString;
use crate::value::value::{Thrown, Value};
use crate::value::{base64, path, url};

/// PHP's chunk size, which its read error messages name.
pub(crate) const CHUNK: usize = 8192;

/// A PHP resource. Clones are the same resource (`===`), as copies of a
/// PHP resource value are.
#[derive(Clone)]
#[expect(
    clippy::disallowed_types,
    reason = "a PHP resource is a handle: every copy of the value refers to the same stream"
)]
pub struct Resource(Arc<Inner>);

/// What a call takes out of the resource, so that it is not locked while
/// the code of a wrapper runs.
#[expect(
    clippy::disallowed_types,
    reason = "a wrapper may use the stream it runs for, so the resource cannot own it alone"
)]
type Shared<T> = Arc<T>;

struct Inner {
    id: i64,
    /// `None` once closed, and for a context. Locked for a moment at a
    /// time, never while the code of a wrapper runs.
    stream: Mutex<Option<Stream>>,
    /// Held by the thread that uses the stream.
    gate: Gate,
    /// The options of a context resource.
    context: Option<Mutex<PhpArray>>,
}

static NEXT_ID: AtomicI64 = AtomicI64::new(4);

thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// What the running stream function raised, for the error handler once
    /// the function is done; `None` outside one.
    static PENDING: RefCell<Option<Vec<(ErrorLevel, String)>>> = const { RefCell::new(None) };
    static DEFAULT_CONTEXT: OnceCell<Resource> = const { OnceCell::new() };
}

/// The warnings and notices the stream functions raised on this thread
/// since the last call, oldest first, also those an error handler handled.
pub fn take_warnings() -> Vec<String> {
    WARNINGS.with_borrow_mut(mem::take)
}

/// Keeps `message` for [`take_warnings()`] and no error handler.
pub(crate) fn list_only(message: String) {
    WARNINGS.with_borrow_mut(|w| w.push(message));
}

fn raise_later(level: ErrorLevel, message: String) {
    PENDING.with_borrow_mut(|pending| {
        if let Some(pending) = pending {
            pending.push((level, message.clone()));
        }
    });
    list_only(message);
}

fn warn(message: String) {
    raise_later(ErrorLevel::Warning, message);
}

fn notice(message: String) {
    raise_later(ErrorLevel::Notice, message);
}

/// Raises an error at once.
pub(crate) fn raise(level: ErrorLevel, message: String) -> Result<(), Thrown> {
    list_only(message.clone());
    error_handler::trigger(level, message)
}

/// Runs a stream function, then gives what it raised to the error handler in
/// order until that throws. What it raised came before what it threw, so a throw
/// of the handler wins.
fn delivering<T, E: From<Thrown>>(f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    let outer = PENDING.replace(Some(Vec::new()));
    let result = f();
    let raised = PENDING.replace(outer).unwrap_or_default();
    for (level, message) in raised {
        error_handler::trigger(level, message)?;
    }
    result
}

/// Why a function that opens a name gave no result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamError {
    /// PHP's answer is not known here.
    Unsupported(Unsupported),
    /// What PHP throws: from an error handler or a user wrapper, or the
    /// function's own error.
    Thrown(Thrown),
}

impl From<Thrown> for StreamError {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

impl From<Unsupported> for StreamError {
    fn from(unsupported: Unsupported) -> Self {
        Self::Unsupported(unsupported)
    }
}

/// What a stream may do, from its mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
    ReadWrite,
    /// `a`: writes go to the end.
    Append,
    /// `a+`.
    ReadAppend,
}

impl Access {
    const fn readable(self) -> bool {
        matches!(self, Self::Read | Self::ReadWrite | Self::ReadAppend)
    }

    const fn writable(self) -> bool {
        !matches!(self, Self::Read)
    }

    const fn appends(self) -> bool {
        matches!(self, Self::Append | Self::ReadAppend)
    }
}

/// Where the bytes are.
enum Backing {
    /// `php://memory`, `php://temp` and `data:`.
    Memory(Vec<u8>),
    File(File),
    /// A stream another crate implements ([`CustomStream`]).
    Custom(Shared<Mutex<dyn CustomStream>>),
    /// A stream of a registered user wrapper.
    User(Shared<UserStream>),
}

/// Lets one thread at a time use a stream, and that thread again while the
/// wrapper or an error handler runs for it.
#[derive(Default)]
struct Gate {
    /// The thread inside, and how many of its calls are.
    inside: Mutex<Option<(ThreadId, usize)>>,
    left: Condvar,
}

/// A call inside a [`Gate`].
struct Pass<'a> {
    gate: &'a Gate,
    /// Whether the call was made inside another one on the same stream.
    nested: bool,
}

impl Gate {
    #[expect(
        clippy::disallowed_methods,
        reason = "each edit leaves the count whole, so a poisoned lock holds the right one"
    )]
    fn inside(&self) -> MutexGuard<'_, Option<(ThreadId, usize)>> {
        self.inside.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until no other thread uses the stream.
    #[expect(
        clippy::disallowed_methods,
        reason = "each edit leaves the count whole, so a poisoned lock holds the right one"
    )]
    fn enter(&self) -> Pass<'_> {
        let this = thread::current().id();
        let mut inside = self
            .left
            .wait_while(self.inside(), |inside| {
                inside.is_some_and(|(thread, _)| thread != this)
            })
            .unwrap_or_else(PoisonError::into_inner);
        let calls = inside.map_or(0, |(_, calls)| calls);
        *inside = Some((this, calls + 1));
        drop(inside);
        Pass {
            gate: self,
            nested: calls > 0,
        }
    }
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        let mut inside = self.gate.inside();
        *inside = inside
            .filter(|&(_, calls)| calls > 1)
            .map(|(thread, calls)| (thread, calls - 1));
        drop(inside);
        self.gate.left.notify_one();
    }
}

/// A stream whose wrapper another crate implements (PHP's `http://`
/// wrapper, a user stream wrapper): the stream functions hand it their
/// calls, and it answers as its wrapper does in PHP, warnings included
/// (see [`warn_custom()`]). This module claims nothing about its answers.
///
/// A method has the stream to itself: using the resource it runs for throws
/// a `LogicException` at once. A [`crate::value::stream_wrapper`] may use it.
pub trait CustomStream: Send {
    /// `fread($stream, $length)`, `length` > 0: `Ok(None)` for PHP's
    /// `false`.
    ///
    /// # Errors
    ///
    /// What the wrapper throws.
    fn read(&mut self, length: usize) -> Result<Option<Vec<u8>>, Thrown>;

    /// `fwrite($stream, $data)`, `data` not empty: the bytes written,
    /// `Ok(None)` for PHP's `false`.
    ///
    /// # Errors
    ///
    /// What the wrapper throws.
    fn write(&mut self, data: &[u8]) -> Result<Option<i64>, Thrown>;

    /// `feof($stream)`.
    ///
    /// # Errors
    ///
    /// What the wrapper throws.
    fn eof(&mut self) -> Result<bool, Thrown>;

    /// `ftell($stream)`: `None` for PHP's `false`.
    fn tell(&mut self) -> Option<i64>;

    /// `fseek($stream, $offset, $whence)`: 0, or -1 when it fails.
    ///
    /// # Errors
    ///
    /// What the wrapper throws.
    fn seek(&mut self, offset: i64, whence: i64) -> Result<i64, Thrown>;

    /// [`Self::seek()`] for the function `function` (`fseek`, `rewind`, or
    /// `stream_get_contents` for its offset), which PHP's warnings name.
    ///
    /// # Errors
    ///
    /// What the wrapper throws.
    fn seek_for(&mut self, function: &str, offset: i64, whence: i64) -> Result<i64, Thrown> {
        let _ = function;
        self.seek(offset, whence)
    }

    /// `stream_get_contents($stream, $length)` from the current position:
    /// `length` `None` reads to the end. `Ok(None)` for PHP's `false`.
    ///
    /// # Errors
    ///
    /// What the wrapper throws.
    fn contents(&mut self, length: Option<usize>) -> Result<Option<Vec<u8>>, Thrown>;

    /// `stream_get_meta_data($stream)`.
    fn meta_data(&mut self) -> PhpArray;

    /// `fflush($stream)`.
    ///
    /// # Errors
    ///
    /// A `LogicException` unless the implementation answers it.
    fn flush(&mut self) -> Result<bool, Thrown> {
        Err(unanswered("fflush"))
    }

    /// `fstat($stream)`: `Ok(None)` for PHP's `false`.
    ///
    /// # Errors
    ///
    /// A `LogicException` unless the implementation answers it.
    fn stat(&mut self) -> Result<Option<PhpArray>, Thrown> {
        Err(unanswered("fstat"))
    }

    /// `stream_get_line($stream, $length, $ending)`: `Ok(None)` for PHP's
    /// `false`. [`find_line()`] has PHP's rules for buffered bytes.
    ///
    /// # Errors
    ///
    /// What the wrapper throws, or a `LogicException` unless the
    /// implementation answers it.
    fn line(&mut self, length: usize, ending: &[u8]) -> Result<Option<Vec<u8>>, Thrown> {
        let _ = (length, ending);
        Err(unanswered("stream_get_line"))
    }

    /// `fgets($stream, $length)`: a line with its `"\n"`, of at most `max`
    /// bytes (`None` without limit); `None` for PHP's `false`.
    ///
    /// # Errors
    ///
    /// What the wrapper throws, or a `LogicException` unless the
    /// implementation answers it.
    fn gets(&mut self, max: Option<usize>) -> Result<Option<Vec<u8>>, Thrown> {
        let _ = max;
        Err(unanswered("fgets"))
    }

    /// `stream_set_timeout($stream, ...)`: how long a read waits, `None`
    /// without limit.
    ///
    /// # Errors
    ///
    /// A `LogicException` unless the implementation answers it.
    fn set_timeout(&mut self, timeout: Option<Duration>) -> Result<bool, Thrown> {
        let _ = timeout;
        Err(unanswered("stream_set_timeout"))
    }

    /// `stream_set_blocking($stream, $enable)`.
    ///
    /// # Errors
    ///
    /// A `LogicException` unless the implementation answers it.
    fn set_blocking(&mut self, enable: bool) -> Result<bool, Thrown> {
        let _ = enable;
        Err(unanswered("stream_set_blocking"))
    }

    /// Whether a read would not wait, for [`stream_select()`], which waits
    /// up to `timeout` for that (`None` without limit).
    ///
    /// # Errors
    ///
    /// A `LogicException` unless the implementation answers it.
    fn readable(&mut self, timeout: Option<Duration>) -> Result<bool, Thrown> {
        let _ = timeout;
        Err(unanswered("stream_select"))
    }

    /// `fclose($stream)`: the wrapper's last call.
    fn close(&mut self) {}
}

fn unanswered(function: &str) -> Thrown {
    Thrown::new(
        "LogicException",
        format!("{function}(): this custom stream does not answer it"),
        0,
    )
}

/// Raises a warning from a [`CustomStream`] or a [`UrlOpener`]: it goes
/// where the stream functions' own go (the error handler and
/// [`take_warnings()`]).
pub fn warn_custom(message: String) {
    warn(message);
}

/// [`warn_custom()`] for a notice.
pub fn notice_custom(message: String) {
    notice(message);
}

/// What opens a URL of a scheme this module has no wrapper for
/// ([`register_url_opener()`]): `Ok(None)` for PHP's `false` (with its
/// warnings raised by [`warn_custom()`]).
pub type UrlOpener = fn(url: &[u8], mode: &[u8]) -> Result<Option<Resource>, Unsupported>;

/// A [`UrlOpener`] that also gets the context of the call, for
/// [`register_context_opener()`]: `None` when the call has none.
pub type ContextOpener = fn(
    url: &[u8],
    mode: &[u8],
    context: Option<&Resource>,
) -> Result<Option<Resource>, StreamError>;

#[derive(Clone, Copy)]
enum Opener {
    Url(UrlOpener),
    Context(ContextOpener),
}

impl Opener {
    fn open(
        self,
        url: &[u8],
        mode: &[u8],
        context: Option<&Resource>,
    ) -> Result<Option<Resource>, StreamError> {
        match self {
            Self::Url(opener) => Ok(opener(url, mode)?),
            Self::Context(opener) => opener(url, mode, context),
        }
    }
}

static URL_OPENERS: Mutex<Vec<(String, Opener)>> = Mutex::new(Vec::new());

#[expect(
    clippy::disallowed_methods,
    reason = "the list is whole between pushes and retains, so a poisoned lock holds a usable list"
)]
fn url_openers() -> MutexGuard<'static, Vec<(String, Opener)>> {
    URL_OPENERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Makes `fopen()` give a URL of `scheme` (`https`, case ignored) to
/// `opener`: a wrapper PHP has built in that this module does not have,
/// supplied by a crate that has it. A later registration of the same
/// scheme replaces the earlier one.
pub fn register_url_opener(scheme: &str, opener: UrlOpener) {
    register_opener(scheme, Opener::Url(opener));
}

/// [`register_url_opener()`] for an opener that gets the context too.
pub fn register_context_opener(scheme: &str, opener: ContextOpener) {
    register_opener(scheme, Opener::Context(opener));
}

fn register_opener(scheme: &str, opener: Opener) {
    let mut openers = url_openers();
    openers.retain(|(s, _)| !s.eq_ignore_ascii_case(scheme));
    openers.push((scheme.to_ascii_lowercase(), opener));
}

/// The opener registered for the scheme of `url`.
fn url_opener(url: &[u8]) -> Option<Opener> {
    let end = url.iter().position(|&b| b == b':')?;
    let scheme = str::from_utf8(&url[..end]).ok()?;
    url_openers()
        .iter()
        .find(|(s, _)| s.eq_ignore_ascii_case(scheme))
        .map(|&(_, opener)| opener)
}

/// The kind of stream, for `stream_get_meta_data()`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Memory,
    Temp,
    /// `data:`, with its media type and parameters (in order) and whether
    /// it was base64.
    Data {
        mediatype: Option<String>,
        parameters: Vec<(String, String)>,
        base64: bool,
    },
    File,
    /// A [`CustomStream`] or a user wrapper's.
    Custom,
}

struct Stream {
    backing: Backing,
    kind: Kind,
    access: Access,
    /// The mode `stream_get_meta_data()` shows.
    mode: String,
    uri: String,
    /// `ftell()`; -1 after a failed seek on a memory stream (`ftell()`
    /// then gives false).
    position: i64,
    eof: bool,
    /// The file `tmpfile()` made, removed on close.
    temporary: Option<PathBuf>,
    /// The options of the stream's context, by wrapper name then option
    /// name. PHP gives a stream a context when an option is first set.
    context: PhpArray,
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Some(path) = self.temporary.take() {
            // Close the file before removing it (Windows needs that).
            self.backing = Backing::Memory(Vec::new());
            let _ = fs::remove_file(path);
        }
    }
}

impl Stream {
    fn new(backing: Backing, kind: Kind, access: Access, mode: &str, uri: &str) -> Self {
        Self {
            backing,
            kind,
            access,
            mode: mode.to_owned(),
            uri: uri.to_owned(),
            position: 0,
            eof: false,
            temporary: None,
            context: PhpArray::new(),
        }
    }

    fn size(&mut self) -> i64 {
        match &mut self.backing {
            Backing::Memory(data) => i64::try_from(data.len()).unwrap_or(i64::MAX),
            Backing::File(file) => file
                .metadata()
                .map_or(0, |m| i64::try_from(m.len()).unwrap_or(i64::MAX)),
            Backing::Custom(_) | Backing::User(_) => 0,
        }
    }

    /// `stream_get_line()`: `None` for PHP's `false`.
    fn line(&mut self, length: usize, ending: &[u8]) -> Option<Vec<u8>> {
        if !self.access.readable() {
            return None;
        }
        let start = self.position;
        let mut rest = Vec::new();
        let (line, ending, at_end) = loop {
            if let Some((line, ending)) = find_line(&rest, length, ending) {
                break (line, ending, false);
            }
            let more = self.read(CHUNK)?;
            if more.is_empty() {
                break (rest.len(), 0, true);
            }
            rest.extend(more);
        };
        self.position = start.saturating_add(i64::try_from(line + ending).unwrap_or(i64::MAX));
        // A `php://temp` or `data:` stream is at its end as soon as its last
        // byte is read, the others when a read finds nothing.
        self.eof = match self.kind {
            Kind::Temp | Kind::Data { .. } => self.position >= self.size(),
            Kind::Memory | Kind::File | Kind::Custom => at_end,
        };
        rest.truncate(line);
        (line > 0 || !at_end).then_some(rest)
    }

    /// `fgets()`: `None` for PHP's `false`.
    fn gets(&mut self, max: Option<usize>) -> Option<Vec<u8>> {
        // `fgets($stream, 1)` reads nothing and is false.
        if !self.access.readable() || max == Some(0) {
            return None;
        }
        let start = self.position;
        let mut rest = Vec::new();
        let (line, at_end) = loop {
            if let Some(line) = find_gets(&rest, max) {
                break (line, false);
            }
            let more = self.read(CHUNK)?;
            if more.is_empty() {
                break (rest.len(), true);
            }
            rest.extend(more);
        };
        self.position = start.saturating_add(i64::try_from(line).unwrap_or(i64::MAX));
        // As for `stream_get_line()`.
        self.eof = match self.kind {
            Kind::Temp | Kind::Data { .. } => self.position >= self.size(),
            Kind::Memory | Kind::File | Kind::Custom => at_end,
        };
        rest.truncate(line);
        (line > 0 || !at_end).then_some(rest)
    }

    /// Reads up to `length` bytes: `None` when the stream cannot be read
    /// (a file opened for writing only).
    fn read(&mut self, length: usize) -> Option<Vec<u8>> {
        let start = u64::try_from(self.position.max(0)).unwrap_or(0);
        let out = match &mut self.backing {
            Backing::Memory(data) => {
                let start = usize::try_from(start).unwrap_or(usize::MAX).min(data.len());
                let end = start.saturating_add(length).min(data.len());
                data[start..end].to_vec()
            }
            Backing::File(file) => {
                if !self.access.readable() {
                    return None;
                }
                let mut out = Vec::new();
                if file.seek(SeekFrom::Start(start)).is_ok() {
                    let _ = file
                        .take(u64::try_from(length).unwrap_or(u64::MAX))
                        .read_to_end(&mut out);
                }
                out
            }
            Backing::Custom(_) | Backing::User(_) => return None,
        };
        if out.len() < length {
            self.eof = true;
        }
        self.position += i64::try_from(out.len()).unwrap_or(0);
        Some(out)
    }

    /// Writes at the position (or at the end in append mode): `false`
    /// when the stream cannot be written.
    fn write(&mut self, bytes: &[u8]) -> bool {
        if !self.access.writable() {
            return false;
        }
        let appends = self.access.appends();
        let at = usize::try_from(self.position.max(0)).unwrap_or(usize::MAX);
        match &mut self.backing {
            Backing::Memory(data) => {
                if appends {
                    data.extend_from_slice(bytes);
                } else {
                    if data.len() < at {
                        data.resize(at, 0);
                    }
                    let end = at + bytes.len();
                    if data.len() < end {
                        data.resize(end, 0);
                    }
                    data[at..end].copy_from_slice(bytes);
                }
            }
            Backing::File(file) => {
                let to = if appends {
                    SeekFrom::End(0)
                } else {
                    SeekFrom::Start(at as u64)
                };
                if file.seek(to).is_err() || file.write_all(bytes).is_err() {
                    return false;
                }
            }
            Backing::Custom(_) | Backing::User(_) => return false,
        }
        let written = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
        let from = if appends {
            self.position
        } else {
            i64::try_from(at).unwrap_or(i64::MAX)
        };
        self.position = from.saturating_add(written);
        true
    }

    /// `fseek()`: 0, or -1 for a position before the start. On a
    /// memory stream (`php://memory`, `php://temp`, `data:`) PHP 8.4
    /// marks the position unknown (`ftell()` false, reads from the start)
    /// after a failed `SEEK_END`, and on `php://memory` also after a
    /// failed `SEEK_CUR`; a `SEEK_CUR` from that state lands on
    /// `PHP_INT_MAX`. A failed `SEEK_SET`, and any failed seek on a file,
    /// leaves the position as it was.
    fn seek(&mut self, offset: i64, whence: i64) -> i64 {
        let memory = matches!(self.backing, Backing::Memory(_));
        let target = match whence {
            SEEK_SET => Some(offset),
            SEEK_CUR if memory && self.position < 0 => Some(i64::MAX),
            SEEK_CUR => self.position.checked_add(offset),
            SEEK_END => self.size().checked_add(offset),
            _ => None,
        };
        match target {
            Some(target) if target >= 0 => {
                self.position = target;
                self.eof = false;
                0
            }
            _ => {
                let unknown = match whence {
                    SEEK_END => memory,
                    SEEK_CUR => self.kind == Kind::Memory,
                    _ => false,
                };
                if unknown {
                    self.position = -1;
                }
                -1
            }
        }
    }

    /// `fstat()`.
    fn stat(&self) -> Result<Option<PhpArray>, Thrown> {
        match &self.backing {
            Backing::Memory(data) => {
                let size = i64::try_from(data.len()).unwrap_or(i64::MAX);
                let writable = self.access.writable() || matches!(self.kind, Kind::Data { .. });
                let mode = if writable { 0o100_666 } else { 0o100_444 };
                Ok(Some(stream_wrapper::stat_array([
                    12, 0, mode, 1, 0, 0, -1, size, 0, 0, 0, -1, -1,
                ])))
            }
            Backing::File(file) => file_stat(file),
            Backing::Custom(_) | Backing::User(_) => Err(unanswered("fstat")),
        }
    }

    fn meta_data(&self) -> PhpArray {
        let mut meta = PhpArray::new();
        let stdio = |meta: &mut PhpArray| {
            meta.insert("timed_out", false.into());
            meta.insert("blocked", true.into());
            meta.insert("eof", self.eof.into());
        };
        let (wrapper, stream_type) = match &self.kind {
            Kind::Memory => {
                stdio(&mut meta);
                ("PHP", "MEMORY")
            }
            Kind::Temp => ("PHP", "TEMP"),
            Kind::Data {
                mediatype,
                parameters,
                base64,
            } => {
                if let Some(mediatype) = mediatype {
                    meta.insert("mediatype", mediatype.as_str().into());
                }
                for (name, value) in parameters {
                    meta.insert(name.as_str(), value.as_str().into());
                }
                meta.insert("base64", (*base64).into());
                ("RFC2397", "RFC2397")
            }
            Kind::File => {
                stdio(&mut meta);
                ("plainfile", "STDIO")
            }
            Kind::Custom => ("", ""),
        };
        meta.insert("wrapper_type", wrapper.into());
        meta.insert("stream_type", stream_type.into());
        meta.insert("mode", self.mode.as_str().into());
        meta.insert("unread_bytes", 0.into());
        meta.insert("seekable", true.into());
        meta.insert("uri", self.uri.as_str().into());
        meta
    }
}

/// `fstat()` of a file.
#[cfg(unix)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the version for other systems answers an error"
)]
fn file_stat(file: &File) -> Result<Option<PhpArray>, Thrown> {
    use std::os::unix::fs::MetadataExt;

    Ok(file.metadata().ok().map(|m| {
        stream_wrapper::stat_array([
            m.dev().cast_signed(),
            m.ino().cast_signed(),
            m.mode().into(),
            m.nlink().cast_signed(),
            m.uid().into(),
            m.gid().into(),
            m.rdev().cast_signed(),
            m.size().cast_signed(),
            m.atime(),
            m.mtime(),
            m.ctime(),
            m.blksize().cast_signed(),
            m.blocks().cast_signed(),
        ])
    }))
}

/// `fstat()` of a file: PHP's answers are recorded on Linux only.
#[cfg(not(unix))]
fn file_stat(_file: &File) -> Result<Option<PhpArray>, Thrown> {
    Err(Thrown::new(
        "LogicException",
        "fstat(): a file's answer is only known on Unix",
        0,
    ))
}

/// `SEEK_SET`.
pub const SEEK_SET: i64 = 0;
/// `SEEK_CUR`.
pub const SEEK_CUR: i64 = 1;
/// `SEEK_END`.
pub const SEEK_END: i64 = 2;

impl Resource {
    #[expect(
        clippy::disallowed_types,
        reason = "a PHP resource is a handle: every copy of the value refers to the same stream"
    )]
    fn new(stream: Stream) -> Self {
        Self(Arc::new(Inner {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            stream: Mutex::new(Some(stream)),
            gate: Gate::default(),
            context: None,
        }))
    }

    /// A context resource.
    #[expect(
        clippy::disallowed_types,
        reason = "a PHP resource is a handle: every copy of the value refers to the same context"
    )]
    fn new_context(options: PhpArray) -> Self {
        Self(Arc::new(Inner {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            stream: Mutex::new(None),
            gate: Gate::default(),
            context: Some(Mutex::new(options)),
        }))
    }

    /// The options of a context resource.
    #[expect(
        clippy::disallowed_methods,
        reason = "each edit leaves the options whole, so a poisoned lock holds usable ones"
    )]
    fn context_options(&self) -> Option<MutexGuard<'_, PhpArray>> {
        let options = self.0.context.as_ref()?;
        Some(options.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// A stream resource on `stream`, which answers the stream functions.
    pub fn custom(stream: impl CustomStream + 'static) -> Self {
        Self::new(Stream::new(
            Backing::Custom(Shared::new(Mutex::new(stream))),
            Kind::Custom,
            Access::ReadWrite,
            "",
            "",
        ))
    }

    /// `(int) $resource`.
    pub fn id(&self) -> i64 {
        self.0.id
    }

    /// Whether `self` and `other` are the same resource (`===`).
    #[expect(
        clippy::disallowed_types,
        reason = "a PHP resource is a handle: every copy of the value refers to the same stream"
    )]
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "each call leaves the stream whole before it can panic, so a poisoned lock holds a usable stream"
    )]
    fn lock(&self) -> MutexGuard<'_, Option<Stream>> {
        self.0.stream.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the resource is still open (`is_resource()`).
    pub fn is_open(&self) -> bool {
        self.0.context.is_some() || self.lock().is_some()
    }

    /// `get_resource_type()`: "stream" or "stream-context", or "Unknown"
    /// once closed.
    pub fn resource_type(&self) -> &'static str {
        if self.0.context.is_some() {
            "stream-context"
        } else if self.is_open() {
            "stream"
        } else {
            "Unknown"
        }
    }

    /// `gettype()`: "resource", or "resource (closed)".
    pub fn type_name(&self) -> &'static str {
        if self.is_open() {
            "resource"
        } else {
            "resource (closed)"
        }
    }

    /// `get_debug_type()`: "resource (stream)", "resource
    /// (stream-context)" or "resource (closed)".
    pub fn debug_type(&self) -> &'static str {
        if self.0.context.is_some() {
            "resource (stream-context)"
        } else if self.is_open() {
            "resource (stream)"
        } else {
            "resource (closed)"
        }
    }

    /// Runs `custom` on a [`CustomStream`], `user` on a user wrapper's or
    /// `f` on another open stream, or gives `function`'s `TypeError`; then
    /// gives what was raised to the error handler.
    fn dispatch<T>(
        &self,
        function: &str,
        custom: impl FnOnce(&mut dyn CustomStream) -> Result<T, Thrown>,
        user: impl FnOnce(&UserStream) -> Result<T, Thrown>,
        f: impl FnOnce(&mut Stream) -> Result<T, Thrown>,
    ) -> Result<T, Thrown> {
        delivering(|| {
            let pass = self.0.gate.enter();
            let wrapped = match self.lock().as_mut() {
                None => return Err(not_a_stream(function)),
                Some(stream) => match &stream.backing {
                    Backing::Custom(stream) => Wrapped::Custom(stream.clone()),
                    Backing::User(stream) => Wrapped::User(stream.clone()),
                    Backing::Memory(_) | Backing::File(_) => return f(stream),
                },
            };
            match wrapped {
                Wrapped::Custom(_) if pass.nested => Err(busy(function)),
                Wrapped::Custom(stream) => custom(&mut *lock_custom(&stream)),
                Wrapped::User(stream) => user(&stream),
            }
        })
    }

    /// Runs `f` on the open stream, or gives `function`'s `TypeError`.
    fn with<T>(&self, function: &str, f: impl FnOnce(&mut Stream) -> T) -> Result<T, Thrown> {
        match self.lock().as_mut() {
            Some(stream) => Ok(f(stream)),
            None => Err(not_a_stream(function)),
        }
    }
}

/// A stream whose wrapper is not in this module, taken out of its resource.
enum Wrapped {
    Custom(Shared<Mutex<dyn CustomStream>>),
    User(Shared<UserStream>),
}

#[expect(
    clippy::disallowed_methods,
    reason = "what a custom stream is after a panic is its own business, as without a lock"
)]
fn lock_custom<'a>(
    stream: &'a Mutex<dyn CustomStream + 'static>,
) -> MutexGuard<'a, dyn CustomStream + 'static> {
    stream.lock().unwrap_or_else(PoisonError::into_inner)
}

/// For a [`CustomStream`] that uses its own resource.
fn busy(function: &str) -> Thrown {
    Thrown::new(
        "LogicException",
        format!("{function}(): the custom stream is in use by the call this one is made from"),
        0,
    )
}

impl fmt::Debug for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "resource({}) of type ({})",
            self.id(),
            self.resource_type()
        )
    }
}

fn not_a_stream(function: &str) -> Thrown {
    Thrown::new(
        "TypeError",
        format!("{function}(): supplied resource is not a valid stream resource"),
        0,
    )
}

/// `is_resource($value)`: an open resource.
pub fn is_resource(value: &Value) -> bool {
    matches!(value, Value::Resource(r) if r.is_open())
}

/// `get_resource_type($resource)`.
pub fn get_resource_type(resource: &Resource) -> &'static str {
    resource.resource_type()
}

fn unsupported(text: &[u8]) -> Unsupported {
    Unsupported(String::from_utf8_lossy(text).into_owned())
}

/// `fopen($filename, $mode)`: `Ok(None)` for PHP's `false` (with its
/// warnings in [`take_warnings()`], not given to an error handler). Reads
/// `php://memory`, `php://temp` (and `php://temp/maxmemory:N`), `data:` and
/// `data://` URIs, `file://` URIs and paths, and the names of registered
/// wrappers; other wrappers are refused, and so is a wrapper that throws.
pub fn fopen(filename: &[u8], mode: &[u8]) -> Result<Option<Resource>, Unsupported> {
    open(filename, mode, None, true).map_err(|error| match error {
        StreamError::Unsupported(unsupported) => unsupported,
        StreamError::Thrown(thrown) => Unsupported(format!(
            "fopen({}): its wrapper threw {}: {}",
            String::from_utf8_lossy(filename),
            thrown.class,
            thrown.message
        )),
    })
}

/// `fopen($filename, $mode, false, $context)`: as [`fopen()`], with its
/// errors given to the error handler. `$context` reaches a user wrapper;
/// without one it gets the default context.
///
/// # Errors
///
/// [`StreamError::Unsupported`] for what [`fopen()`] refuses, what the
/// wrapper or an error handler throws, and PHP's `TypeError` for a resource
/// that is not a context.
pub fn fopen_with_context(
    filename: &[u8],
    mode: &[u8],
    context: Option<&Resource>,
) -> Result<Option<Resource>, StreamError> {
    require_context("fopen", context)?;
    delivering(|| open(filename, mode, context, false))
}

/// PHP's `TypeError` for a resource given as a context that is none.
pub(crate) fn require_context(function: &str, context: Option<&Resource>) -> Result<(), Thrown> {
    if context.is_none_or(|context| context.0.context.is_some()) {
        return Ok(());
    }
    Err(Thrown::new(
        "TypeError",
        format!("{function}(): supplied resource is not a valid Stream-Context resource"),
        0,
    ))
}

/// Opens `filename`; `quiet` keeps a user wrapper's errors from the error
/// handler.
fn open(
    filename: &[u8],
    mode: &[u8],
    context: Option<&Resource>,
    quiet: bool,
) -> Result<Option<Resource>, StreamError> {
    match stream_wrapper::locate(filename) {
        Located::User(class) => {
            let stream = class.open("fopen", filename, mode, context, quiet)?;
            Ok(stream.map(|stream| {
                let backing = Backing::User(Shared::new(stream));
                Resource::new(Stream::new(
                    backing,
                    Kind::Custom,
                    Access::ReadWrite,
                    "",
                    "",
                ))
            }))
        }
        Located::BuiltIn(wrapper) => {
            let rest = &filename[wrapper.len() + 1..];
            let rest = rest.strip_prefix(b"//").unwrap_or(rest);
            let name = String::from_utf8_lossy(filename);
            match wrapper.as_str() {
                "php" => Ok(php_stream(rest, filename, mode, &name)?),
                "data" => Ok(data(rest, &name, &String::from_utf8_lossy(mode))),
                "file" => Ok(open_file(filename, rest, mode)?),
                _ => match url_opener(filename) {
                    Some(opener) => opener.open(filename, mode, context),
                    None => Err(unsupported(filename).into()),
                },
            }
        }
        Located::Unknown(scheme) => {
            if let Some(opener) = url_opener(filename) {
                return opener.open(filename, mode, context);
            }
            warn(format!(
                "fopen(): Unable to find the wrapper \"{scheme}\" - did you forget to enable it when you configured PHP?"
            ));
            Ok(open_file(filename, filename, mode)?)
        }
        Located::Path => Ok(open_file(filename, filename, mode)?),
    }
}

/// Opens the file at `path`, which `filename` names.
fn open_file(filename: &[u8], path: &[u8], mode: &[u8]) -> Result<Option<Resource>, Unsupported> {
    let name = String::from_utf8_lossy(filename);
    let mode_text = String::from_utf8_lossy(mode);
    let Some(access) = file_access(mode) else {
        warn(format!(
            "fopen({name}): Failed to open stream: `{mode_text}' is not a valid mode for fopen"
        ));
        return Ok(None);
    };
    let Some(os_path) = path::to_path(path).filter(|_| !path.is_empty()) else {
        return Err(unsupported(filename));
    };
    let mut options = OpenOptions::new();
    let first = mode.first().copied().unwrap_or(b'r');
    options
        .read(access.readable())
        .write(access.writable() && !access.appends())
        .append(access.appends());
    match first {
        b'w' => {
            options.create(true).truncate(true);
        }
        b'a' | b'c' => {
            options.create(true);
        }
        b'x' => {
            options.create_new(true);
        }
        _ => {}
    }
    match options.open(&os_path) {
        Ok(file) => {
            let stream = Stream::new(
                Backing::File(file),
                Kind::File,
                access,
                &mode_text,
                &String::from_utf8_lossy(path),
            );
            Ok(Some(Resource::new(stream)))
        }
        Err(e) => {
            let reason = match e.kind() {
                ErrorKind::NotFound => "No such file or directory".to_owned(),
                ErrorKind::AlreadyExists => "File exists".to_owned(),
                ErrorKind::PermissionDenied => "Permission denied".to_owned(),
                ErrorKind::IsADirectory => "Is a directory".to_owned(),
                // ERROR_INVALID_NAME (`x-none://abc`), PHP's ENOENT
                ErrorKind::InvalidFilename if cfg!(windows) => {
                    "No such file or directory".to_owned()
                }
                _ => return Err(unsupported(filename)),
            };
            warn(format!("fopen({name}): Failed to open stream: {reason}"));
            Ok(None)
        }
    }
}

/// `php://memory` and `php://temp`, from the text after `php://`.
fn php_stream(
    rest: &[u8],
    filename: &[u8],
    mode: &[u8],
    name: &str,
) -> Result<Option<Resource>, Unsupported> {
    let lower = rest.to_ascii_lowercase();
    let kind = if lower == b"memory" {
        Kind::Memory
    } else if lower.starts_with(b"temp") {
        // A memory limit of 0 (or text that reads as 0) makes PHP's
        // stream a file at once, writable whatever the mode: refused.
        if let Some(at) = lower.windows(11).position(|w| w == b"/maxmemory:") {
            let limit = &lower[at + 11..];
            if limit.is_empty()
                || !limit.iter().all(u8::is_ascii_digit)
                || limit.iter().all(|&b| b == b'0')
            {
                return Err(unsupported(filename));
            }
        }
        Kind::Temp
    } else if [
        &b"stdin"[..],
        b"stdout",
        b"stderr",
        b"input",
        b"output",
        b"fd",
        b"filter",
    ]
    .iter()
    .any(|w| lower.starts_with(w))
    {
        return Err(unsupported(filename));
    } else {
        warn("fopen(): Invalid php:// URL specified".to_owned());
        warn(format!(
            "fopen({name}): Failed to open stream: operation failed"
        ));
        return Ok(None);
    };
    // PHP: read-only unless the mode has `w`, `a` or `+`.
    let access = if mode.contains(&b'a') {
        Access::ReadAppend
    } else if mode.iter().any(|b| matches!(b, b'w' | b'+')) {
        Access::ReadWrite
    } else {
        Access::Read
    };
    let shown = match access {
        Access::Read => "rb",
        Access::ReadAppend => "a+b",
        _ => "w+b",
    };
    let stream = Stream::new(Backing::Memory(Vec::new()), kind, access, shown, name);
    Ok(Some(Resource::new(stream)))
}

/// A file mode's access: the first letter `r`, `w`, `a`, `x` or `c`, and
/// `+` anywhere for reading and writing.
fn file_access(mode: &[u8]) -> Option<Access> {
    let plus = mode.contains(&b'+');
    Some(match (mode.first()?, plus) {
        (b'r', false) => Access::Read,
        (b'a', false) => Access::Append,
        (b'a', true) => Access::ReadAppend,
        (b'w' | b'x' | b'c', false) => Access::Write,
        (b'r' | b'w' | b'x' | b'c', true) => Access::ReadWrite,
        _ => return None,
    })
}

/// A `data:` stream (RFC 2397) from the text after `data:` or `data://`.
fn data(text: &[u8], name: &str, mode: &str) -> Option<Resource> {
    let fail = |reason: &str| {
        warn(format!(
            "fopen({name}): Failed to open stream: rfc2397: {reason}"
        ));
        None
    };
    let Some(comma) = text.iter().position(|&b| b == b',') else {
        return fail("no comma in URL");
    };
    let (header, payload) = (&text[..comma], &text[comma + 1..]);
    let string = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let mut mediatype = None;
    let mut rest = header;
    if !header.is_empty() {
        let semi = header.iter().position(|&b| b == b';');
        let slash = header.iter().position(|&b| b == b'/');
        match (semi, slash) {
            (None, None) => return fail("illegal media type"),
            (None, Some(_)) => {
                mediatype = Some(string(header));
                rest = &[];
            }
            (Some(semi), Some(slash)) if slash < semi => {
                mediatype = Some(string(&header[..semi]));
                rest = &header[semi..];
            }
            (Some(semi), _) if semi != 0 => return fail("illegal media type"),
            _ => {}
        }
    }
    let mut parameters = Vec::new();
    let mut base64 = false;
    while let Some(after) = rest.strip_prefix(b";") {
        let end = after.iter().position(|&b| b == b';').unwrap_or(after.len());
        let parameter = &after[..end];
        match parameter.iter().position(|&b| b == b'=') {
            Some(eq) => {
                parameters.push((string(&parameter[..eq]), string(&parameter[eq + 1..])));
            }
            None if parameter == b"base64" && end == after.len() => base64 = true,
            None => return fail("illegal parameter"),
        }
        rest = &after[end..];
    }
    let bytes = if base64 {
        let digits: Vec<u8> = payload
            .iter()
            .copied()
            .filter(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
            .collect();
        match base64::decode_strict(&digits) {
            Some(bytes) => bytes,
            None => return fail("unable to decode"),
        }
    } else {
        url::urldecode(payload)
    };
    let kind = Kind::Data {
        mediatype,
        parameters,
        base64,
    };
    let stream = Stream::new(Backing::Memory(bytes), kind, Access::Read, mode, name);
    Some(Resource::new(stream))
}

/// `tmpfile()`: a new file in the system's temporary directory, opened
/// `r+b` and removed when the stream is closed. `None` (PHP's `false`)
/// when no file can be made.
pub fn tmpfile() -> Option<Resource> {
    let dir = env::temp_dir();
    let pid = process::id();
    for _ in 0..100 {
        let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("php{pid:x}{n:x}"));
        if let Ok(file) = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
        {
            let uri = path::from_path(&path);
            let mut stream = Stream::new(
                Backing::File(file),
                Kind::File,
                Access::ReadWrite,
                "r+b",
                &String::from_utf8_lossy(&uri),
            );
            stream.temporary = Some(path);
            return Some(Resource::new(stream));
        }
    }
    None
}

/// `fread($stream, $length)`: `Ok(None)` for PHP's `false`.
pub fn fread(stream: &Resource, length: i64) -> Result<Option<PhpString>, Thrown> {
    let length = usize::try_from(length)
        .ok()
        .filter(|&l| l > 0)
        .ok_or_else(|| {
            Thrown::new(
                "ValueError",
                "fread(): Argument #2 ($length) must be greater than 0",
                0,
            )
        })?;
    Ok(read(stream, "fread", length)?.map(PhpString::from))
}

/// Reads for `function`.
fn read(stream: &Resource, function: &str, length: usize) -> Result<Option<Vec<u8>>, Thrown> {
    stream.dispatch(
        function,
        |c| c.read(length),
        |u| u.read(function, length),
        |s| {
            let bytes = s.read(length);
            if bytes.is_none() {
                notice(format!(
                    "{function}(): Read of {CHUNK} bytes failed with errno=9 Bad file descriptor"
                ));
            }
            Ok(bytes)
        },
    )
}

/// `fwrite($stream, $data)`: the bytes written, `Ok(None)` for PHP's
/// `false`.
pub fn fwrite(stream: &Resource, data: &[u8]) -> Result<Option<i64>, Thrown> {
    if data.is_empty() {
        return stream.with("fwrite", |_| Some(0));
    }
    write(stream, "fwrite", data)
}

/// Writes `data`, which is not empty, for `function`.
fn write(stream: &Resource, function: &str, data: &[u8]) -> Result<Option<i64>, Thrown> {
    stream.dispatch(
        function,
        |c| c.write(data),
        |u| u.write(function, data),
        |s| {
            if s.write(data) {
                return Ok(Some(i64::try_from(data.len()).unwrap_or(i64::MAX)));
            }
            match s.kind {
                Kind::Data { .. } => notice(format!("{function}(): Stream is not writable")),
                Kind::File => notice(format!(
                    "{function}(): Write of {} bytes failed with errno=9 Bad file descriptor",
                    data.len()
                )),
                Kind::Memory | Kind::Temp | Kind::Custom => {}
            }
            Ok(None)
        },
    )
}

/// `stream_copy_to_stream($from, $to, $length, $offset)`: the bytes copied,
/// `Ok(None)` for PHP's `false`. `length` `None` copies to the end, and an
/// `offset` above 0 is a position to seek `from` to first.
///
/// Not copied: the state of the streams after a copy that threw (PHP goes on
/// for a while), and that PHP reads a file as a whole, not in chunks (seen by
/// a user wrapper that writes less than it was given, and in how far the file
/// is read after a copy that failed).
///
/// # Errors
///
/// PHP's `TypeError` for a closed stream, and what a stream or an error
/// handler throws.
pub fn stream_copy_to_stream(
    from: &Resource,
    to: &Resource,
    length: Option<i64>,
    offset: i64,
) -> Result<Option<i64>, Thrown> {
    const FUNCTION: &str = "stream_copy_to_stream";
    for stream in [from, to] {
        stream.with(FUNCTION, |_| ())?;
    }
    if offset > 0 && fseek(from, offset, SEEK_SET)? != 0 {
        raise(
            ErrorLevel::Warning,
            format!("{FUNCTION}(): Failed to seek to position {offset} in the stream"),
        )?;
        return Ok(None);
    }
    copy_chunks(
        length.and_then(|length| usize::try_from(length).ok()),
        |length| read(from, FUNCTION, length),
        |data| write(to, FUNCTION, data),
    )
}

/// Copies up to `length` bytes, a [`CHUNK`] at a time: how many, or `None`
/// for PHP's `false`.
pub(crate) fn copy_chunks(
    length: Option<usize>,
    read: impl Fn(usize) -> Result<Option<Vec<u8>>, Thrown>,
    write: impl Fn(&[u8]) -> Result<Option<i64>, Thrown>,
) -> Result<Option<i64>, Thrown> {
    let mut copied: usize = 0;
    while length.is_none_or(|length| copied < length) {
        let wanted = length.map_or(CHUNK, |length| CHUNK.min(length - copied));
        let Some(bytes) = read(wanted)? else {
            return Ok(None);
        };
        if bytes.is_empty() {
            break;
        }
        let mut done = 0;
        while done < bytes.len() {
            match write(&bytes[done..])? {
                None | Some(0) => return Ok(None),
                Some(written) => done += usize::try_from(written).unwrap_or(0),
            }
        }
        copied += bytes.len();
    }
    Ok(Some(i64::try_from(copied).unwrap_or(i64::MAX)))
}

/// `fseek($stream, $offset, $whence)`: 0, or -1 when it fails.
pub fn fseek(stream: &Resource, offset: i64, whence: i64) -> Result<i64, Thrown> {
    stream.dispatch(
        "fseek",
        |c| c.seek_for("fseek", offset, whence),
        |u| u.seek("fseek", offset, whence),
        |s| Ok(s.seek(offset, whence)),
    )
}

/// `ftell($stream)`: `Ok(None)` for PHP's `false`.
pub fn ftell(stream: &Resource) -> Result<Option<i64>, Thrown> {
    stream.dispatch(
        "ftell",
        |c| Ok(c.tell()),
        |u| Ok(u.tell()),
        |s| Ok((s.position >= 0).then_some(s.position)),
    )
}

/// `rewind($stream)`.
pub fn rewind(stream: &Resource) -> Result<bool, Thrown> {
    stream.dispatch(
        "rewind",
        |c| Ok(c.seek_for("rewind", 0, SEEK_SET)? == 0),
        |u| Ok(u.seek("rewind", 0, SEEK_SET)? == 0),
        |s| Ok(s.seek(0, SEEK_SET) == 0),
    )
}

/// `feof($stream)`.
pub fn feof(stream: &Resource) -> Result<bool, Thrown> {
    stream.dispatch("feof", |c| c.eof(), |u| u.at_end("feof"), |s| Ok(s.eof))
}

/// `fflush($stream)`.
///
/// # Errors
///
/// What the wrapper throws, PHP's `TypeError` for a closed stream.
pub fn fflush(stream: &Resource) -> Result<bool, Thrown> {
    stream.dispatch("fflush", |c| c.flush(), UserStream::flush, |_| Ok(true))
}

/// `fstat($stream)`: `Ok(None)` for PHP's `false`. A file is answered on
/// Unix only.
///
/// # Errors
///
/// What the wrapper or an error handler throws, PHP's `TypeError` for a
/// closed stream.
pub fn fstat(stream: &Resource) -> Result<Option<PhpArray>, Thrown> {
    stream.dispatch("fstat", |c| c.stat(), |u| u.stat("fstat"), |s| s.stat())
}

/// `fstat($stream)['size']`: `Ok(None)` when PHP's `fstat()` gives `false` or
/// an array without a size. It also answers for a file on systems for which
/// [`fstat`] does not.
///
/// # Errors
///
/// As [`fstat`].
pub fn stream_size(stream: &Resource) -> Result<Option<i64>, Thrown> {
    fn size(stat: Option<PhpArray>) -> Option<i64> {
        stat?.get(&Key::from("size")).map(super::ops::to_int)
    }
    stream.dispatch(
        "fstat",
        |c| c.stat().map(size),
        |u| u.stat("fstat").map(size),
        |s| match &s.backing {
            Backing::File(file) => Ok(file
                .metadata()
                .ok()
                .map(|metadata| i64::try_from(metadata.len()).unwrap_or(i64::MAX))),
            _ => s.stat().map(size),
        },
    )
}

/// `fclose($stream)`.
pub fn fclose(stream: &Resource) -> Result<bool, Thrown> {
    delivering(|| {
        let pass = stream.0.gate.enter();
        let user = match stream.lock().as_ref().map(|stream| &stream.backing) {
            None => return Err(not_a_stream("fclose")),
            Some(Backing::Custom(_)) if pass.nested => return Err(busy("fclose")),
            Some(Backing::User(_)) if pass.nested => {
                return Err(undefined("fclose", "a method of the stream is running"));
            }
            Some(Backing::User(user)) => Some(user.clone()),
            Some(_) => None,
        };
        // What is taken out is dropped after the lock.
        let take = || stream.lock().take();
        if let Some(user) = user {
            user.close_with(|| drop(take()))?;
        } else if let Some(closed) = take()
            && let Backing::Custom(custom) = &closed.backing
        {
            lock_custom(custom).close();
        }
        Ok(true)
    })
}

/// `stream_get_contents($stream, $length, $offset)`: `length` `None` or
/// -1 reads to the end; `offset` -1 reads from the current position.
/// `Ok(None)` for PHP's `false`.
pub fn stream_get_contents(
    stream: &Resource,
    length: Option<i64>,
    offset: i64,
) -> Result<Option<PhpString>, Thrown> {
    let length = match length.unwrap_or(-1) {
        -1 => usize::MAX,
        n => usize::try_from(n).map_err(|_| {
            Thrown::new(
                "ValueError",
                "stream_get_contents(): Argument #2 ($length) must be greater than or equal to -1",
                0,
            )
        })?,
    };
    let custom = |c: &mut dyn CustomStream| {
        if offset >= 0
            && Some(offset) != c.tell()
            && c.seek_for("stream_get_contents", offset, SEEK_SET)? != 0
        {
            warn(format!(
                "stream_get_contents(): Failed to seek to position {offset} in the stream"
            ));
            return Ok(None);
        }
        if length == 0 {
            return Ok(Some(PhpString::from(Vec::new())));
        }
        Ok(c.contents((length != usize::MAX).then_some(length))?
            .map(PhpString::from))
    };
    let user = |u: &UserStream| {
        let length = (length != usize::MAX).then_some(length);
        Ok(u.contents("stream_get_contents", length, offset)?
            .map(PhpString::from))
    };
    stream.dispatch("stream_get_contents", custom, user, |s| {
        if offset >= 0 && offset != s.position && s.seek(offset, SEEK_SET) != 0 {
            warn(format!(
                "stream_get_contents(): Failed to seek to position {offset} in the stream"
            ));
            return Ok(None);
        }
        if length == 0 {
            return Ok(Some(PhpString::from(Vec::new())));
        }
        Ok(Some(PhpString::from(s.read(length).unwrap_or_else(|| {
            notice(format!(
                "stream_get_contents(): Read of {CHUNK} bytes failed with errno=9 Bad file descriptor"
            ));
            Vec::new()
        }))))
    })
}

/// `stream_get_meta_data($stream)`.
pub fn stream_get_meta_data(stream: &Resource) -> Result<PhpArray, Thrown> {
    stream.dispatch(
        "stream_get_meta_data",
        |c| Ok(c.meta_data()),
        UserStream::meta_data,
        |s| Ok(s.meta_data()),
    )
}

/// What `stream_get_line()` takes from `buffered` bytes: how many are the
/// line, and how many of the ending follow it. `length` 0 is no limit,
/// except that without an ending it is 8192 bytes. `None` when more bytes
/// could make the line longer.
pub fn find_line(buffered: &[u8], length: usize, ending: &[u8]) -> Option<(usize, usize)> {
    let limit = match (length, ending) {
        (0, []) => CHUNK,
        (0, _) => usize::MAX,
        _ => length,
    };
    let window = &buffered[..limit.min(buffered.len())];
    let found = (!ending.is_empty())
        .then(|| window.windows(ending.len()).position(|w| w == ending))
        .flatten();
    match found {
        Some(at) => Some((at, ending.len())),
        None => (buffered.len() >= limit).then_some((limit, 0)),
    }
}

/// `stream_get_line($stream, $length, $ending)`: a line without its
/// ending, `Ok(None)` for PHP's `false`.
///
/// # Errors
///
/// PHP's `ValueError` for a negative length, its `TypeError` for a closed
/// stream, and a `LogicException` for a user wrapper's stream or a
/// [`CustomStream`] that does not answer it.
pub fn stream_get_line(
    stream: &Resource,
    length: i64,
    ending: &[u8],
) -> Result<Option<PhpString>, Thrown> {
    let length = usize::try_from(length).map_err(|_| {
        Thrown::new(
            "ValueError",
            "stream_get_line(): Argument #2 ($length) must be greater than or equal to 0",
            0,
        )
    })?;
    stream.dispatch(
        "stream_get_line",
        |c| Ok(c.line(length, ending)?.map(PhpString::from)),
        |_| Err(unsupported_stream("stream_get_line")),
        |s| Ok(s.line(length, ending).map(PhpString::from)),
    )
}

/// `fgets($stream, $length)`: a line with its `"\n"`, of at most
/// `$length - 1` bytes; `Ok(None)` for PHP's `false`.
///
/// # Errors
///
/// PHP's `ValueError` for a length below 1, its `TypeError` for a closed
/// stream, and a `LogicException` for a user wrapper's stream or a
/// [`CustomStream`] that does not answer it.
pub fn fgets(stream: &Resource, length: Option<i64>) -> Result<Option<PhpString>, Thrown> {
    let max = match length {
        None => None,
        Some(length) if length > 0 => Some(usize::try_from(length - 1).unwrap_or(usize::MAX)),
        // PHP looks at the stream before the length.
        Some(_) => {
            let refused = || {
                Err(Thrown::new(
                    "ValueError",
                    "fgets(): Argument #2 ($length) must be greater than 0",
                    0,
                ))
            };
            return stream.dispatch("fgets", |_| refused(), |_| refused(), |_| refused());
        }
    };
    stream.dispatch(
        "fgets",
        |c| Ok(c.gets(max)?.map(PhpString::from)),
        |_| Err(unsupported_stream("fgets")),
        |s| Ok(s.gets(max).map(PhpString::from)),
    )
}

/// What `fgets()` takes from `buffered` bytes: up to and with the first
/// `"\n"`, or `max` bytes. `None` when more bytes could make the line
/// longer.
pub fn find_gets(buffered: &[u8], max: Option<usize>) -> Option<usize> {
    let limit = max.unwrap_or(usize::MAX);
    let window = &buffered[..limit.min(buffered.len())];
    match window.iter().position(|&byte| byte == b'\n') {
        Some(at) => Some(at + 1),
        None => (buffered.len() >= limit).then_some(limit),
    }
}

/// `stream_set_timeout($stream, $seconds, $microseconds)`: false for the
/// streams of this module. A negative time is no limit.
///
/// # Errors
///
/// PHP's `TypeError` for a closed stream, and a `LogicException` for a user
/// wrapper's stream or a [`CustomStream`] that does not answer it.
pub fn stream_set_timeout(
    stream: &Resource,
    seconds: i64,
    microseconds: i64,
) -> Result<bool, Thrown> {
    stream.dispatch(
        "stream_set_timeout",
        |c| c.set_timeout(time(seconds, microseconds)),
        |_| Err(unsupported_stream("stream_set_timeout")),
        |_| Ok(false),
    )
}

/// Seconds and microseconds, `None` when negative.
fn time(seconds: i64, microseconds: i64) -> Option<Duration> {
    let seconds = u64::try_from(seconds).ok()?;
    let microseconds = u64::try_from(microseconds).ok()?;
    Duration::from_secs(seconds).checked_add(Duration::from_micros(microseconds))
}

/// `stream_set_blocking($stream, $enable)`: true, and without effect, for
/// the streams of this module.
///
/// # Errors
///
/// PHP's `TypeError` for a closed stream, and a `LogicException` for a user
/// wrapper's stream or a [`CustomStream`] that does not answer it.
pub fn stream_set_blocking(stream: &Resource, enable: bool) -> Result<bool, Thrown> {
    stream.dispatch(
        "stream_set_blocking",
        |c| c.set_blocking(enable),
        |_| Err(unsupported_stream("stream_set_blocking")),
        |_| Ok(true),
    )
}

/// How long [`stream_select()`] sleeps between looks at several streams.
const SELECT_PAUSE: Duration = Duration::from_millis(1);

/// How many wrappers' `stream_cast()` may give each other's streams.
const MAX_CASTS: usize = 64;

/// What [`stream_select()`] can wait for in a stream.
enum Descriptor {
    /// The stream itself.
    Own,
    Memory,
    /// What `stream_cast()` of a wrapper of `class` gave.
    Cast {
        class: String,
        answer: Answer<Option<Resource>>,
    },
    /// Not asked, as an exception is on its way.
    Skipped,
}

/// A `stream_select()` call: what was thrown does not end it, but nothing is
/// raised and no wrapper is asked from then on, as in PHP.
#[derive(Default)]
struct Select {
    thrown: Option<Thrown>,
}

impl Select {
    fn warn(&mut self, message: String) {
        if self.thrown.is_none() {
            self.thrown = raise(ErrorLevel::Warning, message).err();
        }
    }

    fn cannot(&mut self, kind: &str) {
        self.warn(format!(
            "stream_select(): Cannot represent a stream of type {kind} as a select()able descriptor"
        ));
    }

    /// The stream that stands for `stream`, with PHP's warnings when there
    /// is none.
    fn descriptor(&mut self, stream: &Resource, casts: usize) -> Option<Resource> {
        let skip = self.thrown.is_some();
        let descriptor = stream.dispatch(
            "stream_select",
            |_| Ok(Descriptor::Own),
            |u| {
                Ok(if skip {
                    Descriptor::Skipped
                } else {
                    let (class, answer) = u.cast();
                    Descriptor::Cast { class, answer }
                })
            },
            |s| {
                Ok(if s.kind == Kind::Memory {
                    Descriptor::Memory
                } else {
                    Descriptor::Own
                })
            },
        );
        match descriptor {
            Ok(Descriptor::Own) => return Some(stream.clone()),
            Ok(Descriptor::Memory) => {
                self.cannot("MEMORY");
                return None;
            }
            Ok(Descriptor::Skipped) => return None,
            Ok(Descriptor::Cast { class, answer }) => match answer {
                Ok(Some(other)) if other.same(stream) => {
                    self.warn(format!(
                        "stream_select(): {class}::stream_cast must not return itself"
                    ));
                }
                Ok(Some(_)) if casts == MAX_CASTS => {
                    self.thrown = Some(undefined(
                        "stream_select",
                        "stream_cast() methods give each other's streams without end",
                    ));
                }
                Ok(Some(other)) => {
                    let found = self.descriptor(&other, casts + 1);
                    if found.is_some() {
                        return found;
                    }
                }
                Ok(None) => {}
                Err(MethodError::NotImplemented) => {
                    self.warn(format!(
                        "stream_select(): {class}::stream_cast is not implemented!"
                    ));
                }
                Err(MethodError::Thrown(thrown)) => self.thrown = Some(thrown),
            },
            Err(thrown) => self.thrown = Some(thrown),
        }
        self.cannot("user-space");
        None
    }

    /// The streams of `descriptors` that a read would not wait for, once
    /// there is one or `wait` is over.
    fn ready(descriptors: &[Resource], wait: Option<Duration>) -> Result<Vec<Resource>, Thrown> {
        let started = Instant::now();
        // One stream can wait itself; several are looked at in turn.
        let each = if descriptors.len() == 1 {
            wait
        } else {
            Some(Duration::ZERO)
        };
        loop {
            let mut ready = Vec::new();
            for stream in descriptors {
                if readable(stream, each)? {
                    ready.push(stream.clone());
                }
            }
            if !ready.is_empty()
                || descriptors.len() == 1
                || wait.is_some_and(|wait| started.elapsed() >= wait)
            {
                return Ok(ready);
            }
            thread::sleep(SELECT_PAUSE);
        }
    }
}

/// `stream_select($read, $write, $except, $seconds, $microseconds)` with
/// `$read` alone: leaves the streams in `read` that a read would not wait
/// for and gives their number. `seconds` `None` waits without limit.
///
/// A user wrapper's `stream_cast()` gives the stream to wait for; PHP asks
/// it before and after the wait, and a stream counts but is not left in
/// `read` when it gives another one the second time.
///
/// # Errors
///
/// PHP's `ValueError` when there is no stream to wait for, its `TypeError`
/// for a closed stream, what `stream_cast()` or an error handler throws
/// (`read` has then changed too, as in PHP), and a `LogicException` for a
/// [`CustomStream`] that does not answer it.
pub fn stream_select(
    read: &mut Vec<Resource>,
    seconds: Option<i64>,
    microseconds: i64,
) -> Result<usize, Thrown> {
    let mut select = Select::default();
    let mut descriptors: Vec<Resource> = Vec::new();
    for stream in &*read {
        if let Some(descriptor) = select.descriptor(stream, 0)
            && !descriptors.iter().any(|other| other.same(&descriptor))
        {
            descriptors.push(descriptor);
        }
    }
    if descriptors.is_empty() {
        return Err(Thrown::new("ValueError", "No stream arrays were passed", 0));
    }
    // Bytes that were read ahead are there without a look at the others.
    if read.iter().any(has_buffer) {
        read.retain(has_buffer);
        return select.thrown.map_or(Ok(read.len()), Err);
    }
    let wait = seconds.and_then(|seconds| time(seconds, microseconds));
    let ready = Select::ready(&descriptors, wait)?;
    read.retain(|stream| {
        select
            .descriptor(stream, 0)
            .is_some_and(|descriptor| ready.iter().any(|other| other.same(&descriptor)))
    });
    select.thrown.map_or(Ok(ready.len()), Err)
}

/// Whether a user wrapper's stream has bytes that were read ahead.
fn has_buffer(stream: &Resource) -> bool {
    stream
        .dispatch(
            "stream_select",
            |_| Ok(false),
            |u| Ok(u.has_buffer()),
            |_| Ok(false),
        )
        .unwrap_or(false)
}

fn readable(stream: &Resource, timeout: Option<Duration>) -> Result<bool, Thrown> {
    stream.dispatch(
        "stream_select",
        |c| c.readable(timeout),
        |_| Ok(true),
        |_| Ok(true),
    )
}

fn unsupported_stream(function: &str) -> Thrown {
    Thrown::new(
        "LogicException",
        format!("{function}(): not supported on this kind of stream"),
        0,
    )
}

/// `stream_context_create($options)`: a context resource.
///
/// # Errors
///
/// PHP's `ValueError` for options of the wrong form.
pub fn stream_context_create(options: &PhpArray) -> Result<Resource, Thrown> {
    let mut context = PhpArray::new();
    set_context_options(&mut context, options)?;
    Ok(Resource::new_context(context))
}

/// `stream_context_get_default()`: this thread's default context.
pub fn stream_context_get_default() -> Resource {
    DEFAULT_CONTEXT.with(|context| {
        context
            .get_or_init(|| Resource::new_context(PhpArray::new()))
            .clone()
    })
}

/// The second argument of `stream_context_set_option()`.
#[derive(Debug, Clone, Copy)]
pub enum WrapperOrOptions<'a> {
    /// A wrapper name: the option name and value follow.
    Wrapper(&'a [u8]),
    /// `["wrappername"]["optionname"] = $value` (deprecated in this
    /// form since PHP 8.4).
    Options(&'a PhpArray),
}

/// `stream_context_set_option($stream, $wrapper_or_options, $option_name,
/// $value)` on a context or a stream: `option_name` and `value` `None`
/// when the call leaves them out. With an array PHP raises its deprecation
/// and sets each option as [`stream_context_set_options()`] does. A
/// stream's own context is not the one it was opened with.
///
/// # Errors
///
/// PHP's `ValueError` for arguments that do not go together or options
/// of the wrong form, its `TypeError` for a closed stream, and what an
/// error handler throws for the deprecation (no option is set then).
pub fn stream_context_set_option(
    stream: &Resource,
    wrapper_or_options: WrapperOrOptions<'_>,
    option_name: Option<&[u8]>,
    value: Option<Value>,
) -> Result<bool, Thrown> {
    let closed = || {
        Thrown::new(
            "TypeError",
            "stream_context_set_option(): Argument #1 ($context) must be a valid stream/context",
            0,
        )
    };
    match wrapper_or_options {
        WrapperOrOptions::Wrapper(wrapper) => {
            let (Some(option), Some(value)) = (option_name, value) else {
                // PHP checks the value first, and an option name is
                // always there with a wrapper name.
                return Err(Thrown::new(
                    "ValueError",
                    "stream_context_set_option(): Argument #4 ($value) must be provided when argument #2 ($wrapper_or_options) is a string",
                    0,
                ));
            };
            edit_context(stream, closed, |context| {
                set_context_option(context, wrapper, option, value);
                Ok(true)
            })
        }
        WrapperOrOptions::Options(options) => {
            if option_name.is_some() {
                return Err(Thrown::new(
                    "ValueError",
                    "stream_context_set_option(): Argument #3 ($option_name) must be null when argument #2 ($wrapper_or_options) is an array",
                    0,
                ));
            }
            if value.is_none() {
                raise(
                    ErrorLevel::Deprecated,
                    "Calling stream_context_set_option() with 2 arguments is deprecated, use stream_context_set_options() instead".to_owned(),
                )?;
            }
            edit_context(stream, closed, |context| {
                set_context_options(context, options).map(|()| true)
            })
        }
    }
}

/// `stream_context_set_options($context, $options)` on a context or a stream:
/// each `["wrappername"]["optionname"] = $value`, in order. An option
/// with an integer name is left out, as PHP leaves it out.
///
/// # Errors
///
/// PHP's `ValueError` at the first wrapper with an integer name or a
/// value that is not an array (the options before it stay set), its
/// `TypeError` for a closed stream.
pub fn stream_context_set_options(stream: &Resource, options: &PhpArray) -> Result<bool, Thrown> {
    edit_context(
        stream,
        || {
            Thrown::new(
                "TypeError",
                "stream_context_set_options(): Argument #1 ($context) must be a valid stream/context",
                0,
            )
        },
        |context| set_context_options(context, options).map(|()| true),
    )
}

/// Runs `f` on the options of the context or the open stream's own, or
/// gives `closed()`.
fn edit_context<T>(
    stream: &Resource,
    closed: impl FnOnce() -> Thrown,
    f: impl FnOnce(&mut PhpArray) -> Result<T, Thrown>,
) -> Result<T, Thrown> {
    if let Some(mut options) = stream.context_options() {
        return f(&mut options);
    }
    match stream.lock().as_mut() {
        Some(s) => f(&mut s.context),
        None => Err(closed()),
    }
}

/// `stream_context_get_options($stream_or_context)`: for a stream an empty
/// array until an option is set on it.
///
/// # Errors
///
/// PHP's `TypeError` for a closed stream.
pub fn stream_context_get_options(stream: &Resource) -> Result<PhpArray, Thrown> {
    if let Some(options) = stream.context_options() {
        return Ok(options.clone());
    }
    match stream.lock().as_ref() {
        Some(s) => Ok(s.context.clone()),
        None => Err(Thrown::new(
            "TypeError",
            "stream_context_get_options(): Argument #1 ($stream_or_context) must be a valid stream/context",
            0,
        )),
    }
}

fn set_context_option(context: &mut PhpArray, wrapper: &[u8], option: &[u8], value: Value) {
    let wrapper = Key::from_bytes(wrapper);
    if !matches!(context.get(&wrapper), Some(Value::Array(_))) {
        context.insert(wrapper.clone(), Value::Array(PhpArray::new()));
    }
    if let Some(Value::Array(options)) = context.get_mut(&wrapper) {
        options.insert(Key::from_bytes(option), value);
    }
}

fn set_context_options(context: &mut PhpArray, options: &PhpArray) -> Result<(), Thrown> {
    for (wrapper, wrapper_options) in options.iter() {
        let (Key::Str(wrapper), Value::Array(wrapper_options)) = (wrapper, wrapper_options) else {
            return Err(Thrown::new(
                "ValueError",
                "Options should have the form [\"wrappername\"][\"optionname\"] = $value",
                0,
            ));
        };
        for (option, value) in wrapper_options.iter() {
            if let Key::Str(option) = option {
                set_context_option(
                    context,
                    wrapper.as_bytes(),
                    option.as_bytes(),
                    value.clone(),
                );
            }
        }
    }
    Ok(())
}

/// A new `php://temp` stream (`fopen('php://temp', 'rb+')`) holding
/// `bytes`, at position 0: what Doctrine's `BlobType` makes of a string.
pub fn temp_stream(bytes: &[u8]) -> Resource {
    let mut stream = Stream::new(
        Backing::Memory(bytes.to_vec()),
        Kind::Temp,
        Access::ReadWrite,
        "w+b",
        "php://temp",
    );
    stream.position = 0;
    Resource::new(stream)
}
