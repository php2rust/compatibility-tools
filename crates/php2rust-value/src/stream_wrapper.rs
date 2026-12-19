//! User stream wrappers: `stream_wrapper_register()` with a
//! [`StreamWrapper`] for the wrapper class, `stream_wrapper_unregister()`,
//! `stream_wrapper_restore()`, `stream_get_wrappers()`, and
//! `file_get_contents()` and `stat()` on a registered wrapper's names. The
//! functions of [`crate::stream`] work on its streams.
//!
//! Which methods PHP calls, how often and with what, is copied: PHP reads
//! 8192 bytes at a time into a buffer, asks `stream_eof()` after each read,
//! seeks inside the buffer without a call, and flushes on close only after
//! a write. The rules come from sequences of calls recorded at random from
//! PHP 8.4.27 (`tests/data/stream_wrappers.json`,
//! `oracle/recorders/php_value_stream_wrappers.php`): observed, not
//! documented PHP behaviour.
//!
//! Registrations are per thread, as PHP's are per request.
//!
//! A wrapper's errors reach the error handler at once, as in PHP. The
//! stream is locked while its wrapper or that handler runs: PHP lets them
//! use the same stream, here that would block.
//!
//! Not copied: `$options` and `$opened_path` of `stream_open()` and
//! `$flags` of `url_stat()` (not passed), `STREAM_IS_URL`, PHP's cache of
//! `stat()`, `stream_cast()` (nothing here selects on streams), the
//! directory, rename, unlink, lock, truncate and option methods, and what
//! `stream_close()` throws when a stream is dropped without `fclose()`
//! (it is lost).
//!
//! Upstream: none

use std::cell::RefCell;
use std::mem;

use crate::array::PhpArray;
use crate::dateparse::Unsupported;
use crate::error_handler::ErrorLevel;
use crate::numeric::int_cast;
use crate::stream::{
    self, CHUNK, Resource, SEEK_CUR, SEEK_END, SEEK_SET, StreamError, raise, require_context,
};
use crate::string::PhpString;
use crate::value::{Thrown, Value};

/// `stream_get_contents()` makes room for another [`CHUNK`] once less than
/// this is free. The recorded vectors put it between 2040 and 2100.
const MIN_ROOM: usize = 2048;

/// Why a wrapper method gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MethodError {
    /// The wrapper class does not have the method.
    NotImplemented,
    /// What the method threw.
    Thrown(Thrown),
}

impl From<Thrown> for MethodError {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

/// A wrapper method's answer.
pub type Answer<T> = Result<T, MethodError>;

/// An instance of a PHP stream wrapper class. A method left out is one the
/// PHP class does not have: PHP then warns, or does without it.
pub trait StreamWrapper: Send {
    /// `stream_open($path, $mode)`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_open(&mut self, path: &[u8], mode: &[u8]) -> Answer<bool> {
        let _ = (path, mode);
        Err(MethodError::NotImplemented)
    }

    /// `stream_read($count)`: `None` for PHP's `false`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_read(&mut self, count: usize) -> Answer<Option<Vec<u8>>> {
        let _ = count;
        Err(MethodError::NotImplemented)
    }

    /// `stream_write($data)`: the bytes written; `None` for PHP's `false`
    /// and for a negative number.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_write(&mut self, data: &[u8]) -> Answer<Option<usize>> {
        let _ = data;
        Err(MethodError::NotImplemented)
    }

    /// `stream_eof()`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_eof(&mut self) -> Answer<bool> {
        Err(MethodError::NotImplemented)
    }

    /// `stream_tell()`: `None` for PHP's `false`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_tell(&mut self) -> Answer<Option<i64>> {
        Err(MethodError::NotImplemented)
    }

    /// `stream_seek($offset, $whence)`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_seek(&mut self, offset: i64, whence: i64) -> Answer<bool> {
        let _ = (offset, whence);
        Err(MethodError::NotImplemented)
    }

    /// `stream_flush()`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_flush(&mut self) -> Answer<bool> {
        Err(MethodError::NotImplemented)
    }

    /// `stream_stat()`: an array by name (`size`, `mode`, ...; a name left
    /// out is 0), `None` for PHP's `false`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_stat(&mut self) -> Answer<Option<PhpArray>> {
        Err(MethodError::NotImplemented)
    }

    /// `stream_close()`.
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn stream_close(&mut self) -> Answer<()> {
        Err(MethodError::NotImplemented)
    }

    /// `url_stat($path)`, on an instance made for this call: as
    /// [`Self::stream_stat`].
    ///
    /// # Errors
    ///
    /// What the method throws.
    fn url_stat(&mut self, path: &[u8]) -> Answer<Option<PhpArray>> {
        let _ = path;
        Err(MethodError::NotImplemented)
    }

    /// This instance as a PHP value, for `wrapper_data` of
    /// `stream_get_meta_data()`. Null, which PHP never gives there, unless
    /// the wrapper says what it is.
    fn object(&self) -> Value {
        Value::Null
    }
}

/// `new $class`: makes an instance, with its `$context` (the context
/// resource `fopen()` was given or the default one, null for `stat()`).
pub type NewWrapper = fn(context: Option<Resource>) -> Box<dyn StreamWrapper>;

/// A registered wrapper class.
#[derive(Debug, Clone)]
pub(crate) struct UserClass {
    name: String,
    new: NewWrapper,
}

#[derive(Debug, Clone)]
enum Entry {
    BuiltIn,
    User(UserClass),
}

/// The wrappers of the recorded PHP, in its order.
const BUILT_IN: [&str; 10] = [
    "https",
    "ftps",
    "compress.zlib",
    "php",
    "file",
    "glob",
    "data",
    "http",
    "ftp",
    "phar",
];

thread_local! {
    static WRAPPERS: RefCell<Vec<(String, Entry)>> = RefCell::new(
        BUILT_IN
            .iter()
            .map(|&name| (name.to_owned(), Entry::BuiltIn))
            .collect(),
    );
}

const fn is_scheme_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.')
}

/// `stream_wrapper_register($protocol, $class)`: `class` is the PHP class's
/// name, for messages.
///
/// # Errors
///
/// What an error handler throws for PHP's warning.
pub fn stream_wrapper_register(
    protocol: &str,
    class: &str,
    new: NewWrapper,
) -> Result<bool, Thrown> {
    if !protocol.bytes().all(is_scheme_byte) {
        raise(
            ErrorLevel::Warning,
            format!(
                "stream_wrapper_register(): Invalid protocol scheme specified. Unable to register wrapper class {class} to {protocol}://"
            ),
        )?;
        return Ok(false);
    }
    let added = WRAPPERS.with_borrow_mut(|wrappers| {
        let free = wrappers.iter().all(|(name, _)| name != protocol);
        if free {
            let name = class.to_owned();
            wrappers.push((protocol.to_owned(), Entry::User(UserClass { name, new })));
        }
        free
    });
    if !added {
        raise(
            ErrorLevel::Warning,
            format!("stream_wrapper_register(): Protocol {protocol}:// is already defined."),
        )?;
    }
    Ok(added)
}

/// `stream_wrapper_unregister($protocol)`.
///
/// # Errors
///
/// What an error handler throws for PHP's warning.
pub fn stream_wrapper_unregister(protocol: &str) -> Result<bool, Thrown> {
    let removed = WRAPPERS.with_borrow_mut(|wrappers| {
        let at = wrappers.iter().position(|(name, _)| name == protocol)?;
        Some(wrappers.remove(at))
    });
    if removed.is_none() {
        raise(
            ErrorLevel::Warning,
            format!("stream_wrapper_unregister(): Unable to unregister protocol {protocol}://"),
        )?;
    }
    Ok(removed.is_some())
}

/// `stream_wrapper_restore($protocol)`: puts a wrapper PHP has built in
/// back, after the others.
///
/// # Errors
///
/// What an error handler throws for PHP's warning or notice.
pub fn stream_wrapper_restore(protocol: &str) -> Result<bool, Thrown> {
    if !BUILT_IN.contains(&protocol) {
        raise(
            ErrorLevel::Warning,
            format!("stream_wrapper_restore(): {protocol}:// never existed, nothing to restore"),
        )?;
        return Ok(false);
    }
    let changed = WRAPPERS.with_borrow_mut(|wrappers| {
        let unchanged = wrappers
            .iter()
            .any(|(name, entry)| name == protocol && matches!(entry, Entry::BuiltIn));
        if !unchanged {
            wrappers.retain(|(name, _)| name != protocol);
            wrappers.push((protocol.to_owned(), Entry::BuiltIn));
        }
        !unchanged
    });
    if !changed {
        raise(
            ErrorLevel::Notice,
            format!(
                "stream_wrapper_restore(): {protocol}:// was never changed, nothing to restore"
            ),
        )?;
    }
    Ok(true)
}

/// `stream_get_wrappers()`: the names of the recorded PHP's wrappers (those
/// this crate does not open are refused when opened) and of the registered
/// ones.
pub fn stream_get_wrappers() -> Vec<String> {
    WRAPPERS.with_borrow(|wrappers| wrappers.iter().map(|(name, _)| name.clone()).collect())
}

/// What a name's scheme leads to.
pub(crate) enum Located {
    /// No scheme, or a single letter (a drive).
    Path,
    /// A wrapper PHP has built in, by its name.
    BuiltIn(String),
    User(UserClass),
    /// A scheme nothing is registered for, as the name spells it.
    Unknown(String),
}

/// Finds the wrapper of `name`: by the scheme as it is spelt, else in lower
/// case.
pub(crate) fn locate(name: &[u8]) -> Located {
    let length = name.iter().take_while(|&&b| is_scheme_byte(b)).count();
    let (scheme, rest) = name.split_at(length);
    let url = length > 1 && rest.starts_with(b"://");
    if !url && !name.starts_with(b"data:") {
        return Located::Path;
    }
    let scheme = String::from_utf8_lossy(scheme).into_owned();
    let find = |wanted: &str| {
        WRAPPERS.with_borrow(|wrappers| {
            wrappers
                .iter()
                .find(|(name, _)| name == wanted)
                .map(|(name, entry)| match entry {
                    Entry::BuiltIn => Located::BuiltIn(name.clone()),
                    Entry::User(class) => Located::User(class.clone()),
                })
        })
    };
    find(&scheme)
        .or_else(|| find(&scheme.to_ascii_lowercase()))
        .unwrap_or(Located::Unknown(scheme))
}

impl UserClass {
    /// Opens a stream for `function`: `None` for PHP's `false`, after its
    /// warning. `quiet` keeps the errors from the error handler.
    pub(crate) fn open(
        self,
        function: &str,
        name: &[u8],
        mode: &[u8],
        context: Option<&Resource>,
        quiet: bool,
    ) -> Result<Option<UserStream>, Thrown> {
        let context = context
            .cloned()
            .unwrap_or_else(stream::stream_context_get_default);
        let mut stream = UserStream {
            wrapper: (self.new)(Some(context)),
            class: self.name,
            mode: PhpString::from(mode),
            uri: PhpString::from(name),
            buffer: Vec::new(),
            position: 0,
            eof: false,
            written: false,
            seekable: true,
            closed: true,
            quiet,
        };
        let opened = match stream.wrapper.stream_open(name, mode) {
            Ok(opened) => opened,
            Err(MethodError::NotImplemented) => false,
            Err(MethodError::Thrown(thrown)) => return Err(thrown),
        };
        if !opened {
            let class = &stream.class;
            let name = String::from_utf8_lossy(name);
            stream.raise(format!(
                "{function}({name}): Failed to open stream: \"{class}::stream_open\" call failed"
            ))?;
            return Ok(None);
        }
        if mode.contains(&b'a')
            && let Some(position) = stream.wrapper_seek(function, 0, SEEK_CUR)?
        {
            stream.position = position;
        }
        stream.closed = false;
        stream.quiet = false;
        Ok(Some(stream))
    }
}

/// A stream of a user wrapper, with PHP's read buffer.
#[expect(
    clippy::struct_excessive_bools,
    reason = "PHP keeps these apart, and the recorded sequences reach nearly every combination"
)]
pub(crate) struct UserStream {
    wrapper: Box<dyn StreamWrapper>,
    class: String,
    mode: PhpString,
    uri: PhpString,
    /// What was read ahead: the bytes from `position` on.
    buffer: Vec<u8>,
    position: i64,
    /// Whether the wrapper said the end was reached.
    eof: bool,
    /// Whether a write asks for a `stream_flush()` on close.
    written: bool,
    /// False once PHP found that the class has no `stream_seek()`.
    seekable: bool,
    closed: bool,
    quiet: bool,
}

impl Drop for UserStream {
    fn drop(&mut self) {
        // Nobody can be told what the wrapper throws here.
        let _ = self.close();
    }
}

fn to_i64(length: usize) -> i64 {
    i64::try_from(length).unwrap_or(i64::MAX)
}

impl UserStream {
    fn raise(&self, message: String) -> Result<(), Thrown> {
        if self.quiet {
            stream::list_only(message);
            return Ok(());
        }
        raise(ErrorLevel::Warning, message)
    }

    /// The warning for a method the class does not have.
    fn missing(&self, function: &str, method: &str, rest: &str) -> Result<(), Thrown> {
        let class = &self.class;
        self.raise(format!(
            "{function}(): {class}::{method} is not implemented!{rest}"
        ))
    }

    /// `stream_seek()` then `stream_tell()`: the new position, `None` when
    /// either fails.
    fn wrapper_seek(
        &mut self,
        function: &str,
        offset: i64,
        whence: i64,
    ) -> Result<Option<i64>, Thrown> {
        match self.wrapper.stream_seek(offset, whence) {
            Ok(true) => {}
            Ok(false) => return Ok(None),
            Err(MethodError::NotImplemented) => {
                self.seekable = false;
                return Ok(None);
            }
            Err(MethodError::Thrown(thrown)) => return Err(thrown),
        }
        match self.wrapper.stream_tell() {
            Ok(position) => Ok(position),
            Err(MethodError::NotImplemented) => {
                self.missing(function, "stream_tell", "")?;
                Ok(None)
            }
            Err(MethodError::Thrown(thrown)) => Err(thrown),
        }
    }

    /// Takes up to `length` bytes from the buffer.
    fn take(&mut self, length: usize) -> Vec<u8> {
        let rest = self.buffer.split_off(length.min(self.buffer.len()));
        let taken = mem::replace(&mut self.buffer, rest);
        self.position = self.position.saturating_add(to_i64(taken.len()));
        taken
    }

    /// Reads a chunk into the buffer: `None` for PHP's `false`. The inner
    /// result is what a handler threw when the bytes were already in.
    fn fill(&mut self, function: &str) -> Result<Option<Result<(), Thrown>>, Thrown> {
        let mut bytes = match self.wrapper.stream_read(CHUNK) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return Ok(None),
            Err(MethodError::NotImplemented) => {
                self.missing(function, "stream_read", "")?;
                return Ok(None);
            }
            Err(MethodError::Thrown(thrown)) => return Err(thrown),
        };
        if bytes.len() > CHUNK {
            let (class, read) = (&self.class, bytes.len());
            let excess = read - CHUNK;
            self.raise(format!(
                "{function}(): {class}::stream_read - read {excess} bytes more data than requested ({read} read, {CHUNK} max) - excess data will be lost"
            ))?;
            bytes.truncate(CHUNK);
        }
        let warned = match self.wrapper.stream_eof() {
            Ok(eof) => {
                self.eof |= eof;
                Ok(())
            }
            Err(MethodError::NotImplemented) => {
                self.eof = true;
                self.missing(function, "stream_eof", " Assuming EOF")
            }
            Err(MethodError::Thrown(thrown)) => return Err(thrown),
        };
        self.buffer.extend_from_slice(&bytes);
        Ok(Some(warned))
    }

    /// `fread()`: from the buffer, and at most one read for the rest.
    pub(crate) fn read(
        &mut self,
        function: &str,
        length: usize,
    ) -> Result<Option<Vec<u8>>, Thrown> {
        let mut bytes = self.take(length);
        if bytes.len() < length {
            match self.fill(function)? {
                Some(warned) => {
                    bytes.extend_from_slice(&self.take(length - bytes.len()));
                    warned?;
                }
                None if bytes.is_empty() => return Ok(None),
                None => {}
            }
        }
        Ok(Some(bytes))
    }

    /// `fwrite()`, `data` not empty.
    pub(crate) fn write(&mut self, function: &str, data: &[u8]) -> Result<Option<i64>, Thrown> {
        if !self.buffer.is_empty() && self.seekable {
            // The wrapper is ahead of the stream by what was buffered.
            self.buffer.clear();
            if let Some(position) = self.wrapper_seek(function, self.position, SEEK_SET)? {
                self.position = position;
            }
        }
        let mut done = 0;
        while done < data.len() {
            let chunk = &data[done..data.len().min(done + CHUNK)];
            let before = mem::replace(&mut self.written, true);
            let written = match self.wrapper.stream_write(chunk) {
                Ok(written) => written,
                Err(MethodError::NotImplemented) => {
                    self.missing(function, "stream_write", "")?;
                    None
                }
                Err(MethodError::Thrown(thrown)) => return Err(thrown),
            };
            match written {
                None if done == 0 => return Ok(None),
                None => break,
                Some(0) => {
                    self.written = before;
                    break;
                }
                Some(written) => {
                    let accepted = written.min(chunk.len());
                    self.position = self.position.saturating_add(to_i64(accepted));
                    done += accepted;
                    if written > accepted {
                        let (class, excess) = (&self.class, written - accepted);
                        self.raise(format!(
                            "{function}(): {class}::stream_write wrote {excess} bytes more data than requested ({written} written, {accepted} max)"
                        ))?;
                    }
                }
            }
        }
        Ok(Some(to_i64(done)))
    }

    /// `fseek()`.
    pub(crate) fn seek(&mut self, function: &str, offset: i64, whence: i64) -> Result<i64, Thrown> {
        let target = match whence {
            SEEK_SET => Some(offset),
            SEEK_CUR => Some(self.position.saturating_add(offset)),
            _ => None,
        };
        if let Some(target) = target
            && let Ok(ahead) = usize::try_from(target.saturating_sub(self.position))
            && (1..=self.buffer.len()).contains(&ahead)
        {
            self.buffer.drain(..ahead);
            self.position = target;
            self.eof = false;
            return Ok(0);
        }
        if self.seekable {
            if whence == SEEK_SET && offset < 0 {
                return Ok(-1);
            }
            let buffer = mem::take(&mut self.buffer);
            let sought = match target {
                Some(target) => self.wrapper_seek(function, target, SEEK_SET)?,
                None => self.wrapper_seek(function, offset, whence)?,
            };
            if let Some(position) = sought {
                self.position = position;
                self.eof = false;
                return Ok(0);
            }
            if self.seekable {
                return Ok(-1);
            }
            // PHP only reads forward once it knows that it cannot seek.
            self.buffer = buffer;
        } else if whence == SEEK_CUR && offset >= 0 {
            if !self.skip(function, offset)? {
                return Ok(-1);
            }
            self.eof = false;
            return Ok(0);
        }
        self.raise(format!("{function}(): Stream does not support seeking"))?;
        Ok(-1)
    }

    /// Goes forward by reading: whether `count` bytes were there.
    fn skip(&mut self, function: &str, count: i64) -> Result<bool, Thrown> {
        let mut left = usize::try_from(count).unwrap_or(0);
        while left > 0 {
            match self.read(function, left.min(CHUNK))? {
                Some(bytes) if !bytes.is_empty() => left -= bytes.len(),
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    /// `ftell()`: PHP takes a position of -1 for a failure.
    pub(crate) fn tell(&self) -> Option<i64> {
        Some(self.position).filter(|&position| position != -1)
    }

    /// `feof()`.
    pub(crate) fn at_end(&mut self, function: &str) -> Result<bool, Thrown> {
        if !self.buffer.is_empty() {
            return Ok(false);
        }
        if !self.eof {
            // A throw leaves the stream at its end.
            self.eof = true;
            match self.wrapper.stream_eof() {
                Ok(eof) => self.eof = eof,
                Err(MethodError::NotImplemented) => {
                    self.missing(function, "stream_eof", " Assuming EOF")?;
                }
                Err(MethodError::Thrown(thrown)) => return Err(thrown),
            }
        }
        Ok(self.eof)
    }

    /// `fflush()`.
    pub(crate) fn flush(&mut self) -> Result<bool, Thrown> {
        self.written = false;
        match self.wrapper.stream_flush() {
            Ok(flushed) => Ok(flushed),
            Err(MethodError::NotImplemented) => Ok(false),
            Err(MethodError::Thrown(thrown)) => Err(thrown),
        }
    }

    /// `fstat()`.
    pub(crate) fn stat(&mut self, function: &str) -> Result<Option<PhpArray>, Thrown> {
        match self.wrapper.stream_stat() {
            Ok(stat) => Ok(stat.map(|stat| named_stat(&stat))),
            Err(MethodError::NotImplemented) => {
                self.missing(function, "stream_stat", "")?;
                Ok(None)
            }
            Err(MethodError::Thrown(thrown)) => Err(thrown),
        }
    }

    /// `stream_get_contents()`: `length` `None` reads to the end, `offset`
    /// -1 from the current position.
    pub(crate) fn contents(
        &mut self,
        function: &str,
        length: Option<usize>,
        offset: i64,
    ) -> Result<Option<Vec<u8>>, Thrown> {
        if offset >= 0 && offset != self.position {
            let sought = if !self.seekable && offset > self.position {
                self.skip(function, offset.saturating_sub(self.position))?
            } else {
                self.seek(function, offset, SEEK_SET)? == 0
            };
            if !sought {
                self.seek_failed(function, offset)?;
                return Ok(None);
            }
        }
        self.rest(function, length).map(Some)
    }

    fn seek_failed(&self, function: &str, offset: i64) -> Result<(), Thrown> {
        self.raise(format!(
            "{function}(): Failed to seek to position {offset} in the stream"
        ))
    }

    /// The bytes from here on, up to `length`.
    fn rest(&mut self, function: &str, length: Option<usize>) -> Result<Vec<u8>, Thrown> {
        let mut bytes = Vec::new();
        if let Some(length) = length {
            while bytes.len() < length && !self.at_end(function)? {
                match self.read(function, length - bytes.len())? {
                    Some(read) if !read.is_empty() => bytes.extend_from_slice(&read),
                    _ => break,
                }
            }
            return Ok(bytes);
        }
        let size = self
            .stat(function)?
            .and_then(|stat| stat.get(&"size".into()).map(int_cast))
            .unwrap_or(0);
        let left = usize::try_from(size.saturating_sub(self.position)).unwrap_or(0);
        let mut room = left.saturating_add(CHUNK);
        while let Some(read) = self.read(function, room - bytes.len())?
            && !read.is_empty()
        {
            bytes.extend_from_slice(&read);
            if bytes.len().saturating_add(MIN_ROOM) >= room {
                room = room.saturating_add(CHUNK);
            }
        }
        Ok(bytes)
    }

    /// `stream_get_meta_data()`.
    pub(crate) fn meta_data(&mut self) -> Result<PhpArray, Thrown> {
        let eof = self.at_end("stream_get_meta_data")?;
        let mut meta = PhpArray::new();
        meta.insert("timed_out", false.into());
        meta.insert("blocked", true.into());
        meta.insert("eof", eof.into());
        meta.insert("wrapper_data", self.wrapper.object());
        meta.insert("wrapper_type", "user-space".into());
        meta.insert("stream_type", "user-space".into());
        meta.insert("mode", Value::String(self.mode.clone()));
        meta.insert("unread_bytes", Value::Int(to_i64(self.buffer.len())));
        meta.insert("seekable", self.seekable.into());
        meta.insert("uri", Value::String(self.uri.clone()));
        Ok(meta)
    }

    /// `fclose()`: the wrapper's last calls. Does nothing the second time.
    pub(crate) fn close(&mut self) -> Result<(), Thrown> {
        if mem::replace(&mut self.closed, true) {
            return Ok(());
        }
        if self.written {
            // PHP calls no method while an exception is on its way.
            self.flush()?;
        }
        match self.wrapper.stream_close() {
            Ok(()) | Err(MethodError::NotImplemented) => Ok(()),
            Err(MethodError::Thrown(thrown)) => Err(thrown),
        }
    }
}

/// The names of a `stat()` array, in order.
const STAT_NAMES: [&str; 13] = [
    "dev", "ino", "mode", "nlink", "uid", "gid", "rdev", "size", "atime", "mtime", "ctime",
    "blksize", "blocks",
];

/// A `stat()` array: the values by number, then by name.
pub(crate) fn stat_array(values: [i64; 13]) -> PhpArray {
    let mut stat = PhpArray::new();
    for (number, value) in (0i64..).zip(values) {
        stat.insert(number, Value::Int(value));
    }
    for (name, value) in STAT_NAMES.into_iter().zip(values) {
        stat.insert(name, Value::Int(value));
    }
    stat
}

/// A `stat()` array from what a wrapper method gave.
fn named_stat(given: &PhpArray) -> PhpArray {
    stat_array(STAT_NAMES.map(|name| given.get(&name.into()).map_or(0, int_cast)))
}

fn refused(function: &str, name: &[u8]) -> StreamError {
    StreamError::Unsupported(Unsupported(format!(
        "{function}({}): not a name of a registered stream wrapper",
        String::from_utf8_lossy(name)
    )))
}

/// `file_get_contents($filename, false, $context, $offset, $length)` on a
/// name of a registered wrapper; other names are refused. `Ok(None)` for
/// PHP's `false`.
///
/// # Errors
///
/// [`StreamError::Unsupported`] for another name, what the wrapper or an
/// error handler throws, PHP's `ValueError` for a negative length and its
/// `TypeError` for a resource that is not a context.
pub fn file_get_contents(
    filename: &[u8],
    context: Option<&Resource>,
    offset: i64,
    length: Option<i64>,
) -> Result<Option<PhpString>, StreamError> {
    const FUNCTION: &str = "file_get_contents";
    let Located::User(class) = locate(filename) else {
        return Err(refused(FUNCTION, filename));
    };
    let length = length.map(usize::try_from).transpose().map_err(|_| {
        Thrown::new(
            "ValueError",
            "file_get_contents(): Argument #5 ($length) must be greater than or equal to 0",
            0,
        )
    })?;
    require_context(FUNCTION, context)?;
    let Some(mut stream) = class.open(FUNCTION, filename, b"rb", context, false)? else {
        return Ok(None);
    };
    let contents = whole(&mut stream, FUNCTION, offset, length);
    if contents.is_err() {
        // PHP calls no method while an exception is on its way.
        stream.closed = true;
    }
    let contents = contents?;
    stream.close()?;
    Ok(contents.map(PhpString::from))
}

fn whole(
    stream: &mut UserStream,
    function: &str,
    offset: i64,
    length: Option<usize>,
) -> Result<Option<Vec<u8>>, Thrown> {
    if offset != 0 {
        let whence = if offset > 0 { SEEK_SET } else { SEEK_END };
        if stream.seek(function, offset, whence)? != 0 {
            stream.seek_failed(function, offset)?;
            return Ok(None);
        }
    }
    stream.rest(function, length).map(Some)
}

/// `stat($filename)` on a name of a registered wrapper (`url_stat()`);
/// other names are refused. `Ok(None)` for PHP's `false`.
///
/// # Errors
///
/// [`StreamError::Unsupported`] for another name, and what the wrapper or
/// an error handler throws.
pub fn stat(filename: &[u8]) -> Result<Option<PhpArray>, StreamError> {
    let Located::User(class) = locate(filename) else {
        return Err(refused("stat", filename));
    };
    let stat = match (class.new)(None).url_stat(filename) {
        Ok(stat) => stat,
        Err(MethodError::NotImplemented) => {
            raise(
                ErrorLevel::Warning,
                format!("stat(): {}::url_stat is not implemented!", class.name),
            )?;
            None
        }
        Err(MethodError::Thrown(thrown)) => return Err(thrown.into()),
    };
    if stat.is_none() {
        let name = String::from_utf8_lossy(filename);
        raise(
            ErrorLevel::Warning,
            format!("stat(): stat failed for {name}"),
        )?;
    }
    Ok(stat.map(|stat| named_stat(&stat)))
}
