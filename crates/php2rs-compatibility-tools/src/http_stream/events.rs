//! What PHP tells the notification callback and the error handlers.

use crate::http_stream::notification::{Notification, Notifier};
use crate::value::error_handler::{self, E_ALL, ErrorLevel};
use crate::value::{PhpString, Thrown};

/// The callback of a stream, and what it or an error handler threw.
///
/// PHP goes on with what it does after that, and throws at the end of the
/// function that was called. Until then it calls neither of them again.
#[derive(Default)]
pub struct Events {
    notifier: Option<Notifier>,
    thrown: Option<Thrown>,
}

impl Events {
    pub const fn new(notifier: Option<Notifier>) -> Self {
        Self {
            notifier,
            thrown: None,
        }
    }

    pub fn notify(&mut self, notification: &Notification) {
        if self.thrown.is_none()
            && let Some(notifier) = &self.notifier
        {
            self.thrown = notifier.call(notification).err();
        }
    }

    /// Raises a PHP error.
    pub fn trigger(&mut self, level: ErrorLevel, message: impl Into<PhpString>) {
        if self.thrown.is_none() {
            self.thrown = error_handler::trigger(level, message).err();
        }
    }

    /// Raises an `E_WARNING` of the PHP function `function`.
    pub fn warn_in(&mut self, function: &str, message: &[u8]) {
        let message = [function.as_bytes(), b"(): ", message].concat();
        self.trigger(ErrorLevel::Warning, message);
    }

    /// Runs `call`, which raises its errors itself: no handler gets them
    /// after something was thrown.
    pub fn run<R>(&self, call: impl FnOnce() -> R) -> R {
        if self.thrown.is_none() {
            call()
        } else {
            error_handler::with_handler(E_ALL, |_| Ok(true), call)
        }
    }

    /// What was thrown, at the end of the function that was called.
    pub const fn take_thrown(&mut self) -> Option<Thrown> {
        self.thrown.take()
    }
}
