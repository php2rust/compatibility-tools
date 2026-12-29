//! `new DateTime(Immutable)($text, $zone)` and
//! `DateTime(Immutable)::createFromFormat($format, $text, $zone)` for the
//! dates of [`crate::value::datetime`]. [`crate::date`] reads the texts.
//!
//! The default time zone is [`date_default_timezone_get()`]
//! (UTC unless set), and the clock is [`crate::value::clock`]. A text that is
//! not UTF-8, or that gives a date outside the range of the timestamps, is
//! refused as [`Unsupported`].
//!
//! [`date_default_timezone_get()`]: crate::value::datetime::date_default_timezone_get
//!
//! Upstream: none

use std::str;

use crate::date::from_format::{self, FormatError};
use crate::date::zone::DateTimeZone;
use crate::date::{self, DateError};
use crate::value::dateparse::Unsupported;
use crate::value::datetime::{DateTimeImmutable, TimeZone};
use crate::value::string::PhpString;

/// What the constructor gives: the date, or the message of the
/// `DateMalformedStringException` it throws.
pub type Created = Result<Result<DateTimeImmutable, PhpString>, Unsupported>;

/// The clock: seconds and microseconds.
fn now() -> (i64, u32) {
    let now = DateTimeImmutable::now(TimeZone::Utc);
    (now.timestamp(), now.microsecond())
}

/// `createFromFormat($format, $text, $zone)`: `Ok(None)` for PHP's
/// `false`. `zone` is the `$timezone` argument, used when the text names
/// no zone (the default time zone when `None`).
pub fn create_from_format(
    format: &[u8],
    text: &[u8],
    zone: Option<TimeZone>,
) -> Result<Option<DateTimeImmutable>, Unsupported> {
    let zone = zone.map(|zone| DateTimeZone::from(&zone));
    match from_format::create_from_format(format, text, zone.as_ref(), now()) {
        Ok((date, _)) => Ok(Some(DateTimeImmutable::from(&date))),
        Err(FormatError::Failed(_)) => Ok(None),
        Err(FormatError::Date(_)) => Err(Unsupported::text(text)),
    }
}

/// `new DateTimeImmutable($text, $zone)` (and `new DateTime(...)`, whose
/// object holds the same instant and zone).
pub fn date_create(text: &[u8], zone: Option<TimeZone>) -> Created {
    let zone = zone.map(|zone| DateTimeZone::from(&zone));
    let read = str::from_utf8(text).map_err(|_| Unsupported::text(text))?;
    match date::DateTimeImmutable::new_at(read, zone.as_ref(), now()) {
        Ok(date) => Ok(Ok(DateTimeImmutable::from(&date))),
        Err(DateError::MalformedString(message)) => Ok(Err(message.into())),
        Err(_) => Err(Unsupported::text(text)),
    }
}
