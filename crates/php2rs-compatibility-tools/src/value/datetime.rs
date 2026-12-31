//! `DateTimeImmutable` and `DateTime` as values that are built from calendar
//! fields or from a timestamp: an instant with microseconds and a time
//! zone. The fields may be out of range (PHP rolls them over: day 0 is the
//! previous month's last day, February 30 is in March, hour 24 is the next
//! day).
//!
//! The rules of zones and of `format()` are those of [`crate::date`], which
//! has the other methods of PHP's date classes.
//!
//! Upstream: none

use std::cell::RefCell;
use std::cmp::Ordering;
use std::sync::{Arc, Mutex, PoisonError};

use crate::date;
use crate::date::methods::{self, Answer, METHODS};
use crate::date::zone::{DateTimeZone, Hint};
use crate::date::{civil, object as date_object};
use crate::value::array::PhpArray;
use crate::value::clock;
use crate::value::value::{PhpObject, Thrown, Value};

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
    /// An abbreviation other than `Z` and `GMT`, such as `EST`, with the
    /// offset PHP gives it.
    Abbreviation(NamedZone),
}

/// A zone that has a name, written as it was given.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedZone(DateTimeZone);

impl Eq for NamedZone {}

impl From<DateTimeZone> for TimeZone {
    fn from(zone: DateTimeZone) -> Self {
        match (zone.timezone_type(), zone.get_name().as_str()) {
            (3, "UTC") => Self::Utc,
            (3, _) => Self::Named(NamedZone(zone)),
            (2, "Z") => Self::Zulu,
            (2, "GMT") => Self::Gmt,
            (2, _) => Self::Abbreviation(NamedZone(zone)),
            _ => Self::Offset(zone.fixed_offset().unwrap_or(0)),
        }
    }
}

impl From<&TimeZone> for DateTimeZone {
    fn from(zone: &TimeZone) -> Self {
        let abbreviation = |name| Self::abbreviation(name).unwrap_or_else(|| Self::offset(0));
        match zone {
            TimeZone::Utc => Self::utc(),
            TimeZone::Zulu => abbreviation("Z"),
            TimeZone::Gmt => abbreviation("GMT"),
            TimeZone::Offset(seconds) => Self::offset(*seconds),
            TimeZone::Named(NamedZone(zone)) | TimeZone::Abbreviation(NamedZone(zone)) => {
                zone.clone()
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
        DateTimeZone::identifier(name).map(Self::from)
    }

    /// The UTC offset in seconds at an instant (seconds since the epoch).
    pub fn offset_at(&self, timestamp: i64) -> i32 {
        match self {
            Self::Utc | Self::Zulu | Self::Gmt => 0,
            Self::Offset(seconds) => *seconds,
            Self::Named(NamedZone(zone)) | Self::Abbreviation(NamedZone(zone)) => {
                zone.info(timestamp).offset
            }
        }
    }

    /// The instant of a local time, given as local seconds since
    /// 1970-01-01 00:00:00.
    fn to_instant(&self, local: i64) -> i64 {
        match self {
            Self::Named(NamedZone(zone)) => zone.to_instant(local, Hint::None),
            fixed => local - i64::from(fixed.offset_at(0)),
        }
    }

    /// `getName()`.
    pub fn name(&self) -> String {
        DateTimeZone::from(self).get_name()
    }

    /// `timezone_type` of `(array) $date`: 1 offset, 2 abbreviation, 3
    /// identifier.
    pub const fn timezone_type(&self) -> i64 {
        match self {
            Self::Offset(_) => 1,
            Self::Zulu | Self::Gmt | Self::Abbreviation(_) => 2,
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
        let days = civil::days_from_civil(year, month, 1) + fields.day - 1;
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
        let (year, month, day) = civil::civil_from_days(local.div_euclid(86_400));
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

    /// `format($format)`.
    pub fn format(&self, format: &str) -> String {
        date::DateTimeImmutable::from(self).format(format)
    }
}

impl From<&DateTimeImmutable> for date::DateTimeImmutable {
    fn from(date: &DateTimeImmutable) -> Self {
        Self::from_parts(date.timestamp, date.microsecond, (&date.zone).into())
    }
}

impl From<&date::DateTimeImmutable> for DateTimeImmutable {
    fn from(date: &date::DateTimeImmutable) -> Self {
        Self::from_timestamp(
            date.get_timestamp(),
            date.get_microsecond(),
            date.get_timezone().into(),
        )
    }
}

/// `gmdate($format, $timestamp)`: `format()` in UTC, with `T` written as
/// "GMT".
pub fn gmdate(format: &str, timestamp: i64) -> String {
    date::gmdate(format, timestamp)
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

    fn methods(&self) -> Vec<String> {
        METHODS.map(str::to_owned).to_vec()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let answer = methods::call(
            Self::CLASS,
            &date::DateTimeImmutable::from(self),
            name,
            arguments,
        )?;
        Some(answer.map(|answer| match answer {
            Answer::Value(value) => value,
            Answer::Changed(date) => Self::from(&date).object(),
        }))
    }

    fn compare_to(&self, other: &dyn PhpObject) -> Option<Ordering> {
        Some(instant(self)?.cmp(&instant(other)?))
    }
}

/// A mutable `DateTime`: one object whose instant and zone methods such
/// as `setTimezone()` change in place (PHP's `clone` is
/// [`DateTime::deep_clone`]). A Rust clone is another handle of the same date.
#[derive(Debug, Clone)]
#[expect(
    clippy::disallowed_types,
    reason = "a method that changes the date gives an object with the same date"
)]
pub struct DateTime(Arc<Mutex<DateTimeImmutable>>);

impl DateTime {
    pub const CLASS: &'static str = "DateTime";

    #[expect(clippy::disallowed_types, reason = "see the type")]
    pub fn new(date: DateTimeImmutable) -> Self {
        Self(Arc::new(Mutex::new(date)))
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

    fn methods(&self) -> Vec<String> {
        METHODS.map(str::to_owned).to_vec()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let answer = methods::call(
            Self::CLASS,
            &date::DateTimeImmutable::from(&self.get()),
            name,
            arguments,
        )?;
        Some(answer.map(|answer| match answer {
            Answer::Value(value) => value,
            Answer::Changed(date) => {
                self.set((&date).into());
                Value::new_object(self.clone())
            }
        }))
    }

    fn compare_to(&self, other: &dyn PhpObject) -> Option<Ordering> {
        Some(instant(self)?.cmp(&instant(other)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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

    #[test]
    fn dates_of_both_modules_compare() {
        let date = DateTime::object(DateTimeImmutable::from_timestamp(60, 0, TimeZone::Utc));
        let same = date::DateTimeImmutable::create_from_timestamp(60).unwrap();
        let same = Value::new_object(same);
        assert_eq!(ops::compare(&date, &same), Ordering::Equal);
        assert_eq!(ops::compare(&same, &date), Ordering::Equal);
    }
}
