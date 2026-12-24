//! PHP's error state: `set_error_handler()` and
//! `restore_error_handler()`, `error_reporting()` and the `@` operator,
//! `trigger_error()` and `error_get_last()`.
//!
//! An error goes to the current handler if its mask includes the error's
//! level, whatever `error_reporting()` says (an earlier handler is never
//! asked; `set_error_handler()` returns it, so that the new one can call
//! it). The handler answers `Ok(true)` (handled), `Ok(false)` or
//! `Err(thrown)`, which the operation that raised the error returns, as PHP
//! throws from the handler. With no handler, or after `Ok(false)`, PHP's
//! standard handler runs: [`error_get_last`] has the error, and nothing is
//! written, as the port has no error output. While a handler runs there is
//! no current handler, unless it installs or restores one, which then stays.
//!
//! Each thread has its own state, as [`crate::value::clock`] has its own clock. A
//! PHP process has one, which its fibers share; a thread is not a fiber.
//! Errors raised by this crate: "Array to string conversion"
//! ([`crate::value::ops::to_string`], [`crate::value::ops::concat`]), those of
//! `unserialize()` and reflection, and what [`trigger_error`] is given.
//!
//! Upstream: none

#![expect(
    clippy::disallowed_types,
    reason = "a handler is a handle: set_error_handler() returns the one it replaces, which PHP code compares and calls, and which comes back on restore (Google guide: avoid Rc and Arc, unless the alternative is unreasonably complex)"
)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::{fmt, mem};

use crate::value::string::PhpString;
use crate::value::value::Thrown;

/// `E_ERROR`.
pub const E_ERROR: i64 = 1;
/// `E_WARNING`.
pub const E_WARNING: i64 = 2;
/// `E_PARSE`.
pub const E_PARSE: i64 = 4;
/// `E_NOTICE`.
pub const E_NOTICE: i64 = 8;
/// `E_CORE_ERROR`.
pub const E_CORE_ERROR: i64 = 16;
/// `E_CORE_WARNING`.
pub const E_CORE_WARNING: i64 = 32;
/// `E_COMPILE_ERROR`.
pub const E_COMPILE_ERROR: i64 = 64;
/// `E_COMPILE_WARNING`.
pub const E_COMPILE_WARNING: i64 = 128;
/// `E_USER_ERROR`.
pub const E_USER_ERROR: i64 = 256;
/// `E_USER_WARNING`.
pub const E_USER_WARNING: i64 = 512;
/// `E_USER_NOTICE`.
pub const E_USER_NOTICE: i64 = 1024;
/// `E_RECOVERABLE_ERROR`.
pub const E_RECOVERABLE_ERROR: i64 = 4096;
/// `E_DEPRECATED`.
pub const E_DEPRECATED: i64 = 8192;
/// `E_USER_DEPRECATED`.
pub const E_USER_DEPRECATED: i64 = 16384;
/// `E_ALL`: every level above (PHP 8.4 leaves `E_STRICT` out).
pub const E_ALL: i64 = 30719;

/// The levels `@` does not silence.
const FATAL: i64 =
    E_ERROR | E_PARSE | E_CORE_ERROR | E_COMPILE_ERROR | E_USER_ERROR | E_RECOVERABLE_ERROR;

/// The level of an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorLevel {
    Warning,
    Notice,
    Deprecated,
    UserError,
    UserWarning,
    UserNotice,
    UserDeprecated,
}

impl ErrorLevel {
    /// The `E_*` constant.
    #[must_use]
    pub const fn constant(self) -> i64 {
        match self {
            Self::Warning => E_WARNING,
            Self::Notice => E_NOTICE,
            Self::Deprecated => E_DEPRECATED,
            Self::UserError => E_USER_ERROR,
            Self::UserWarning => E_USER_WARNING,
            Self::UserNotice => E_USER_NOTICE,
            Self::UserDeprecated => E_USER_DEPRECATED,
        }
    }
}

/// An error as a handler receives it (`$errno`, `$errstr`). PHP's
/// `$errfile` and `$errline` have no counterpart here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub level: ErrorLevel,
    pub message: PhpString,
}

type Callback = dyn Fn(&Error) -> Result<bool, Thrown>;

/// An error handler. Clones are the same handler, as copies of a PHP
/// closure's value are.
#[derive(Clone)]
pub struct Handler(Rc<Callback>);

impl Handler {
    /// A handler that answers as `handler` does.
    pub fn new(handler: impl Fn(&Error) -> Result<bool, Thrown> + 'static) -> Self {
        Self(Rc::new(handler))
    }

    /// `$handler($errno, $errstr)`.
    pub fn call(&self, error: &Error) -> Result<bool, Thrown> {
        (self.0)(error)
    }

    /// `===`: whether both are the same handler.
    #[must_use]
    pub fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Handler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handler").finish_non_exhaustive()
    }
}

struct Installed {
    levels: i64,
    handler: Handler,
}

thread_local! {
    static CURRENT: RefCell<Option<Installed>> = const { RefCell::new(None) };
    /// What each `set_error_handler()` replaced.
    static REPLACED: RefCell<Vec<Option<Installed>>> = const { RefCell::new(Vec::new()) };
    static REPORTING: Cell<i64> = const { Cell::new(E_ALL) };
    static LAST: RefCell<Option<Error>> = const { RefCell::new(None) };
}

/// `set_error_handler($callback, $error_levels)`: the handler it replaces,
/// which PHP code may ignore. `None` is PHP's null: the standard handler.
/// PHP's default for `$error_levels` is [`E_ALL`].
pub fn set_error_handler(handler: Option<Handler>, levels: i64) -> Option<Handler> {
    let installed = handler.map(|handler| Installed { levels, handler });
    let replaced = CURRENT.replace(installed);
    let previous = replaced.as_ref().map(|i| i.handler.clone());
    REPLACED.with_borrow_mut(|r| r.push(replaced));
    previous
}

/// `restore_error_handler()`: undoes the last [`set_error_handler`]; with
/// none left there is no handler.
pub fn restore_error_handler() {
    let replaced = REPLACED.with_borrow_mut(Vec::pop).flatten();
    // Dropped after the borrow: a handler may own anything
    drop(CURRENT.replace(replaced));
}

/// `error_reporting()`.
#[must_use]
pub fn error_reporting() -> i64 {
    REPORTING.get()
}

/// `error_reporting($error_level)`: the old level, which PHP code may
/// ignore.
pub fn set_error_reporting(level: i64) -> i64 {
    REPORTING.replace(level)
}

/// Ends [`silence`], also when the closure panics.
struct Silenced(i64);

impl Drop for Silenced {
    fn drop(&mut self) {
        // A level the expression set stays, unless only fatal errors are
        // left in it, which PHP takes for the silenced level
        if REPORTING.get() & !FATAL == 0 && self.0 & !FATAL != 0 {
            REPORTING.set(self.0);
        }
    }
}

/// `@$expression`: `f` runs with only the fatal levels reported. Its errors
/// still reach a handler, which can ask [`error_reporting`], and
/// [`error_get_last`].
pub fn silence<R>(f: impl FnOnce() -> R) -> R {
    let _silenced = Silenced(REPORTING.replace(REPORTING.get() & FATAL));
    f()
}

/// `error_get_last()`: the last error the standard handler had.
#[must_use]
pub fn error_get_last() -> Option<Error> {
    LAST.with_borrow(Clone::clone)
}

/// `error_clear_last()`.
pub fn error_clear_last() {
    LAST.set(None);
}

/// Calls [`restore_error_handler`], also when the closure panics.
struct Restore;

impl Drop for Restore {
    fn drop(&mut self) {
        restore_error_handler();
    }
}

/// `set_error_handler($handler, $levels)` while `f` runs, then
/// `restore_error_handler()`.
pub fn with_handler<R>(
    levels: i64,
    handler: impl Fn(&Error) -> Result<bool, Thrown> + 'static,
    f: impl FnOnce() -> R,
) -> R {
    set_error_handler(Some(Handler::new(handler)), levels);
    let _restore = Restore;
    f()
}

/// The result of `f` and the errors it raised, each handled (a handler
/// that records them and returns true).
pub fn collect<R>(f: impl FnOnce() -> R) -> (R, Vec<Error>) {
    thread_local! {
        static COLLECTED: RefCell<Vec<Vec<Error>>> = const { RefCell::new(Vec::new()) };
    }
    COLLECTED.with(|c| c.borrow_mut().push(Vec::new()));
    let result = with_handler(
        E_ALL,
        |error| {
            COLLECTED.with(|c| {
                if let Some(errors) = c.borrow_mut().last_mut() {
                    errors.push(error.clone());
                }
            });
            Ok(true)
        },
        f,
    );
    let errors = COLLECTED.with(|c| c.borrow_mut().pop()).unwrap_or_default();
    (result, errors)
}

/// Puts the handler back when it returns, throws or panics, unless another
/// one was installed or restored meanwhile.
struct Handling(Option<Installed>);

impl Drop for Handling {
    fn drop(&mut self) {
        CURRENT.with_borrow_mut(|current| {
            if current.is_none() {
                mem::swap(current, &mut self.0);
            }
        });
    }
}

/// Raises an error: the current handler runs if its mask includes the
/// level; what it throws is returned.
///
/// [`ErrorLevel::UserError`] is refused with a `LogicException`, handler or
/// not: it can end the script, which only [`trigger_error`] can say.
pub fn trigger(level: ErrorLevel, message: impl Into<PhpString>) -> Result<(), Thrown> {
    if level == ErrorLevel::UserError {
        return Err(Thrown::new(
            "LogicException",
            "error_handler::trigger() does not raise E_USER_ERROR: use trigger_error()",
            0,
        ));
    }
    raise(level, message.into()).map(|_| ())
}

/// [`trigger`], returning whether a handler handled the error.
fn raise(level: ErrorLevel, message: PhpString) -> Result<bool, Thrown> {
    let error = Error { level, message };
    let installed = CURRENT.with_borrow_mut(|current| {
        current.take_if(|installed| installed.levels & level.constant() != 0)
    });
    if let Some(installed) = installed {
        let handler = installed.handler.clone();
        let _handling = Handling(Some(installed));
        if handler.call(&error)? {
            return Ok(true);
        }
    }
    LAST.set(Some(error));
    Ok(false)
}

/// `E_WARNING`.
pub fn warning(message: impl Into<PhpString>) -> Result<(), Thrown> {
    trigger(ErrorLevel::Warning, message)
}

/// `trigger_error($message, E_USER_DEPRECATED)`, which returns true once
/// the handler (if any) has run.
pub fn user_deprecated(message: impl Into<PhpString>) -> Result<(), Thrown> {
    trigger(ErrorLevel::UserDeprecated, message)
}

/// Why [`trigger_error`] did not return.
///
/// There is no conversion to [`Thrown`], on purpose: a port's
/// `catch (\Throwable)` must not catch a script's end, so `?` in a function
/// that returns `Thrown` does not compile until the port says what it does
/// with [`Self::ScriptEnd`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerError {
    /// Thrown by the handler, or the `ValueError` for the level.
    Thrown(Thrown),
    /// An `E_USER_ERROR` that no handler handled: PHP ends the script with
    /// the exit status 255, and no `catch` or `finally` runs.
    ScriptEnd(Error),
}

impl From<Thrown> for TriggerError {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

/// `trigger_error($message, $error_level)`, which returns true in PHP (its
/// default level is [`E_USER_NOTICE`]). An `E_USER_ERROR` raises PHP 8.4's
/// deprecation first, and ends the script if no handler handles it.
///
/// For a level known not to be `E_USER_ERROR`, [`trigger`] returns a plain
/// [`Thrown`].
pub fn trigger_error(message: impl Into<PhpString>, error_level: i64) -> Result<(), TriggerError> {
    let message = message.into();
    let level = match error_level {
        E_USER_ERROR => ErrorLevel::UserError,
        E_USER_WARNING => ErrorLevel::UserWarning,
        E_USER_NOTICE => ErrorLevel::UserNotice,
        E_USER_DEPRECATED => ErrorLevel::UserDeprecated,
        _ => {
            return Err(Thrown::new(
                "ValueError",
                "trigger_error(): Argument #2 ($error_level) must be one of E_USER_ERROR, \
                 E_USER_WARNING, E_USER_NOTICE, or E_USER_DEPRECATED",
                0,
            )
            .into());
        }
    };
    if level == ErrorLevel::UserError {
        trigger(
            ErrorLevel::Deprecated,
            "Passing E_USER_ERROR to trigger_error() is deprecated since 8.4, throw an \
             exception or call exit with a string message instead",
        )?;
    }
    if !raise(level, message.clone())? && level == ErrorLevel::UserError {
        return Err(TriggerError::ScriptEnd(Error { level, message }));
    }
    Ok(())
}
