//! What ends an `fopen()` that does not give a stream.

use php2rust_value::dateparse::Unsupported;
use php2rust_value::error_handler::{self, ErrorLevel};
use php2rust_value::stream::StreamError;
use php2rust_value::{PhpString, Thrown};

/// Why there is no stream.
#[derive(Debug)]
pub enum Failure {
    /// PHP's reason, for "Failed to open stream: ".
    Reason(PhpString),
    /// What the callback or an error handler threw.
    Thrown(Thrown),
    /// What PHP does here is not in this crate.
    Unsupported(String),
}

impl Failure {
    pub fn reason(reason: impl Into<PhpString>) -> Self {
        Self::Reason(reason.into())
    }
}

impl From<Thrown> for Failure {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

impl From<StreamError> for Failure {
    fn from(error: StreamError) -> Self {
        match error {
            StreamError::Thrown(thrown) => Self::Thrown(thrown),
            StreamError::Unsupported(Unsupported(what)) => Self::Unsupported(what),
        }
    }
}

/// Raises an `E_WARNING` of the PHP function `function`.
pub fn warn_in(function: &str, message: &[u8]) -> Result<(), Thrown> {
    warn([function.as_bytes(), b"(): ", message].concat())
}

/// Raises an `E_WARNING`.
pub fn warn(message: impl Into<PhpString>) -> Result<(), Thrown> {
    error_handler::trigger(ErrorLevel::Warning, message)
}
