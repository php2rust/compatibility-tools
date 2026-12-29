//! `strtotime()` and `DateTimeImmutable::createFromFormat(DATE_RFC2822)`,
//! and the error for a text that this crate does not read.
//! [`crate::date`] reads the texts.
//!
//! Upstream: none

use std::{error, fmt, str};

use crate::date;
use crate::date::DateError;
use crate::date::zone::DateTimeZone;
use crate::value::date_create::create_from_format;
use crate::value::datetime::{DateTimeImmutable, TimeZone};

/// A date text outside what this crate reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub String);

impl Unsupported {
    pub(crate) fn text(text: &[u8]) -> Self {
        Self(String::from_utf8_lossy(text).into_owned())
    }
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "date text not supported by this port: {}", self.0)
    }
}

impl error::Error for Unsupported {}

type Parsed<T> = Result<Option<T>, Unsupported>;

/// `strtotime($text, $now)`, the default time zone being UTC. `Ok(None)`
/// is PHP's `false`. A text that gives a date outside the range of the
/// timestamps is refused.
pub fn strtotime(text: &[u8], now: i64) -> Parsed<i64> {
    if text.is_empty() {
        return Ok(None);
    }
    // A text that is not UTF-8 has a byte that no format has.
    let Ok(read) = str::from_utf8(text) else {
        return Ok(None);
    };
    match date::DateTimeImmutable::new_at(read, Some(&DateTimeZone::utc()), (now, 0)) {
        Ok(date) => Ok(Some(date.get_timestamp())),
        Err(DateError::MalformedString(_)) => Ok(None),
        Err(_) => Err(Unsupported::text(text)),
    }
}

/// `DateTimeImmutable::createFromFormat(DATE_RFC2822, $text)`, that is
/// the format `D, d M Y H:i:s O`. `Ok(None)` is PHP's `false`.
pub fn create_from_format_rfc2822(text: &[u8]) -> Parsed<DateTimeImmutable> {
    create_from_format(b"D, d M Y H:i:s O", text, Some(TimeZone::Utc))
}
