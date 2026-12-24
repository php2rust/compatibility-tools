//! Why a call to the intl classes failed.
//!
//! Upstream: none (PHP's ext/intl)

use std::error;
use std::fmt::{self, Display, Formatter};

/// Why a call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// PHP throws `IntlException` with this message.
    IntlException(String),
    /// PHP throws `ValueError` with this message.
    #[expect(clippy::enum_variant_names, reason = "PHP's class name")]
    ValueError(String),
    /// Something this port does not do (README.md, Differences). Not a PHP
    /// error.
    Unsupported(String),
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::IntlException(m) | Self::ValueError(m) => f.write_str(m),
            Self::Unsupported(what) => write!(f, "Not supported by this port: {what}"),
        }
    }
}

impl error::Error for Error {}
