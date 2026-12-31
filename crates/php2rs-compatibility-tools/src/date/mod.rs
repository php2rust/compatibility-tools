//! PHP's date extension: `DateTimeImmutable`, `DateTimeZone`, the date
//! text parser behind the constructor and `modify()`, `format()`,
//! `createFromFormat()`, `add()`/`sub()`/`diff()`, `DatePeriod` and the
//! default time zone. Written from the PHP
//! manual and from the answers PHP 8.4.27 gave in the oracle
//! (`tests/data/php_date.json`); no PHP source code is used.
//!
//! Moved from symfony-rs's symfony-clock crate (`symfony_clock::php`),
//! which now re-exports this crate.
//!
//! Upstream: none

pub(crate) mod civil;
mod datetime;
mod error;
mod format;
pub(crate) mod from_format;
mod interval;
pub(crate) mod methods;
pub mod object;
mod parse;
pub mod period;
mod relative;
pub(crate) mod zone;
mod zone_list;

use std::collections::BTreeMap;

pub use datetime::{DateTimeImmutable, Timestamp, system_now};
pub use error::DateError;
pub use format::gmdate;
pub use from_format::{FormatError, LastErrors};
pub use interval::DateDiff;
pub use period::{DatePeriod, PeriodEnd, PeriodInterval};
pub use relative::RelativeInterval;
pub use zone::{DateTimeZone, Transition, date_default_timezone_get, date_default_timezone_set};
pub use zone_list::{Location, ValueError};

/// What `date_parse($datetime)` returns; `None` is PHP's `false`.
#[derive(Debug, Clone, Default)]
pub struct DateParse {
    pub year: Option<i64>,
    pub month: Option<i64>,
    pub day: Option<i64>,
    pub hour: Option<i64>,
    pub minute: Option<i64>,
    pub second: Option<i64>,
    /// `fraction`, in microseconds.
    pub fraction: Option<i64>,
    /// `warnings`: each position and its last message.
    pub warnings: BTreeMap<usize, &'static str>,
    /// `warning_count`: also the warnings that another one replaced.
    pub warning_count: usize,
    /// `errors`: each position and its last message.
    pub errors: BTreeMap<usize, &'static str>,
    /// `error_count`: also the errors that another one replaced.
    pub error_count: usize,
    /// `is_localtime`: whether the text has a zone, also an unknown one.
    pub is_localtime: bool,
    /// The zone (`zone_type`, `zone`, `is_dst`, `tz_abbr` and `tz_id`).
    pub zone: Option<DateTimeZone>,
    /// `relative`, when the text has a relative part.
    pub relative: Option<ParsedRelative>,
}

/// The `relative` part of [`DateParse`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParsedRelative {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    /// `weekday`: 0 is Sunday.
    pub weekday: Option<i64>,
    /// `weekdays`: a number of working days.
    pub weekdays: Option<i64>,
    /// `first_day_of_month` or `last_day_of_month`.
    pub day_of_month: Option<DayOfMonth>,
}

/// The day that `first day of` or `last day of` names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayOfMonth {
    First,
    Last,
}

/// `date_parse($datetime)`.
pub fn date_parse(datetime: &str) -> DateParse {
    let scan = parse::scan(datetime);
    let p = scan.parsed;
    let notices = |list: &[parse::Notice]| {
        list.iter()
            .map(|notice| (notice.position, notice.message))
            .collect()
    };
    let r = p.relative;
    DateParse {
        year: p.year,
        month: p.month,
        day: p.day,
        hour: p.hour,
        minute: p.minute,
        second: p.second,
        fraction: p.fraction,
        warnings: notices(&scan.warnings),
        warning_count: scan.warnings.len(),
        errors: notices(&scan.errors),
        error_count: scan.errors.len(),
        is_localtime: p.is_localtime,
        zone: p.zone,
        relative: p.have_relative.then(|| ParsedRelative {
            year: r.year,
            month: r.month,
            day: r.day,
            hour: r.hour,
            minute: r.minute,
            second: r.second,
            weekday: r.weekday.map(|weekday| weekday.day),
            weekdays: r.weekdays,
            day_of_month: match r.day_of {
                parse::DayOf::None => None,
                parse::DayOf::First => Some(DayOfMonth::First),
                parse::DayOf::Last => Some(DayOfMonth::Last),
            },
        }),
    }
}
