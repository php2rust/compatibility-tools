//! `DateTimeImmutable`: an instant (seconds since the epoch and
//! microseconds) in a [`DateTimeZone`], with the constructor, `modify()`,
//! the setters and the static constructors Clock calls.
//!
//! Local times are computed field by field as PHP does: out-of-range
//! fields roll over, relative offsets are added to the wall-clock fields
//! (also hours and seconds), and a local time is then placed in the zone.
//! A time in a spring-forward gap moves forward by the gap; a time in a
//! fall-back hour takes the occurrence `zone::Hint` names (`modify()` and
//! the setters keep the DST flag of the date they start from, an
//! identifier written in the text asks for DST, and the constructor with
//! a zone argument takes the offset in effect at the local time read as
//! UTC). Recorded from PHP 8.4.27 in tests/data/php.json.
//!
//! `add()`, `sub()` and `diff()` are in `interval.rs`.
//!
//! Upstream: none

use std::cmp::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use super::civil::{self, Fields, from_iso_week};
use super::error::DateError;
use super::format;
use super::from_format::{self, FormatError, LastErrors};
use super::parse::{DayOf, Parsed, Special, Weekday, parse};
use super::zone::{DateTimeZone, Hint, OffsetInfo, date_default_timezone_get};

/// `DateTimeImmutable`. `==` and `<` compare instants, as PHP's do.
#[derive(Debug, Clone)]
pub struct DateTimeImmutable {
    sse: i64,
    us: u32,
    zone: DateTimeZone,
    /// The local time as `setDate()` or `setISODate()` wrote it, when it is
    /// in the gap at the start of daylight saving time: PHP shows it, and
    /// calculates with it, until another method makes a new date.
    written: Option<i64>,
}

/// The `int|float` argument of `createFromTimestamp()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Timestamp {
    Int(i64),
    Float(f64),
}

impl From<i64> for Timestamp {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<f64> for Timestamp {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

/// The system clock: seconds since the epoch and microseconds.
pub fn system_now() -> (i64, u32) {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => (
            i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
            d.subsec_micros(),
        ),
        Err(e) => {
            let d = e.duration();
            let secs = i64::try_from(d.as_secs()).unwrap_or(i64::MAX);
            match d.subsec_micros() {
                0 => (-secs, 0),
                us => (-secs - 1, 1_000_000 - us),
            }
        }
    }
}

fn unsupported(text: &str) -> DateError {
    DateError::unsupported("date text", text)
}

/// `%g`-style text of a float as PHP's argument errors print it:
/// `1.0e+20`, `9.22337e+18`, `NAN`, `-INF`.
pub(crate) fn float_text(value: f64) -> String {
    if value.is_nan() {
        return "NAN".to_owned();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-INF" } else { "INF" }.to_owned();
    }
    let text = format!("{value:.5e}");
    let Some((mantissa, exponent)) = text.split_once('e') else {
        return text;
    };
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..6).contains(&exponent) {
        let digits = usize::try_from(5 - exponent).unwrap_or(0);
        let fixed = format!("{value:.digits$}");
        let fixed = if fixed.contains('.') {
            fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            fixed
        };
        return if fixed.contains('.') {
            fixed
        } else {
            format!("{fixed}.0")
        };
    }
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    let mantissa = if mantissa.contains('.') {
        mantissa.to_owned()
    } else {
        format!("{mantissa}.0")
    };
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{mantissa}e{sign}{:02}", exponent.unsigned_abs())
}

impl DateTimeImmutable {
    /// The instant `sse` seconds and `us` microseconds after the epoch, shown
    /// in `zone`.
    pub const fn from_parts(sse: i64, us: u32, zone: DateTimeZone) -> Self {
        Self {
            sse,
            us,
            zone,
            written: None,
        }
    }

    /// `new DateTimeImmutable($datetime, $timezone)`, on the system clock.
    pub fn new(datetime: &str, timezone: Option<&DateTimeZone>) -> Result<Self, DateError> {
        Self::new_at(datetime, timezone, system_now())
    }

    /// `new DateTimeImmutable()`: now, in the default zone.
    pub fn now() -> Self {
        let (sse, us) = system_now();
        Self::from_parts(sse, us, date_default_timezone_get())
    }

    /// The constructor with "now" given.
    pub(crate) fn new_at(
        datetime: &str,
        timezone: Option<&DateTimeZone>,
        now: (i64, u32),
    ) -> Result<Self, DateError> {
        let text = if datetime.is_empty() { "now" } else { datetime };
        let parsed = parse(text).map_err(|e| DateError::MalformedString(e.message(text)))?;
        let zone = parsed
            .zone
            .clone()
            .or_else(|| timezone.cloned())
            .unwrap_or_else(date_default_timezone_get);
        let hint = match &parsed.zone {
            Some(z) if z.is_identifier() => Hint::Dst(parsed.dst.unwrap_or(true)),
            _ => Hint::None,
        };
        // The clock shows the time of the given zone, also for a text with
        // another one: `now +05:00` moves the instant.
        let clock = timezone
            .cloned()
            .or_else(|| parsed.zone.clone().filter(DateTimeZone::is_identifier))
            .unwrap_or_else(date_default_timezone_get);
        let base = Self::from_parts(now.0, now.1, clock);
        let mut f = base.fields();
        // A text without a year (`Sep 8`) keeps the base's year.
        if let Some(y) = parsed.year {
            f.year = y;
        }
        if let Some(m) = parsed.month {
            f.month = m;
        }
        if let Some(d) = parsed.day {
            f.day = d;
        }
        if let Some(h) = parsed.hour {
            f.hour = h;
            f.minute = parsed.minute.unwrap_or(0);
            f.second = parsed.second.unwrap_or(0);
            f.microsecond = parsed.fraction.unwrap_or(0);
        } else if parsed.have_date {
            (f.hour, f.minute, f.second, f.microsecond) = (0, 0, 0, 0);
        } else if parsed.year.is_some() {
            // Only a year: the time of the clock, without its fraction.
            f.microsecond = 0;
        }
        Self::build(f, &parsed, zone, hint).ok_or_else(|| unsupported(text))
    }

    /// Adds the relative part and places the local time in the zone.
    pub(crate) fn build(
        mut f: Fields,
        parsed: &Parsed,
        zone: DateTimeZone,
        hint: Hint,
    ) -> Option<Self> {
        let mut r = parsed.relative;
        // `first monday of next month`: day 1 of that month (of the month
        // after for `last friday of`) before the day name is applied.
        match r.special {
            Special::None => {}
            Special::DayOfWeekInMonth => {
                f.day = 1;
                f.month = f.month.checked_add(r.month)?;
                r.month = 0;
            }
            Special::LastDayOfWeekInMonth => {
                f.day = 1;
                f.month = f.month.checked_add(r.month)?.checked_add(1)?;
                r.month = 0;
            }
        }
        Self::to_day_of(&mut f, r.day_of)?;
        // The 30th of February is a day of March before anything is added.
        let (local, microsecond) = f.to_local()?;
        f = Fields::from_local(local, microsecond);
        if let Some(weekday) = r.weekday {
            f = Self::to_weekday(f, weekday, r.day)?;
        }
        f.year = f.year.checked_add(r.year)?;
        f.month = f.month.checked_add(r.month)?;
        f.day = f.day.checked_add(r.day)?;
        f.hour = f.hour.checked_add(r.hour)?;
        f.minute = f.minute.checked_add(r.minute)?;
        f.second = f.second.checked_add(r.second)?;
        f.microsecond = f.microsecond.checked_add(r.microsecond)?;
        Self::to_day_of(&mut f, r.day_of)?;
        if let Some(weekdays) = r.weekdays {
            f = Self::add_weekdays(f, weekdays)?;
        }
        Self::from_fields(f, zone, hint)
    }

    /// `first day of` / `last day of`: day 1, or day 0 of the next month.
    fn to_day_of(f: &mut Fields, day_of: DayOf) -> Option<()> {
        match day_of {
            DayOf::None => {}
            DayOf::First => f.day = 1,
            DayOf::Last => {
                f.day = 0;
                f.month = f.month.checked_add(1)?;
            }
        }
        Some(())
    }

    /// Moves the date by a number of working days. No days is the date
    /// itself, or the Monday after a weekend.
    fn add_weekdays(f: Fields, weekdays: i64) -> Option<Fields> {
        let (local, microsecond) = f.to_local()?;
        let mut day = local.div_euclid(civil::SECONDS_PER_DAY);
        let is_weekend = |day: i64| matches!(civil::weekday(day), 0 | 6);
        let step = if weekdays < 0 { -1 } else { 1 };
        // Five working days are a week.
        day = day.checked_add((weekdays / 5).checked_mul(7)?)?;
        let mut rest = weekdays % 5;
        if rest == 0 {
            // From a weekend, the fifth working day is before the next one.
            let back = if weekdays == 0 { 1 } else { -step };
            while is_weekend(day) {
                day += back;
            }
        }
        while rest != 0 {
            day += step;
            if !is_weekend(day) {
                rest -= step;
            }
        }
        let time = local.rem_euclid(civil::SECONDS_PER_DAY);
        let local = day.checked_mul(civil::SECONDS_PER_DAY)?.checked_add(time)?;
        Some(Fields::from_local(local, microsecond))
    }

    /// Moves the date of `f` to a day name, as PHP does before it adds
    /// the relative offsets (`day` is the relative day offset).
    fn to_weekday(f: Fields, weekday: Weekday, day: i64) -> Option<Fields> {
        // The day of the week of the date the fields give, rolled over.
        let (local, microsecond) = f.to_local()?;
        let current = civil::weekday(local.div_euclid(civil::SECONDS_PER_DAY));
        let mut target = weekday.day;
        if weekday.behavior == 2 {
            // A Monday-based week: Sunday ends it.
            if current == 0 && target != 0 {
                target -= 7;
            }
            if target == 0 && current != 0 {
                target = 7;
            }
        } else if target < 0 {
            // `monday ago`: the day in the week (from Sunday) before.
            target = -target - 7;
        } else if (day < 0 && target < current)
            || (day >= 0 && target - current <= -i64::from(weekday.behavior))
        {
            target += 7;
        }
        let days = (target - current).checked_mul(civil::SECONDS_PER_DAY)?;
        Some(Fields::from_local(local.checked_add(days)?, microsecond))
    }

    /// The instant of local fields in a zone.
    pub(crate) fn from_fields(f: Fields, zone: DateTimeZone, hint: Hint) -> Option<Self> {
        let (local, us) = f.to_local()?;
        let sse = zone.to_instant(local, hint);
        Some(Self::from_parts(sse, us, zone))
    }

    pub(crate) fn zone_info(&self) -> OffsetInfo {
        self.zone.info(self.sse)
    }

    pub(crate) fn local_seconds(&self, info: &OffsetInfo) -> i64 {
        self.written
            .unwrap_or_else(|| self.sse.saturating_add(i64::from(info.offset)))
    }

    /// The local calendar fields.
    pub(crate) fn fields(&self) -> Fields {
        let info = self.zone_info();
        Fields::from_local(self.local_seconds(&info), self.us)
    }

    pub(crate) const fn zone(&self) -> &DateTimeZone {
        &self.zone
    }

    /// `modify($modifier)`.
    pub fn modify(&self, modifier: &str) -> Result<Self, DateError> {
        let parsed = parse(modifier).map_err(|e| {
            DateError::MalformedString(format!(
                "DateTimeImmutable::modify(): {}",
                e.message(modifier)
            ))
        })?;
        let info = self.zone_info();
        let mut f = Fields::from_local(self.local_seconds(&info), self.us);
        let zone = if parsed.is_epoch() {
            DateTimeZone::offset(0)
        } else {
            self.zone.clone()
        };
        // A text without a year (`Sep 8`) keeps the base's year.
        if let Some(y) = parsed.year {
            f.year = y;
        }
        if let Some(m) = parsed.month {
            f.month = m;
        }
        if let Some(d) = parsed.day {
            f.day = d;
        }
        if let Some(h) = parsed.hour {
            f.hour = h;
            f.minute = parsed.minute.unwrap_or(0);
            f.second = parsed.second.unwrap_or(0);
        }
        if let Some(us) = parsed.fraction {
            f.microsecond = us;
        }
        Self::build(f, &parsed, zone, Hint::Dst(info.dst)).ok_or_else(|| unsupported(modifier))
    }

    /// `format($format)`.
    pub fn format(&self, format: &str) -> String {
        format::format(self, format)
    }

    /// `getTimestamp()`.
    pub const fn get_timestamp(&self) -> i64 {
        self.sse
    }

    /// `getMicrosecond()`.
    pub const fn get_microsecond(&self) -> u32 {
        self.us
    }

    /// `getOffset()`.
    pub fn get_offset(&self) -> i32 {
        self.zone_info().offset
    }

    /// `getTimezone()`.
    pub fn get_timezone(&self) -> DateTimeZone {
        self.zone.clone()
    }

    /// `setTimezone($timezone)`: the same instant in another zone.
    #[must_use]
    pub fn set_timezone(&self, timezone: &DateTimeZone) -> Self {
        Self::from_parts(self.sse, self.us, timezone.clone())
    }

    /// `setTimestamp($timestamp)`: microseconds become 0.
    #[must_use]
    pub fn set_timestamp(&self, timestamp: i64) -> Self {
        Self::from_parts(timestamp, 0, self.zone.clone())
    }

    fn with_fields(&self, change: impl FnOnce(&mut Fields)) -> Result<Self, DateError> {
        let info = self.zone_info();
        let mut f = Fields::from_local(self.local_seconds(&info), self.us);
        change(&mut f);
        let range = || DateError::Unsupported("date out of the supported range".to_owned());
        Self::from_fields(f, self.zone.clone(), Hint::Dst(info.dst)).ok_or_else(range)
    }

    /// `setTime($hour, $minute, $second, $microsecond)`.
    pub fn set_time(
        &self,
        hour: i64,
        minute: i64,
        second: i64,
        microsecond: i64,
    ) -> Result<Self, DateError> {
        self.with_fields(|f| {
            (f.hour, f.minute, f.second, f.microsecond) = (hour, minute, second, microsecond);
        })
    }

    /// The time of this date on another day. A time in a gap stays as
    /// written, with the offset after the gap.
    fn with_date(&self, year: i64, month: i64, day: i64) -> Result<Self, DateError> {
        let mut date = self.with_fields(|f| (f.year, f.month, f.day) = (year, month, day))?;
        let mut f = self.fields();
        (f.year, f.month, f.day) = (year, month, day);
        date.written = f
            .to_local()
            .map(|(local, _)| local)
            .filter(|local| date.zone.in_gap(*local));
        Ok(date)
    }

    /// `setDate($year, $month, $day)`.
    pub fn set_date(&self, year: i64, month: i64, day: i64) -> Result<Self, DateError> {
        self.with_date(year, month, day)
    }

    /// `setISODate($year, $week, $dayOfWeek)`.
    pub fn set_iso_date(&self, year: i64, week: i64, day_of_week: i64) -> Result<Self, DateError> {
        if year.unsigned_abs() > 1 << 40
            || week.unsigned_abs() > 1 << 40
            || day_of_week.unsigned_abs() > 1 << 40
        {
            return Err(DateError::Unsupported(
                "date out of the supported range".to_owned(),
            ));
        }
        let days = from_iso_week(year, week, day_of_week);
        self.with_date(1970, 1, 1 + days)
    }

    /// `setMicrosecond($microsecond)` of `DateTimeImmutable`.
    pub fn set_microsecond(&self, microsecond: i64) -> Result<Self, DateError> {
        match u32::try_from(microsecond) {
            Ok(us) if us <= 999_999 => Ok(Self { us, ..self.clone() }),
            _ => Err(DateError::Range(format!(
                "DateTimeImmutable::setMicrosecond(): Argument #1 ($microsecond) must be between 0 and 999999, {microsecond} given"
            ))),
        }
    }

    /// `createFromTimestamp($timestamp)`: zone `+00:00`.
    pub fn create_from_timestamp(timestamp: impl Into<Timestamp>) -> Result<Self, DateError> {
        let zone = DateTimeZone::offset(0);
        match timestamp.into() {
            Timestamp::Int(seconds) => Ok(Self::from_parts(seconds, 0, zone)),
            Timestamp::Float(value) => {
                // -2^63 <= value < 2^63, the range PHP states.
                #[allow(clippy::cast_precision_loss)]
                let limit = i64::MAX as f64;
                if !value.is_finite() || value < -limit || value >= limit {
                    return Err(DateError::Range(format!(
                        "DateTimeImmutable::createFromTimestamp(): Argument #1 ($timestamp) must be a finite number between -9223372036854775808 and 9223372036854775807.999999, {} given",
                        float_text(value)
                    )));
                }
                let floor = value.floor();
                #[allow(clippy::cast_possible_truncation)]
                let mut seconds = floor as i64;
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let mut us = ((value - floor) * 1e6).round() as u32;
                if us >= 1_000_000 {
                    seconds = seconds.saturating_add(1);
                    us -= 1_000_000;
                }
                Ok(Self::from_parts(seconds, us, zone))
            }
        }
    }

    /// `createFromFormat($format, $datetime, $timezone)`. PHP's `false`
    /// is [`FormatError::Failed`], with what `getLastErrors()` holds.
    pub fn create_from_format(
        format: &str,
        datetime: &str,
        timezone: Option<&DateTimeZone>,
    ) -> Result<Self, FormatError> {
        from_format::create_from_format(
            format.as_bytes(),
            datetime.as_bytes(),
            timezone,
            system_now(),
        )
        .map(|(date, _)| date)
    }

    /// `createFromFormat($format, $datetime, $timezone)` with what
    /// `getLastErrors()` holds after a parse that gives a date: its
    /// warnings (an invalid date or time, trailing data after `+`).
    pub fn create_from_format_with_errors(
        format: &str,
        datetime: &str,
        timezone: Option<&DateTimeZone>,
    ) -> Result<(Self, LastErrors), FormatError> {
        from_format::create_from_format(
            format.as_bytes(),
            datetime.as_bytes(),
            timezone,
            system_now(),
        )
    }

    /// `createFromInterface($object)`.
    pub fn create_from_interface(object: &Self) -> Self {
        object.clone()
    }

    /// `__unserialize((array) $date)`: the local time and zone copied
    /// without DST information (see `Hint::None`).
    #[must_use]
    pub fn copy_through_local_time(&self) -> Self {
        Self::from_fields(self.fields(), self.zone.clone(), Hint::None)
            .unwrap_or_else(|| self.clone())
    }
}

impl PartialEq for DateTimeImmutable {
    fn eq(&self, other: &Self) -> bool {
        (self.sse, self.us) == (other.sse, other.us)
    }
}

impl PartialOrd for DateTimeImmutable {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some((self.sse, self.us).cmp(&(other.sse, other.us)))
    }
}
