//! PHP's error handler: `set_error_handler()` and the `E_WARNING`,
//! `E_NOTICE` and `E_DEPRECATED` errors the conversions raise.
//!
//! An error goes to the handler installed last with [`with_handler`], if
//! its mask includes the error's level (an earlier handler is only
//! restored, never asked, as in PHP). The handler answers `Ok(true)` (handled),
//! `Ok(false)` (PHP's standard handler runs: nothing happens here, as no
//! output is written) or `Err(thrown)`, which the operation that raised
//! the error returns, as PHP throws from the handler. With no handler the
//! error is silent, as before this module existed. While a handler runs,
//! errors it raises do not reach it again (PHP does the same).
//!
//! Each thread has its own handlers, as [`crate::clock`] has its own
//! clock. Errors raised so far: "Array to string conversion"
//! ([`crate::ops::to_string`], [`crate::ops::concat`]), and the
//! `E_USER_DEPRECATED` of [`user_deprecated`] (`trigger_error()`).
//!
//! Upstream: none

use std::cell::{Cell, RefCell};

use crate::string::PhpString;
use crate::value::Thrown;

/// `E_WARNING`.
pub const E_WARNING: i64 = 2;
/// `E_NOTICE`.
pub const E_NOTICE: i64 = 8;
/// `E_DEPRECATED`.
pub const E_DEPRECATED: i64 = 8192;
/// `E_USER_DEPRECATED`.
pub const E_USER_DEPRECATED: i64 = 16384;
/// `E_ALL`.
pub const E_ALL: i64 = 32767;

/// The level of an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorLevel {
    Warning,
    Notice,
    Deprecated,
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
            Self::UserDeprecated => E_USER_DEPRECATED,
        }
    }
}

/// An error as a handler receives it (`$errno`, `$errstr`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub level: ErrorLevel,
    pub message: PhpString,
}

type Handler = dyn Fn(&Error) -> Result<bool, Thrown>;

struct Installed {
    levels: i64,
    handler: Box<Handler>,
}

thread_local! {
    static HANDLERS: RefCell<Vec<Installed>> = const { RefCell::new(Vec::new()) };
    static HANDLING: Cell<bool> = const { Cell::new(false) };
}

/// Restores the handlers as they were when it was made
/// (`restore_error_handler()`), also when the closure panics.
struct Restore(usize);

impl Drop for Restore {
    fn drop(&mut self) {
        HANDLERS.with(|h| h.borrow_mut().truncate(self.0));
    }
}

/// `set_error_handler($handler, $levels)` while `f` runs, then
/// `restore_error_handler()`.
pub fn with_handler<R>(
    levels: i64,
    handler: impl Fn(&Error) -> Result<bool, Thrown> + 'static,
    f: impl FnOnce() -> R,
) -> R {
    let depth = HANDLERS.with(|h| {
        let mut handlers = h.borrow_mut();
        handlers.push(Installed {
            levels,
            handler: Box::new(handler),
        });
        handlers.len() - 1
    });
    let _restore = Restore(depth);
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

/// Clears [`HANDLING`] when the handler returns or panics.
struct Handling;

impl Drop for Handling {
    fn drop(&mut self) {
        HANDLING.with(|h| h.set(false));
    }
}

/// Raises an error: the current handler runs if its mask includes the
/// level; what it throws is returned.
pub fn trigger(level: ErrorLevel, message: impl Into<PhpString>) -> Result<(), Thrown> {
    if HANDLING.with(Cell::get) {
        return Ok(());
    }
    // the handler leaves the stack while it runs, so that it can install
    // handlers of its own
    let installed = HANDLERS.with(|h| {
        let mut handlers = h.borrow_mut();
        if handlers
            .last()
            .is_some_and(|i| i.levels & level.constant() != 0)
        {
            handlers.pop()
        } else {
            None
        }
    });
    let Some(installed) = installed else {
        return Ok(());
    };
    let error = Error {
        level,
        message: message.into(),
    };
    let result = {
        HANDLING.with(|h| h.set(true));
        let _handling = Handling;
        (installed.handler)(&error)
    };
    HANDLERS.with(|h| h.borrow_mut().push(installed));
    result.map(|_| ())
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
