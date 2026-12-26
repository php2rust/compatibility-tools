//! `DateTimeImmutable`, as far as PHP components need it: an instant
//! with microseconds and a time zone, built from calendar fields that may
//! be out of range (PHP rolls them over: day 0 is the previous month's
//! last day, February 30 is in March, hour 24 is the next day), and
//! formatted with the `format()` characters listed on `format`.
//!
//! The behaviour is checked against PHP 8.4.27 through Yaml's timestamp
//! vectors (crates/yaml/tests/data/timestamps.json).
//!
//! Upstream: none

use std::cell::RefCell;
use std::cmp::Ordering;
use std::fmt::Write;
use std::sync::{Mutex, PoisonError};

use jiff::civil;
use jiff::tz::{AmbiguousOffset, Offset, TimeZone as JiffZone};

#[cfg(feature = "date")]
use crate::date::object as date_object;
use crate::value::array::PhpArray;
use crate::value::clock;
use crate::value::value::{PhpObject, Value};

/// A `DateTimeZone`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimeZone {
    /// `new DateTimeZone('UTC')`.
    Utc,
    /// The `Z` abbreviation: offset 0, named "Z".
    Zulu,
    /// The `GMT` abbreviation: offset 0, named "GMT" (what
    /// `createFromFormat()` gives for a `GMT` zone).
    Gmt,
    /// A fixed UTC offset in seconds, named like "+05:30".
    Offset(i32),
    /// An IANA identifier such as `Europe/Berlin` (see
    /// [`TimeZone::identifier`]), whose offset depends on the instant.
    Named(NamedZone),
}

/// An IANA time zone from the database that jiff bundles (PHP bundles
/// its own copy of the same database), named as it was written.
#[derive(Debug, Clone)]
pub struct NamedZone {
    name: String,
    tz: JiffZone,
}

impl PartialEq for NamedZone {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for NamedZone {}

/// What a zone says about one instant.
struct OffsetInfo {
    offset: i32,
    abbreviation: String,
}

/// 400 Gregorian years, after which the calendar (and a POSIX rule)
/// repeats.
const PERIOD: i64 = 146_097 * 86_400;
/// jiff answers for years -9999 to 9999; instants beyond about year 8000
/// are moved into range by whole periods.
const LIMIT: i64 = 190_000_000_000;

const fn shift(seconds: i64) -> i64 {
    if seconds > LIMIT {
        seconds - ((seconds - LIMIT) / PERIOD + 1) * PERIOD
    } else if seconds < -LIMIT {
        seconds + ((-LIMIT - seconds) / PERIOD + 1) * PERIOD
    } else {
        seconds
    }
}

impl NamedZone {
    fn info(&self, timestamp: i64) -> OffsetInfo {
        match jiff::Timestamp::new(shift(timestamp), 0) {
            Ok(ts) => {
                let info = self.tz.to_offset_info(ts);
                OffsetInfo {
                    offset: info.offset().seconds(),
                    abbreviation: info.abbreviation().to_owned(),
                }
            }
            // Unreachable after the shift; UTC keeps the value total.
            Err(_) => OffsetInfo {
                offset: 0,
                abbreviation: "UTC".to_owned(),
            },
        }
    }

    /// The instant of a local time (local seconds since 1970-01-01
    /// 00:00:00), as PHP places a time given without DST information: a
    /// time in a spring-forward gap moves forward by the gap's length, and
    /// a time that occurs twice takes the offset in effect at the local
    /// time read as UTC.
    fn to_instant(&self, local: i64) -> i64 {
        let shifted = shift(local);
        let (year, month, day) = civil_from_days(shifted.div_euclid(86_400));
        let seconds = shifted.rem_euclid(86_400);
        let civil = (|| {
            civil::DateTime::new(
                i16::try_from(year).ok()?,
                i8::try_from(month).ok()?,
                i8::try_from(day).ok()?,
                i8::try_from(seconds / 3_600).ok()?,
                i8::try_from(seconds % 3_600 / 60).ok()?,
                i8::try_from(seconds % 60).ok()?,
                0,
            )
            .ok()
        })();
        let Some(civil) = civil else {
            return local;
        };
        let instant = |offset: Offset| local - i64::from(offset.seconds());
        match self.tz.to_ambiguous_timestamp(civil).offset() {
            AmbiguousOffset::Unambiguous { offset } => instant(offset),
            AmbiguousOffset::Gap { before, .. } => instant(before),
            AmbiguousOffset::Fold { before, after } => {
                if self.info(local).offset == after.seconds() {
                    instant(after)
                } else {
                    instant(before)
                }
            }
        }
    }
}

impl TimeZone {
    /// `new DateTimeZone($identifier)` for an IANA identifier, found
    /// without regard to case and named as written (`europe/berlin` stays
    /// so); `UTC` written so is [`TimeZone::Utc`]. `None` when the
    /// database has no such zone.
    pub fn identifier(name: &str) -> Option<Self> {
        if name == "UTC" {
            return Some(Self::Utc);
        }
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
            || name.eq_ignore_ascii_case("Etc/Unknown")
        {
            return None;
        }
        let tz = JiffZone::get(name).ok()?;
        Some(Self::Named(NamedZone {
            name: name.to_owned(),
            tz,
        }))
    }

    /// The UTC offset in seconds at an instant (seconds since the epoch).
    pub fn offset_at(&self, timestamp: i64) -> i32 {
        match self {
            Self::Utc | Self::Zulu | Self::Gmt => 0,
            Self::Offset(seconds) => *seconds,
            Self::Named(zone) => zone.info(timestamp).offset,
        }
    }

    /// The instant of a local time, given as local seconds since
    /// 1970-01-01 00:00:00.
    fn to_instant(&self, local: i64) -> i64 {
        match self {
            Self::Named(zone) => zone.to_instant(local),
            fixed => local - i64::from(fixed.offset_at(0)),
        }
    }

    /// `getName()`.
    pub fn name(&self) -> String {
        match self {
            Self::Utc => "UTC".to_owned(),
            Self::Zulu => "Z".to_owned(),
            Self::Gmt => "GMT".to_owned(),
            Self::Offset(seconds) => offset_text(*seconds, true),
            Self::Named(zone) => zone.name.clone(),
        }
    }

    /// `format('T')` at an instant.
    fn abbreviation_at(&self, timestamp: i64) -> String {
        match self {
            Self::Utc => "UTC".to_owned(),
            Self::Zulu => "Z".to_owned(),
            Self::Gmt => "GMT".to_owned(),
            Self::Offset(seconds) => format!("GMT{}", offset_text(*seconds, false)),
            Self::Named(zone) => zone.info(timestamp).abbreviation,
        }
    }

    /// `timezone_type` of `(array) $date`: 1 offset, 2 abbreviation, 3
    /// identifier.
    pub const fn timezone_type(&self) -> i64 {
        match self {
            Self::Offset(_) => 1,
            Self::Zulu | Self::Gmt => 2,
            Self::Utc | Self::Named(_) => 3,
        }
    }
}

thread_local! {
    static DEFAULT_TIMEZONE: RefCell<Option<TimeZone>> = const { RefCell::new(None) };
}

/// `date_default_timezone_get()`: `UTC` unless set, PHP's own default
/// without `date.timezone` in php.ini. The constructor and
/// `createFromFormat()` in [`crate::value::date_create`] use it when neither the
/// text nor the `$timezone` argument gives a zone.
///
/// PHP keeps the default for one request; here it is kept for one
/// thread, so tests that run side by side do not see each other's
/// default.
pub fn date_default_timezone_get() -> TimeZone {
    DEFAULT_TIMEZONE
        .with_borrow(Clone::clone)
        .unwrap_or(TimeZone::Utc)
}

/// `date_default_timezone_set($timezoneId)`: only identifiers are
/// accepted, as in PHP (which gives a notice and returns false for
/// anything else).
pub fn date_default_timezone_set(timezone_id: &str) -> bool {
    match TimeZone::identifier(timezone_id) {
        Some(zone) => {
            DEFAULT_TIMEZONE.set(Some(zone));
            true
        }
        None => false,
    }
}

/// `+HH:MM` (`P`) or `+HHMM` (`O`).
fn offset_text(seconds: i32, colon: bool) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let minutes = seconds.unsigned_abs() / 60;
    let (h, m) = (minutes / 60, minutes % 60);
    if colon {
        format!("{sign}{h:02}:{m:02}")
    } else {
        format!("{sign}{h:02}{m:02}")
    }
}

/// Calendar fields, any of which may be out of range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Fields {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub microsecond: u32,
}

/// An immutable instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTimeImmutable {
    /// Seconds since the Unix epoch (floor), UTC.
    timestamp: i64,
    microsecond: u32,
    zone: TimeZone,
}

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1..=12).
pub(crate) const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day number: (year, month, day).
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

impl DateTimeImmutable {
    pub const CLASS: &'static str = "DateTimeImmutable";

    /// The instant whose wall-clock time in `zone` is `fields`, rolling
    /// out-of-range fields over. In a named zone, a time in a
    /// spring-forward gap moves forward by the gap's length, and a time
    /// that occurs twice takes the offset in effect at the local time read
    /// as UTC (PHP's rules for a time given without DST information).
    pub fn from_fields(fields: Fields, zone: TimeZone) -> Self {
        let months = fields.month - 1;
        let year = fields.year + months.div_euclid(12);
        let month = months.rem_euclid(12) + 1;
        let days = days_from_civil(year, month, 1) + fields.day - 1;
        let local = days * 86_400 + fields.hour * 3_600 + fields.minute * 60 + fields.second;
        Self {
            timestamp: zone.to_instant(local),
            microsecond: fields.microsecond,
            zone,
        }
    }

    /// `getTimestamp()` / `format('U')`.
    pub const fn timestamp(&self) -> i64 {
        self.timestamp
    }

    pub const fn microsecond(&self) -> u32 {
        self.microsecond
    }

    pub fn timezone(&self) -> TimeZone {
        self.zone.clone()
    }

    /// The zone, borrowed.
    pub const fn zone(&self) -> &TimeZone {
        &self.zone
    }

    /// The wall-clock fields in this instant's zone.
    pub fn local_fields(&self) -> Fields {
        let local = self.timestamp + i64::from(self.offset());
        let (year, month, day) = civil_from_days(local.div_euclid(86_400));
        let seconds = local.rem_euclid(86_400);
        Fields {
            year,
            month,
            day,
            hour: seconds / 3_600,
            minute: seconds % 3_600 / 60,
            second: seconds % 60,
            microsecond: self.microsecond,
        }
    }

    /// `format($format)` for every format character but `I` (daylight
    /// saving time), and `\` escapes; any other character is copied, as PHP
    /// copies characters that are not format characters (`I` is copied too).
    pub fn format(&self, format: &str) -> String {
        self.format_as(format, false)
    }

    /// `format()`, with `gmt` making `T` "GMT" as `gmdate()` writes it.
    fn format_as(&self, format: &str, gmt: bool) -> String {
        let f = self.local_fields();
        let offset = self.offset();
        let weekday = weekday(f.year, f.month, f.day);
        let hour12 = (f.hour + 11) % 12 + 1;
        let mut out = String::new();
        let mut chars = format.chars();
        while let Some(c) = chars.next() {
            let _ = match c {
                'Y' => {
                    if f.year < 0 {
                        write!(out, "-{:04}", -f.year)
                    } else {
                        write!(out, "{:04}", f.year)
                    }
                }
                'y' => write!(out, "{:02}", f.year % 100),
                'x' if f.year >= 10_000 => write!(out, "+{}", f.year),
                'X' if f.year >= 0 => write!(out, "+{:04}", f.year),
                'x' | 'X' => write!(out, "{}", self.format("Y")),
                'L' => write!(out, "{}", days_in_year(f.year) - 365),
                'o' => write!(out, "{}", iso_week(&f).0),
                'W' => write!(out, "{:02}", iso_week(&f).1),
                'z' => write!(out, "{}", day_of_year(&f)),
                't' => write!(out, "{}", days_in_month(f.year, f.month)),
                'n' => write!(out, "{}", f.month),
                'S' => write!(out, "{}", ordinal_suffix(f.day)),
                'a' => write!(out, "{}", if f.hour >= 12 { "pm" } else { "am" }),
                'A' => write!(out, "{}", if f.hour >= 12 { "PM" } else { "AM" }),
                'g' => write!(out, "{hour12}"),
                'h' => write!(out, "{hour12:02}"),
                'B' => {
                    let seconds = (self.timestamp + 3_600).rem_euclid(86_400);
                    write!(out, "{:03}", seconds * 10 / 864)
                }
                'm' => write!(out, "{:02}", f.month),
                'd' => write!(out, "{:02}", f.day),
                'j' => write!(out, "{}", f.day),
                'D' => write!(out, "{}", &DAY_NAMES[weekday][..3]),
                'l' => write!(out, "{}", DAY_NAMES[weekday]),
                'w' => write!(out, "{weekday}"),
                'N' => write!(out, "{}", if weekday == 0 { 7 } else { weekday }),
                'M' => write!(out, "{}", &MONTH_NAMES[month_index(f.month)][..3]),
                'F' => write!(out, "{}", MONTH_NAMES[month_index(f.month)]),
                'G' => write!(out, "{}", f.hour),
                'H' => write!(out, "{:02}", f.hour),
                'i' => write!(out, "{:02}", f.minute),
                's' => write!(out, "{:02}", f.second),
                'u' => write!(out, "{:06}", f.microsecond),
                'v' => write!(out, "{:03}", f.microsecond / 1000),
                'p' if matches!(
                    self.zone,
                    TimeZone::Utc | TimeZone::Zulu | TimeZone::Offset(0)
                ) =>
                {
                    write!(out, "Z")
                }
                'P' | 'p' => write!(out, "{}", offset_text(offset, true)),
                'O' => write!(out, "{}", offset_text(offset, false)),
                'r' => write!(
                    out,
                    "{}{:04}{}",
                    self.format_as("D, d M ", gmt),
                    f.year,
                    self.format_as(" H:i:s O", gmt)
                ),
                'Z' => write!(out, "{offset}"),
                'U' => write!(out, "{}", self.timestamp),
                'e' => write!(out, "{}", self.zone.name()),
                'T' if gmt => write!(out, "GMT"),
                'T' => write!(out, "{}", self.zone.abbreviation_at(self.timestamp)),
                // ISO 8601: the year's sign counts toward its four digits
                // (-1 is "-001"), unlike `Y` ("-0001").
                'c' => write!(out, "{:04}{}", f.year, self.format_as("-m-d\\TH:i:sP", gmt)),
                '\\' => match chars.next() {
                    Some(escaped) => write!(out, "{escaped}"),
                    None => write!(out, "\\"),
                },
                other => write!(out, "{other}"),
            };
        }
        out
    }
}

/// English day names, Sunday first (`w` order).
pub(crate) const DAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// English month names, January first.
pub(crate) const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// A month number (1..=12) as an index into `MONTH_NAMES`.
fn month_index(month: i64) -> usize {
    usize::try_from(month - 1).unwrap_or(0).min(11)
}

const fn days_in_year(year: i64) -> i64 {
    days_from_civil(year + 1, 1, 1) - days_from_civil(year, 1, 1)
}

const fn days_in_month(year: i64, month: i64) -> i64 {
    let next = if month == 12 {
        days_from_civil(year + 1, 1, 1)
    } else {
        days_from_civil(year, month + 1, 1)
    };
    next - days_from_civil(year, month, 1)
}

/// The day of the year, 0 for January 1 (`z`).
const fn day_of_year(f: &Fields) -> i64 {
    days_from_civil(f.year, f.month, f.day) - days_from_civil(f.year, 1, 1)
}

/// The ISO 8601 year and week (`o`, `W`).
fn iso_week(f: &Fields) -> (i64, i64) {
    let days = days_from_civil(f.year, f.month, f.day);
    // The week belongs to the year of its Thursday.
    let thursday = days - (days + 3).rem_euclid(7) + 3;
    let (year, _, _) = civil_from_days(thursday);
    (year, (thursday - days_from_civil(year, 1, 1)) / 7 + 1)
}

/// `st`, `nd`, `rd` or `th` (`S`).
const fn ordinal_suffix(day: i64) -> &'static str {
    match day {
        1 | 21 | 31 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    }
}

/// The day of the week of a date, 0 for Sunday (`w`).
pub(crate) fn weekday(year: i64, month: i64, day: i64) -> usize {
    // 1970-01-01 was a Thursday.
    usize::try_from((days_from_civil(year, month, day) + 4).rem_euclid(7)).unwrap_or(0)
}

/// `gmdate($format, $timestamp)`: `format()` in UTC, with `T` written as
/// "GMT".
pub fn gmdate(format: &str, timestamp: i64) -> String {
    DateTimeImmutable::from_timestamp(timestamp, 0, TimeZone::Utc).format_as(format, true)
}

impl DateTimeImmutable {
    /// The instant `timestamp` (seconds since the epoch, UTC) shown in
    /// `zone`.
    pub const fn from_timestamp(timestamp: i64, microsecond: u32, zone: TimeZone) -> Self {
        Self {
            timestamp,
            microsecond,
            zone,
        }
    }
}

impl DateTimeImmutable {
    /// `new DateTimeImmutable('now', $zone)`: the clock's time
    /// (`clock::microtime()`, mocks included) with its microseconds.
    pub fn now(zone: TimeZone) -> Self {
        let now = clock::microtime();
        let seconds = now.floor();
        let fraction = ((now - seconds) * 1_000_000.0)
            .round()
            .clamp(0.0, 999_999.0);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a clock reading in range; the fraction is clamped to 0..=999999"
        )]
        let (seconds, microsecond) = (seconds as i64, fraction as u32);
        Self::from_timestamp(seconds, microsecond, zone)
    }

    /// `setTimezone($zone)`: the same instant shown in `zone`.
    #[must_use]
    pub const fn set_timezone(&self, zone: TimeZone) -> Self {
        Self {
            timestamp: self.timestamp,
            microsecond: self.microsecond,
            zone,
        }
    }

    /// `getOffset()`.
    pub fn offset(&self) -> i32 {
        self.zone.offset_at(self.timestamp)
    }

    /// This instant as a PHP object.
    pub fn object(self) -> Value {
        Value::new_object(self)
    }
}

/// The instant of a date object: PHP compares dates of both classes, and of
/// classes that extend them, by their instants, whatever their zones are.
fn instant(object: &dyn PhpObject) -> Option<(i64, u32)> {
    let date = object
        .downcast_ref::<DateTimeImmutable>()
        .cloned()
        .or_else(|| object.downcast_ref::<DateTime>().map(DateTime::get));
    let instant_of_value = date.map(|date| (date.timestamp, date.microsecond));
    // The date classes of [`crate::date`] are the same PHP classes.
    #[cfg(feature = "date")]
    let instant_of_value = instant_of_value.or_else(|| {
        let date = date_object::date_of_object(object)?;
        Some((date.get_timestamp(), date.get_microsecond()))
    });
    instant_of_value.or_else(|| object.internal_parent().and_then(instant))
}

/// What `var_dump()` and `(array)` show for a date: `date`,
/// `timezone_type`, `timezone`.
fn date_properties(date: &DateTimeImmutable) -> PhpArray {
    let mut properties = PhpArray::new();
    properties.insert("date", date.format("Y-m-d H:i:s.u").into());
    properties.insert("timezone_type", date.zone.timezone_type().into());
    properties.insert("timezone", date.zone.name().into());
    properties
}

impl PhpObject for DateTimeImmutable {
    fn class(&self) -> &str {
        Self::CLASS
    }

    fn instance_of(&self, class: &str) -> bool {
        class
            .trim_start_matches('\\')
            .eq_ignore_ascii_case("DateTimeInterface")
    }

    fn properties(&self) -> PhpArray {
        date_properties(self)
    }

    fn compare_to(&self, other: &dyn PhpObject) -> Option<Ordering> {
        Some(instant(self)?.cmp(&instant(other)?))
    }
}

/// A mutable `DateTime`: one object whose instant and zone methods such
/// as `setTimezone()` change in place (`clone` gives a new object).
#[derive(Debug)]
pub struct DateTime(Mutex<DateTimeImmutable>);

impl DateTime {
    pub const CLASS: &'static str = "DateTime";

    pub const fn new(date: DateTimeImmutable) -> Self {
        Self(Mutex::new(date))
    }

    /// A new `DateTime` object holding `date`.
    pub fn object(date: DateTimeImmutable) -> Value {
        Value::new_object(Self::new(date))
    }

    /// The current instant and zone.
    #[expect(
        clippy::disallowed_methods,
        reason = "the lock only guards a value that is replaced whole, so a panic cannot leave it half-written"
    )]
    pub fn get(&self) -> DateTimeImmutable {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Changes the date in place, as `modify()`, `setTimestamp()` and the
    /// other methods of `DateTime` do: every holder of the object sees it.
    #[expect(
        clippy::disallowed_methods,
        reason = "the lock only guards a value that is replaced whole, so a panic cannot leave it half-written"
    )]
    pub fn set(&self, date: DateTimeImmutable) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = date;
    }

    /// `setTimezone($zone)`, in place.
    #[expect(
        clippy::disallowed_methods,
        reason = "the lock only guards a value that is replaced whole, so a panic cannot leave it half-written"
    )]
    pub fn set_timezone(&self, zone: TimeZone) {
        let mut date = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *date = date.set_timezone(zone);
    }

    /// `format($format)` (see [`DateTimeImmutable::format`]).
    pub fn format(&self, format: &str) -> String {
        self.get().format(format)
    }

    /// `clone $date`: a new object with the same instant and zone.
    #[must_use]
    pub fn deep_clone(&self) -> Self {
        Self::new(self.get())
    }
}

impl PhpObject for DateTime {
    fn class(&self) -> &str {
        Self::CLASS
    }

    fn instance_of(&self, class: &str) -> bool {
        class
            .trim_start_matches('\\')
            .eq_ignore_ascii_case("DateTimeInterface")
    }

    fn properties(&self) -> PhpArray {
        date_properties(&self.get())
    }

    fn compare_to(&self, other: &dyn PhpObject) -> Option<Ordering> {
        Some(instant(self)?.cmp(&instant(other)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "date")]
    use crate::date;
    use crate::value::ops;

    fn at(year: i64, month: i64, day: i64, zone: TimeZone) -> DateTimeImmutable {
        DateTimeImmutable::from_fields(
            Fields {
                year,
                month,
                day,
                ..Fields::default()
            },
            zone,
        )
    }

    #[test]
    fn every_holder_of_a_date_time_sees_the_change() {
        let date = DateTime::object(at(2024, 2, 1, TimeZone::Utc));
        let holder = date.clone();
        let Value::Object(object) = &date else {
            panic!("no object")
        };
        let object = object.downcast_ref::<DateTime>().unwrap();
        let clone = object.deep_clone();
        object.set(DateTimeImmutable::from_timestamp(5, 0, TimeZone::Utc));
        let Value::Object(holder) = &holder else {
            panic!("no object")
        };
        assert_eq!(
            5,
            holder.downcast_ref::<DateTime>().unwrap().get().timestamp()
        );
        assert_eq!("2024-02-01", clone.format("Y-m-d"));
    }

    #[test]
    fn epoch_and_rollover() {
        assert_eq!(at(1970, 1, 1, TimeZone::Utc).timestamp(), 0);
        assert_eq!(at(2024, 2, 30, TimeZone::Utc).format("Y-m-d"), "2024-03-01");
        assert_eq!(at(1970, 0, 0, TimeZone::Utc).format("Y-m-d"), "1969-11-30");
        assert_eq!(at(0, 0, 10, TimeZone::Utc).format("Y-m-d"), "-0001-12-10");
    }

    #[test]
    fn offsets_and_formats() {
        let t = DateTimeImmutable::from_fields(
            Fields {
                year: 2001,
                month: 12,
                day: 14,
                hour: 21,
                minute: 59,
                second: 43,
                microsecond: 100_000,
            },
            TimeZone::Offset(-5 * 3600),
        );
        assert_eq!(t.timestamp(), 1_008_385_183);
        assert_eq!(t.format("c"), "2001-12-14T21:59:43-05:00");
        assert_eq!(
            t.format("Y-m-d\\TH:i:s.vP T Z e"),
            "2001-12-14T21:59:43.100-05:00 GMT-0500 -18000 -05:00"
        );
    }

    #[test]
    fn dates_compare_by_their_instants() {
        let noon = |offset, microsecond| {
            DateTimeImmutable::from_timestamp(1_714_978_800, microsecond, TimeZone::Offset(offset))
        };
        let date = DateTime::object(noon(7200, 5));
        let same = noon(0, 5).object();
        let later = DateTime::object(noon(0, 6));
        assert_eq!(ops::compare(&date, &same), Ordering::Equal);
        assert_eq!(ops::compare(&same, &date), Ordering::Equal);
        assert_eq!(ops::compare(&date, &later), Ordering::Less);
        assert_eq!(ops::compare(&later, &same), Ordering::Greater);
    }

    #[cfg(feature = "date")]
    #[test]
    fn dates_of_both_modules_compare() {
        let date = DateTime::object(DateTimeImmutable::from_timestamp(60, 0, TimeZone::Utc));
        let same = date::DateTimeImmutable::create_from_timestamp(60).unwrap();
        let same = Value::new_object(same);
        assert_eq!(ops::compare(&date, &same), Ordering::Equal);
        assert_eq!(ops::compare(&same, &date), Ordering::Equal);
    }
}
