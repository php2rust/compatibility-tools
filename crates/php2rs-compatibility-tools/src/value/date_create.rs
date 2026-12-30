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
use crate::value::datetime::{self, DateTimeImmutable, Fields, TimeZone};
use crate::value::string::PhpString;

/// What the constructor gives: the date, or the message of the
/// `DateMalformedStringException` it throws.
pub type Created = Result<Result<DateTimeImmutable, PhpString>, Unsupported>;

/// The clock: seconds and microseconds.
fn now() -> (i64, u32) {
    let now = DateTimeImmutable::now(TimeZone::Utc);
    (now.timestamp(), now.microsecond())
}

/// The fields of a text such as `2026-12-30 09:05:00`, how databases write a
/// date: only digits at their full width, and no field out of its range.
/// `None` for all other texts, which need PHP's rules.
fn plain_date_time(text: &[u8]) -> Option<Fields> {
    let text: &[u8; 19] = text.try_into().ok()?;
    let separators = [text[4], text[7], text[10], text[13], text[16]];
    if separators != *b"-- ::" {
        return None;
    }
    let number = |from: usize, to: usize| {
        text[from..to].iter().try_fold(0_i64, |number, byte| {
            byte.is_ascii_digit()
                .then(|| number * 10 + i64::from(byte - b'0'))
        })
    };
    let fields = Fields {
        year: number(0, 4)?,
        month: number(5, 7)?,
        day: number(8, 10)?,
        hour: number(11, 13)?,
        minute: number(14, 16)?,
        second: number(17, 19)?,
        microsecond: 0,
    };
    let is_leap = fields.year % 4 == 0 && (fields.year % 100 != 0 || fields.year % 400 == 0);
    let days = match fields.month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap => 29,
        2 => 28,
        _ => return None,
    };
    let is_in_range = (1..=days).contains(&fields.day)
        && fields.hour < 24
        && fields.minute < 60
        && fields.second < 60;
    is_in_range.then_some(fields)
}

/// `createFromFormat($format, $text, $zone)`: `Ok(None)` for PHP's
/// `false`. `zone` is the `$timezone` argument, used when the text names
/// no zone (the default time zone when `None`).
pub fn create_from_format(
    format: &[u8],
    text: &[u8],
    zone: Option<TimeZone>,
) -> Result<Option<DateTimeImmutable>, Unsupported> {
    if format == b"Y-m-d H:i:s"
        && zone
            .clone()
            .unwrap_or_else(datetime::date_default_timezone_get)
            == TimeZone::Utc
        && let Some(fields) = plain_date_time(text)
    {
        return Ok(Some(DateTimeImmutable::from_fields(fields, TimeZone::Utc)));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The short way for the usual text gives what PHP's rules give.
    #[test]
    fn a_plain_date_time_is_what_the_format_reads() {
        const FORMAT: &[u8] = b"Y-m-d H:i:s";
        let utc = DateTimeZone::from(&TimeZone::Utc);
        let mut read_short = 0;
        for text in [
            "2026-12-30 09:05:00",
            "1970-01-01 00:00:00",
            "1969-12-31 23:59:59",
            "0000-01-01 00:00:00",
            "0001-02-28 12:00:00",
            "9999-12-31 23:59:59",
            "2000-02-29 01:02:03",
            "2024-02-29 01:02:03",
            "1900-02-28 01:02:03",
            "1900-02-29 01:02:03",
            "2023-02-29 01:02:03",
            "2023-04-31 01:02:03",
            "2023-13-01 01:02:03",
            "2023-00-01 01:02:03",
            "2023-01-00 01:02:03",
            "2023-01-01 24:00:00",
            "2023-01-01 23:60:00",
            "2023-01-01 23:59:60",
            "2023-01-01T23:59:59",
            "2023-01-01 23:59:5",
            "2023-1-01 23:59:591",
            "+023-01-01 23:59:59",
            "",
        ] {
            let slow =
                match from_format::create_from_format(FORMAT, text.as_bytes(), Some(&utc), now()) {
                    Ok((date, _)) => Some(DateTimeImmutable::from(&date)),
                    Err(_) => None,
                };
            let date = create_from_format(FORMAT, text.as_bytes(), Some(TimeZone::Utc))
                .ok()
                .flatten();
            assert_eq!(date, slow, "{text}");
            read_short += usize::from(plain_date_time(text.as_bytes()).is_some());
        }
        assert_eq!(read_short, 9);
    }
}
