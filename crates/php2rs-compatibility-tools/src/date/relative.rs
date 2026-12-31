//! `DateInterval::createFromDateString()`, `add()` of such an interval and
//! the steps of a `DatePeriod`.
//!
//! Written from the PHP manual and from what PHP 8.4.27 answered in the
//! oracle (`oracle/recorders/php_date_relative.php`,
//! `tests/data/relative.json`):
//!
//! - `createFromDateString($text)` keeps the relative part of the text
//!   (offsets, `first day of`/`last day of`, day names such as `monday`,
//!   `next tuesday` or `first monday of`); a text with a date, a time or a
//!   zone is `String '...' contains non-relative elements`, a malformed
//!   one `Unknown or bad format (...) at position N (c): ...`, both
//!   `\DateMalformedIntervalStringException`.
//! - A `DatePeriod` step applies the whole relative part to the
//!   wall-clock fields of the current date: the month of `first monday
//!   of`, then the day name, then the offsets, then `first day of`/`last
//!   day of`. A date already on the named day stays there for `monday`
//!   and `this monday` and moves a week for `next monday`; `next week`
//!   goes to the Monday of the next Monday-based week.
//! - `add()` does the same, but drops `first day of`/`last day of` when
//!   the text has no day name, as PHP does.
//!
//! Upstream: none

use super::datetime::DateTimeImmutable;
use super::error::DateError;
use super::parse::{DayOf, Parsed, Relative, Special, parse};
use super::zone::Hint;
use crate::value::date_interval::DateInterval;

/// A `DateInterval` made by `createFromDateString()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelativeInterval {
    text: String,
    relative: Relative,
}

/// The `y`, `m`, `d`, `h`, `i`, `s` and `f` (in microseconds) properties
/// of an interval made from a text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RelativeFields {
    pub y: i64,
    pub m: i64,
    pub d: i64,
    pub h: i64,
    pub i: i64,
    pub s: i64,
    pub f: i64,
}

impl RelativeInterval {
    /// `DateInterval::createFromDateString($datetime)`.
    pub fn create_from_date_string(datetime: &str) -> Result<Self, DateError> {
        let parsed = parse(datetime)
            .map_err(|e| DateError::MalformedIntervalString(e.interval_message(datetime)))?;
        if parsed.have_date || parsed.have_time || parsed.have_zone {
            return Err(DateError::MalformedIntervalString(format!(
                "String '{datetime}' contains non-relative elements"
            )));
        }
        Ok(Self {
            text: datetime.to_owned(),
            relative: parsed.relative,
        })
    }

    /// The `date_string` property: the text as given.
    pub fn date_string(&self) -> &str {
        &self.text
    }

    /// The `y`... `f` properties.
    pub const fn fields(&self) -> RelativeFields {
        let r = &self.relative;
        RelativeFields {
            y: r.year,
            m: r.month,
            d: r.day,
            h: r.hour,
            i: r.minute,
            s: r.second,
            f: r.microsecond,
        }
    }

    const fn has_day_name(&self) -> bool {
        self.relative.weekday.is_some()
            || self.relative.weekdays.is_some()
            || !matches!(self.relative.special, Special::None)
    }
}

impl DateTimeImmutable {
    fn apply(&self, relative: Relative, text: &str) -> Result<Self, DateError> {
        let info = self.zone_info();
        let mut parsed = Parsed::default();
        parsed.relative = relative;
        Self::build(
            self.fields(),
            &parsed,
            self.zone().clone(),
            Hint::Dst(info.dst),
        )
        .ok_or_else(|| DateError::unsupported("date out of the supported range for", text))
    }

    /// `add($interval)` for an interval made by `createFromDateString()`.
    pub fn add_relative(&self, interval: &RelativeInterval) -> Result<Self, DateError> {
        let mut relative = interval.relative;
        if !interval.has_day_name() {
            relative.day_of = DayOf::None;
        }
        self.apply(relative, &interval.text)
    }

    /// `sub($interval)` for an interval made by `createFromDateString()`.
    /// PHP refuses the names of days with a warning and keeps the date.
    pub fn sub_relative(&self, interval: &RelativeInterval) -> Result<Self, DateError> {
        if interval.has_day_name() {
            return Err(DateError::unsupported("sub() of", &interval.text));
        }
        let mut relative = interval.relative;
        relative.day_of = DayOf::None;
        for part in [
            &mut relative.year,
            &mut relative.month,
            &mut relative.day,
            &mut relative.hour,
            &mut relative.minute,
            &mut relative.second,
            &mut relative.microsecond,
        ] {
            *part = -*part;
        }
        self.apply(relative, &interval.text)
    }

    /// The date after this one in a `DatePeriod` of an interval made by
    /// `createFromDateString()`.
    pub fn period_step(&self, interval: &RelativeInterval) -> Result<Self, DateError> {
        self.apply(interval.relative, &interval.text)
    }

    /// The date after this one in a `DatePeriod` of an ISO 8601 interval
    /// (`new DateInterval('P1D')`): every field on the wall-clock date.
    pub fn period_step_iso(&self, interval: &DateInterval) -> Result<Self, DateError> {
        let sign = if interval.invert { -1 } else { 1 };
        let relative = Relative {
            year: sign * interval.y,
            month: sign * interval.m,
            day: sign * interval.d,
            hour: sign * interval.h,
            minute: sign * interval.i,
            second: sign * interval.s,
            microsecond: sign * interval.microsecond,
            ..Relative::default()
        };
        self.apply(relative, "DateInterval")
    }
}
