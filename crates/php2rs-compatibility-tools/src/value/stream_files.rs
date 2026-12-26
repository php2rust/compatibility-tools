//! The functions that take the names of files, on the names of registered
//! user wrappers ([`crate::value::stream_wrapper`]): `rename()`,
//! `unlink()`, `copy()`, `file_put_contents()`, `file_exists()`,
//! `is_file()`, `is_dir()`, `is_link()`, `filetype()`, `filesize()` and
//! `filemtime()`. Other names are refused; for `rename()` and `copy()`,
//! both must be of registered wrappers, but PHP's answer for a `rename()`
//! from or to a plain file is given.
//!
//! Which methods PHP calls, how often, with what and with which context,
//! its results and its warnings come from calls recorded at random from PHP
//! 8.4.27 (`tests/value/data/stream_files.json`,
//! `oracle/recorders/php_value_stream_files.php`): observed, not documented
//! PHP behaviour.
//!
//! Not copied: PHP's cache of `stat()` (each call asks the wrapper), the
//! array and stream forms of `$data` and `FILE_USE_INCLUDE_PATH` of
//! `file_put_contents()`.
//!
//! Upstream: none

use crate::value::array::PhpArray;
use crate::value::error_handler::ErrorLevel;
use crate::value::numeric::int_cast;
use crate::value::stream::{
    Resource, StreamError, copy_chunks, raise, require_context, stream_context_get_default,
};
use crate::value::stream_wrapper::{Located, MethodError, UserClass, UserStream, locate, refused};
use crate::value::value::Thrown;

/// `LOCK_EX`.
pub const LOCK_EX: i64 = 2;
/// `FILE_APPEND`.
pub const FILE_APPEND: i64 = 8;

/// The bits of a mode that say what kind of file it is.
const KIND: i64 = 0o170_000;
const DIRECTORY: i64 = 0o040_000;

fn warn(message: String) -> Result<(), Thrown> {
    raise(ErrorLevel::Warning, message)
}

fn user_class(function: &str, name: &[u8]) -> Result<UserClass, StreamError> {
    match locate(name) {
        Located::User(class) => Ok(class),
        Located::Path | Located::BuiltIn(_) | Located::Unknown(_) => Err(refused(function, name)),
    }
}

/// The context a wrapper gets: the one given, or the default one.
fn context_or_default(context: Option<&Resource>) -> Resource {
    context.cloned().unwrap_or_else(stream_context_get_default)
}

/// PHP's `ValueError` for a name with a null byte.
fn no_null_byte(function: &str, argument: &str, name: &[u8]) -> Result<(), Thrown> {
    if !name.contains(&0) {
        return Ok(());
    }
    Err(Thrown::new(
        "ValueError",
        format!("{function}(): Argument {argument} must not contain any null bytes"),
        0,
    ))
}

/// The wrapper of a name given to `rename()`: `None` for a plain file.
fn renamed(name: &[u8]) -> Result<Option<UserClass>, StreamError> {
    match locate(name) {
        Located::User(class) => Ok(Some(class)),
        Located::Path => Ok(None),
        Located::BuiltIn(wrapper) if wrapper == "file" => Ok(None),
        Located::BuiltIn(_) => Err(refused("rename", name)),
        Located::Unknown(scheme) => {
            warn(format!(
                "rename(): Unable to find the wrapper \"{scheme}\" - did you forget to enable it when you configured PHP?"
            ))?;
            Ok(None)
        }
    }
}

/// `rename($from, $to, $context)`.
///
/// # Errors
///
/// [`StreamError::Unsupported`] when neither is a name of a registered
/// wrapper, what the wrapper or an error handler throws, PHP's `ValueError`
/// for a name with a null byte and its `TypeError` for a resource that is
/// not a context.
pub fn rename(from: &[u8], to: &[u8], context: Option<&Resource>) -> Result<bool, StreamError> {
    no_null_byte("rename", "#1 ($from)", from)?;
    no_null_byte("rename", "#2 ($to)", to)?;
    require_context("rename", context)?;
    if ![from, to]
        .iter()
        .any(|name| matches!(locate(name), Located::User(_)))
    {
        return Err(refused("rename", from));
    }
    let class = renamed(from)?;
    let target = renamed(to)?;
    let Some(class) =
        class.filter(|class| target.is_some_and(|target| target.protocol == class.protocol))
    else {
        warn("rename(): Cannot rename a file across wrapper types".to_owned())?;
        return Ok(false);
    };
    let wrapper = (class.new)(Some(context_or_default(context)));
    answered(&class, "rename", wrapper.rename(from, to))
}

/// `unlink($filename, $context)`.
///
/// # Errors
///
/// [`StreamError::Unsupported`] for a name that is not of a registered
/// wrapper, what the wrapper or an error handler throws, PHP's `ValueError`
/// for a name with a null byte and its `TypeError` for a resource that is
/// not a context.
pub fn unlink(filename: &[u8], context: Option<&Resource>) -> Result<bool, StreamError> {
    no_null_byte("unlink", "#1 ($filename)", filename)?;
    require_context("unlink", context)?;
    let class = user_class("unlink", filename)?;
    let wrapper = (class.new)(Some(context_or_default(context)));
    answered(&class, "unlink", wrapper.unlink(filename))
}

/// The answer of the method `function` is named after.
fn answered(
    class: &UserClass,
    function: &str,
    answer: Result<bool, MethodError>,
) -> Result<bool, StreamError> {
    match answer {
        Ok(done) => Ok(done),
        Err(MethodError::NotImplemented) => {
            class.missing(function, function)?;
            Ok(false)
        }
        Err(MethodError::Thrown(thrown)) => Err(thrown.into()),
    }
}

/// `file_put_contents($filename, $data, $flags, $context)` with a string:
/// the bytes written, `Ok(None)` for PHP's `false`. Of the flags,
/// [`FILE_APPEND`] and [`LOCK_EX`] are read.
///
/// # Errors
///
/// [`StreamError::Unsupported`] for a name that is not of a registered
/// wrapper, what the wrapper or an error handler throws, PHP's `ValueError`
/// for a name with a null byte and its `TypeError` for a resource that is
/// not a context.
pub fn file_put_contents(
    filename: &[u8],
    data: &[u8],
    flags: i64,
    context: Option<&Resource>,
) -> Result<Option<i64>, StreamError> {
    const FUNCTION: &str = "file_put_contents";
    no_null_byte(FUNCTION, "#1 ($filename)", filename)?;
    require_context(FUNCTION, context)?;
    let class = user_class(FUNCTION, filename)?;
    if flags & LOCK_EX != 0 {
        warn(format!(
            "{FUNCTION}(): Exclusive locks may only be set for regular files"
        ))?;
        return Ok(None);
    }
    let mode: &[u8] = if flags & FILE_APPEND == 0 {
        b"wb"
    } else {
        b"ab"
    };
    let Some(stream) = class.open(FUNCTION, filename, mode, context, false)? else {
        return Ok(None);
    };
    let written = put(&stream, FUNCTION, data);
    Ok(stream.finish(written)?)
}

fn put(stream: &UserStream, function: &str, data: &[u8]) -> Result<Option<i64>, Thrown> {
    if data.is_empty() {
        return Ok(Some(0));
    }
    let written = stream.write(function, data)?;
    let length = data.len();
    if let Some(written) = written
        && usize::try_from(written) != Ok(length)
    {
        warn(format!(
            "{function}(): Only {written} of {length} bytes written, possibly out of free disk space"
        ))?;
        return Ok(None);
    }
    Ok(written)
}

/// `copy($from, $to, $context)`.
///
/// # Errors
///
/// [`StreamError::Unsupported`] when one is not a name of a registered
/// wrapper, what a wrapper or an error handler throws, PHP's `ValueError`
/// for a name with a null byte and its `TypeError` for a resource that is
/// not a context.
pub fn copy(from: &[u8], to: &[u8], context: Option<&Resource>) -> Result<bool, StreamError> {
    const FUNCTION: &str = "copy";
    no_null_byte(FUNCTION, "#1 ($from)", from)?;
    no_null_byte(FUNCTION, "#2 ($to)", to)?;
    require_context(FUNCTION, context)?;
    let source = user_class(FUNCTION, from)?;
    let target = user_class(FUNCTION, to)?;
    if !may_copy((&source, from), (&target, to), context)? {
        return Ok(false);
    }
    let Some(source) = source.open(FUNCTION, from, b"rb", context, false)? else {
        return Ok(false);
    };
    let target = match target.open(FUNCTION, to, b"wb", context, false) {
        Ok(Some(target)) => target,
        Ok(None) => {
            source.finish(Ok(()))?;
            return Ok(false);
        }
        Err(thrown) => return Ok(source.finish(Err(thrown))?),
    };
    let copied = copy_chunks(
        None,
        |length| source.read(FUNCTION, length),
        |data| target.write(FUNCTION, data),
    );
    // The source is closed first; what that throws leaves the target open.
    let copied = source.finish(copied);
    Ok(target.finish(copied)?.is_some())
}

/// Whether `copy()` goes on after it looked at both files.
fn may_copy(
    (source, from): (&UserClass, &[u8]),
    (target, to): (&UserClass, &[u8]),
    context: Option<&Resource>,
) -> Result<bool, Thrown> {
    let stat = |class: &UserClass, name: &[u8]| {
        class.url_stat("copy", name, Some(context_or_default(context)))
    };
    let Some(first) = stat(source, from)? else {
        return Ok(true);
    };
    if mode(&first) & KIND == DIRECTORY {
        warn("copy(): The first argument to copy() function cannot be a directory".to_owned())?;
        return Ok(false);
    }
    let Some(second) = stat(target, to)? else {
        return Ok(true);
    };
    if mode(&second) & KIND == DIRECTORY {
        warn("copy(): The second argument to copy() function cannot be a directory".to_owned())?;
        return Ok(false);
    }
    let (inode, other) = (field(&first, "ino"), field(&second, "ino"));
    if inode == 0 || other == 0 {
        return Ok(from != to);
    }
    Ok(inode != other || field(&first, "dev") != field(&second, "dev"))
}

/// A value of a `url_stat()` answer: 0 when it is not there.
fn field(stat: &PhpArray, name: &str) -> i64 {
    stat.get(&name.into()).map_or(0, int_cast)
}

fn mode(stat: &PhpArray) -> i64 {
    field(stat, "mode")
}

/// `url_stat()` for a function that only looks at a file, which passes no
/// context.
fn look(function: &str, filename: &[u8]) -> Result<Option<PhpArray>, StreamError> {
    Ok(user_class(function, filename)?.url_stat(function, filename, None)?)
}

/// `file_exists($filename)`.
///
/// # Errors
///
/// [`StreamError::Unsupported`] for a name that is not of a registered
/// wrapper, and what the wrapper or an error handler throws.
pub fn file_exists(filename: &[u8]) -> Result<bool, StreamError> {
    Ok(look("file_exists", filename)?.is_some())
}

/// `is_file($filename)`.
///
/// # Errors
///
/// As [`file_exists`].
pub fn is_file(filename: &[u8]) -> Result<bool, StreamError> {
    is_kind("is_file", filename, 0o100_000)
}

/// `is_dir($filename)`.
///
/// # Errors
///
/// As [`file_exists`].
pub fn is_dir(filename: &[u8]) -> Result<bool, StreamError> {
    is_kind("is_dir", filename, DIRECTORY)
}

/// `is_link($filename)`.
///
/// # Errors
///
/// As [`file_exists`].
pub fn is_link(filename: &[u8]) -> Result<bool, StreamError> {
    is_kind("is_link", filename, 0o120_000)
}

fn is_kind(function: &str, filename: &[u8], kind: i64) -> Result<bool, StreamError> {
    let stat = look(function, filename)?;
    Ok(stat.is_some_and(|stat| mode(&stat) & KIND == kind))
}

/// [`look()`] for a function that warns when there is no such file.
fn stat(function: &str, failed: &str, filename: &[u8]) -> Result<Option<PhpArray>, StreamError> {
    let stat = look(function, filename)?;
    if stat.is_none() {
        let name = String::from_utf8_lossy(filename);
        warn(format!("{function}(): {failed} failed for {name}"))?;
    }
    Ok(stat)
}

/// `filetype($filename)`: `Ok(None)` for PHP's `false`.
///
/// # Errors
///
/// As [`file_exists`].
pub fn filetype(filename: &[u8]) -> Result<Option<&'static str>, StreamError> {
    let Some(stat) = stat("filetype", "Lstat", filename)? else {
        return Ok(None);
    };
    let kind = mode(&stat) & KIND;
    Ok(Some(match kind {
        0o010_000 => "fifo",
        0o020_000 => "char",
        DIRECTORY => "dir",
        0o060_000 => "block",
        0o100_000 => "file",
        0o120_000 => "link",
        0o140_000 => "socket",
        _ => {
            raise(
                ErrorLevel::Notice,
                format!("filetype(): Unknown file type ({kind})"),
            )?;
            "unknown"
        }
    }))
}

/// `filesize($filename)`: `Ok(None)` for PHP's `false`.
///
/// # Errors
///
/// As [`file_exists`].
pub fn filesize(filename: &[u8]) -> Result<Option<i64>, StreamError> {
    Ok(stat("filesize", "stat", filename)?.map(|stat| field(&stat, "size")))
}

/// `filemtime($filename)`: `Ok(None)` for PHP's `false`.
///
/// # Errors
///
/// As [`file_exists`].
pub fn filemtime(filename: &[u8]) -> Result<Option<i64>, StreamError> {
    Ok(stat("filemtime", "stat", filename)?.map(|stat| field(&stat, "mtime")))
}
