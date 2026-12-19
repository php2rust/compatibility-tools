//! The options of the stream context, as the wrapper reads them.

use std::time::Duration;

use php2rust_value::ops::{self, to_float};
use php2rust_value::{Key, PhpArray, PhpString, Thrown, Value};

/// How long a read waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// Without limit.
    Forever,
    /// Up to this long, more than 0.
    For(Duration),
    /// Not at all.
    No,
}

impl Wait {
    /// `stream_set_timeout()`.
    pub const fn from_duration(timeout: Option<Duration>) -> Self {
        match timeout {
            None => Self::Forever,
            Some(Duration::ZERO) => Self::No,
            Some(timeout) => Self::For(timeout),
        }
    }

    /// The option `timeout`: negative for no limit.
    pub fn from_seconds(seconds: f64) -> Self {
        if seconds < 0.0 {
            return Self::Forever;
        }
        Duration::try_from_secs_f64(seconds)
            .map_or(Self::Forever, |timeout| Self::from_duration(Some(timeout)))
    }
}

/// The options of one wrapper (`http`, `ssl` or `socket`).
#[derive(Debug, Clone, Copy)]
pub struct Options<'a>(Option<&'a PhpArray>);

impl<'a> Options<'a> {
    pub fn new(options: &'a PhpArray, wrapper: &str) -> Self {
        Self(match options.get(&Key::from(wrapper)) {
            Some(Value::Array(options)) => Some(options),
            _ => None,
        })
    }

    pub fn get(self, name: &str) -> Option<&'a Value> {
        self.0?.get(&Key::from(name))
    }

    /// An option that only counts as a string.
    pub fn string(self, name: &str) -> Option<&'a [u8]> {
        match self.get(name) {
            Some(Value::String(text)) => Some(text.as_bytes()),
            _ => None,
        }
    }

    /// An option of TLS as a string, whatever its type.
    pub fn text(self, name: &str) -> Result<Option<PhpString>, Thrown> {
        self.get(name).map(ops::to_string).transpose()
    }

    pub fn truthy(self, name: &str, default: bool) -> bool {
        self.get(name).map_or(default, Value::is_truthy)
    }

    pub fn float(self, name: &str) -> Option<f64> {
        self.get(name).map(to_float)
    }
}
