//! `IntlDateFormatter`: `new IntlDateFormatter($locale, $dateType,
//! $timeType, $timezone, $calendar, $pattern)`, `format()`, the getters and
//! `setCalendar()`.
//!
//! Upstream: none (PHP's ext/intl)

use icu_calendar::AnyCalendarKind;
use icu_calendar::preferences::CalendarPreferences;
use icu_time::TimeZone;
use jiff::tz::{Offset, TimeZone as JiffZone};

use crate::date_pattern::{Compiled, Instant};
use crate::date_patterns::{self, STYLES};
use crate::{Error, IntlCalendar, week};

/// The formatter's time zone.
#[derive(Debug, Clone)]
struct Zone {
    /// The identifier as given.
    id: String,
    /// For the local time.
    tz: JiffZone,
    /// For the names.
    icu: TimeZone,
}

/// The `$calendar` of `new IntlDateFormatter()` and `setCalendar()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Calendar {
    /// `IntlDateFormatter::GREGORIAN` or `TRADITIONAL`.
    Type(i32),
    /// An `IntlCalendar` (cloned, as ICU clones it).
    Object(IntlCalendar),
}

/// `IntlDateFormatter`.
#[derive(Debug)]
pub struct IntlDateFormatter {
    locale: &'static str,
    /// The locale string it was made with (its calendar's locale).
    requested: String,
    date_type: i32,
    time_type: i32,
    /// `getCalendar()`: `None` (PHP's `false`) for a calendar object.
    calendar: Option<i32>,
    /// `getCalendarObject()`, its zone aside (the formatter's).
    calendar_object: IntlCalendar,
    zone: Zone,
    pattern: String,
    compiled: Compiled,
}

/// The index of a date or time type in a locale's style patterns.
const fn style_index(style: i32) -> Option<usize> {
    match style {
        IntlDateFormatter::NONE => Some(0),
        IntlDateFormatter::FULL => Some(1),
        IntlDateFormatter::LONG => Some(2),
        IntlDateFormatter::MEDIUM => Some(3),
        IntlDateFormatter::SHORT => Some(4),
        _ => None,
    }
}

/// `GMT`, `GMT+h`, `GMT+hh`, `GMT+hh:mm`, `GMT+hhmm` (either sign): ICU's
/// custom zones, in seconds east of UTC.
fn custom_offset(id: &str) -> Option<i32> {
    let rest = id.strip_prefix("GMT")?;
    if rest.is_empty() {
        return Some(0);
    }
    let sign = match rest.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits = &rest[1..];
    let (h, m) = match digits.split_once(':') {
        Some((h, m)) if (1..=2).contains(&h.len()) && m.len() == 2 => (h, m),
        None if (1..=2).contains(&digits.len()) => (digits, "0"),
        None if digits.len() == 4 => digits.split_at(2),
        _ => return None,
    };
    if !h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m): (i32, i32) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 23 && m <= 59).then_some(sign * (h * 3600 + m * 60))
}

/// Whether ICU knows a zone (an `IntlCalendar`'s); `Error::Unsupported`
/// for one it does not.
pub fn check_zone(id: &str) -> Result<(), Error> {
    zone(id)
        .map(drop)
        .map_err(|_| Error::Unsupported(format!("the time zone \"{id}\" of an IntlCalendar")))
}

fn zone(id: &str) -> Result<Zone, Error> {
    let no_zone = || {
        Error::IntlException(format!(
            "datefmt_create: No such time zone: '{id}': U_ILLEGAL_ARGUMENT_ERROR"
        ))
    };
    if let Some(seconds) = custom_offset(id) {
        let offset = Offset::from_seconds(seconds).map_err(|_| no_zone())?;
        return Ok(Zone {
            id: id.to_owned(),
            tz: JiffZone::fixed(offset),
            icu: if seconds == 0 {
                TimeZone::from_iana_id("Etc/GMT")
            } else {
                TimeZone::UNKNOWN
            },
        });
    }
    let tz = JiffZone::get(id).map_err(|_| no_zone())?;
    Ok(Zone {
        id: id.to_owned(),
        tz,
        icu: TimeZone::from_iana_id(id),
    })
}

impl IntlDateFormatter {
    pub const NONE: i32 = -1;
    pub const FULL: i32 = 0;
    pub const LONG: i32 = 1;
    pub const MEDIUM: i32 = 2;
    pub const SHORT: i32 = 3;
    pub const PATTERN: i32 = -2;
    pub const RELATIVE_FULL: i32 = 128;
    pub const RELATIVE_LONG: i32 = 129;
    pub const RELATIVE_MEDIUM: i32 = 130;
    pub const RELATIVE_SHORT: i32 = 131;
    pub const TRADITIONAL: i32 = 0;
    pub const GREGORIAN: i32 = 1;

    /// `new IntlDateFormatter($locale, $dateType, $timeType, $timezone,
    /// $calendar, $pattern)`. `None` (or `""`) for the locale is
    /// `Locale::getDefault()`; `None` for the zone is
    /// `date_default_timezone_get()`; `None` for the calendar is
    /// `GREGORIAN`; `None` or `""` for the pattern is the locale's pattern
    /// for the date and time types.
    ///
    /// # Errors
    ///
    /// PHP's `IntlException` and `ValueError`; `Error::Unsupported` for
    /// what this port does not format (README.md, Differences).
    pub fn new(
        locale: Option<&str>,
        date_type: i32,
        time_type: i32,
        timezone: Option<&str>,
        calendar: Option<i32>,
        pattern: Option<&str>,
    ) -> Result<Self, Error> {
        Self::create(
            locale,
            date_type,
            time_type,
            timezone,
            Calendar::Type(calendar.unwrap_or(Self::GREGORIAN)),
            pattern,
        )
    }

    /// `new IntlDateFormatter($locale, $dateType, $timeType, $timezone,
    /// $calendar, $pattern)` with an `IntlCalendar`: the formatter's zone
    /// is `$timezone`, or the calendar's for `None`.
    ///
    /// # Errors
    ///
    /// As [`Self::new`]; `Error::Unsupported` for a calendar other than
    /// the Gregorian one.
    pub fn new_with_calendar(
        locale: Option<&str>,
        date_type: i32,
        time_type: i32,
        timezone: Option<&str>,
        calendar: IntlCalendar,
        pattern: Option<&str>,
    ) -> Result<Self, Error> {
        Self::create(
            locale,
            date_type,
            time_type,
            timezone,
            Calendar::Object(calendar),
            pattern,
        )
    }

    fn create(
        locale: Option<&str>,
        date_type: i32,
        time_type: i32,
        timezone: Option<&str>,
        calendar: Calendar,
        pattern: Option<&str>,
    ) -> Result<Self, Error> {
        let locale = match locale {
            Some(l) if !l.is_empty() => l.to_owned(),
            _ => php_intl::Locale::get_default(),
        };
        if locale.len() > php_intl::MAX_LOCALE_LEN {
            return Err(Error::IntlException(format!(
                "Locale string too long, should be no longer than {} characters: U_ILLEGAL_ARGUMENT_ERROR",
                php_intl::MAX_LOCALE_LEN
            )));
        }
        let relative = |t: i32| (Self::RELATIVE_FULL..=Self::RELATIVE_SHORT).contains(&t);
        for (t, what) in [(date_type, "date"), (time_type, "time")] {
            if relative(t) {
                return Err(Error::Unsupported(
                    "the RELATIVE_* date types (ICU's relative day names)".to_owned(),
                ));
            }
            if style_index(t).is_none() && t != Self::PATTERN {
                return Err(Error::IntlException(format!(
                    "datefmt_create: invalid {what} format style: U_ILLEGAL_ARGUMENT_ERROR"
                )));
            }
        }
        let zone_id = match (timezone, &calendar) {
            (Some(z), _) => z.to_owned(),
            (None, Calendar::Object(c)) => c.get_time_zone_id().to_owned(),
            (None, Calendar::Type(_)) => php_date::date_default_timezone_get().get_name(),
        };
        let zone = zone(&zone_id)?;
        if let Calendar::Type(c) = calendar
            && c != Self::GREGORIAN
            && c != Self::TRADITIONAL
        {
            return Err(Error::IntlException("datefmt_create: Invalid value for calendar type; it must be one of IntlDateFormatter::TRADITIONAL (locale's default calendar) or IntlDateFormatter::GREGORIAN. Alternatively, it can be an IntlCalendar object: U_ILLEGAL_ARGUMENT_ERROR".to_owned()));
        }
        let invalid = || {
            Error::ValueError(format!(
                "IntlDateFormatter::__construct(): Argument #1 ($locale) \"{locale}\" is invalid"
            ))
        };
        let resolved = date_patterns::resolve(&locale, invalid)?;
        let mut bcp47 = resolved.id.replace('_', "-");
        if let Some(nu) = &resolved.numbers {
            bcp47.push_str("-u-nu-");
            bcp47.push_str(nu);
        }
        let icu_locale = icu_locale_core::Locale::try_from_str(&bcp47)
            .map_err(|_| Error::Unsupported(format!("the locale \"{locale}\" in ICU4X")))?;
        // The recorded patterns are those of the locale's calendar; with
        // `@calendar=gregorian` they are the Gregorian calendar's, the
        // same where that is the locale's.
        if resolved.gregorian_keyword {
            let kind = AnyCalendarKind::try_new(CalendarPreferences::from(&icu_locale))
                .unwrap_or(AnyCalendarKind::Gregorian);
            if kind != AnyCalendarKind::Gregorian {
                return Err(Error::Unsupported(format!(
                    "@calendar=gregorian for \"{locale}\", whose calendar is the {kind:?} one"
                )));
            }
        }
        let pattern = match pattern {
            Some(p) if !p.is_empty() => p.to_owned(),
            _ => match (style_index(date_type), style_index(time_type)) {
                (Some(d), Some(t)) => resolved
                    .patterns
                    .get(d * 5 + t)
                    .copied()
                    .unwrap_or_default()
                    .to_owned(),
                _ => String::new(),
            },
        };
        debug_assert_eq!(resolved.patterns.len(), STYLES);
        let (calendar, calendar_object) = Self::calendar_of(&locale, &icu_locale, calendar)?;
        let gmt = [0, 1, 2].map(|i| resolved.gmt.get(i).copied().unwrap_or_default().to_owned());
        let compiled = Compiled::new(
            &pattern,
            &icu_locale,
            calendar_object.week(),
            gmt,
            resolved.names,
        )?;
        Ok(Self {
            locale: date_patterns::actual(resolved.id),
            requested: locale,
            date_type,
            time_type,
            calendar,
            calendar_object,
            zone,
            pattern,
            compiled,
        })
    }

    /// The calendar a formatter of a locale formats with: `getCalendar()`
    /// and its calendar object. Only the Gregorian calendar is written.
    fn calendar_of(
        locale: &str,
        icu_locale: &icu_locale_core::Locale,
        calendar: Calendar,
    ) -> Result<(Option<i32>, IntlCalendar), Error> {
        match calendar {
            Calendar::Type(c) => {
                if c == Self::TRADITIONAL {
                    let kind = AnyCalendarKind::try_new(CalendarPreferences::from(icu_locale))
                        .unwrap_or(AnyCalendarKind::Gregorian);
                    if kind != AnyCalendarKind::Gregorian {
                        return Err(Error::Unsupported(format!(
                            "the {kind:?} calendar (TRADITIONAL for \"{locale}\")"
                        )));
                    }
                }
                let object = IntlCalendar::of(locale, Some("gregorian"), String::new())?;
                Ok((Some(c), object))
            }
            Calendar::Object(object) => {
                if object.get_type() != "gregorian" {
                    return Err(Error::Unsupported(format!(
                        "the {} calendar (an IntlCalendar)",
                        object.get_type()
                    )));
                }
                Ok((None, object))
            }
        }
    }

    /// `setCalendar($calendar)`: `false` for a type other than
    /// `GREGORIAN` and `TRADITIONAL`. A calendar object brings its zone.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a calendar other than the Gregorian one.
    pub fn set_calendar(&mut self, calendar: Calendar) -> Result<bool, Error> {
        if let Calendar::Type(c) = calendar
            && c != Self::GREGORIAN
            && c != Self::TRADITIONAL
        {
            return Ok(false);
        }
        if let Calendar::Object(object) = &calendar {
            self.zone = zone(object.get_time_zone_id())?;
        }
        let icu_locale = self.compiled.locale().clone();
        let (calendar, object) = Self::calendar_of(&self.requested, &icu_locale, calendar)?;
        self.compiled.set_week(object.week());
        self.calendar = calendar;
        self.calendar_object = object;
        Ok(true)
    }

    /// `getPattern()`.
    #[must_use]
    pub fn get_pattern(&self) -> &str {
        &self.pattern
    }

    /// `getLocale(Locale::ACTUAL_LOCALE)`: the locale ICU found the
    /// patterns in (`fr` for `fr_FR`); `root` for the date and time types
    /// `NONE`, as ICU reports it.
    #[must_use]
    pub const fn get_locale(&self) -> &str {
        if self.date_type == Self::NONE && self.time_type == Self::NONE {
            "root"
        } else {
            self.locale
        }
    }

    /// `getDateType()`.
    #[must_use]
    pub const fn get_date_type(&self) -> i32 {
        self.date_type
    }

    /// `getTimeType()`.
    #[must_use]
    pub const fn get_time_type(&self) -> i32 {
        self.time_type
    }

    /// `getCalendar()`: `None` (PHP's `false`) for a calendar object.
    #[must_use]
    pub const fn get_calendar(&self) -> Option<i32> {
        self.calendar
    }

    /// `getCalendarObject()`: a copy, in the formatter's zone.
    #[must_use]
    pub fn get_calendar_object(&self) -> IntlCalendar {
        let mut object = self.calendar_object.clone();
        object.set_time_zone_id(&self.zone.id);
        object
    }

    /// `getTimeZoneId()`.
    #[must_use]
    pub fn get_time_zone_id(&self) -> &str {
        &self.zone.id
    }

    /// `format($timestamp)` with an int or float (seconds since the
    /// epoch): `NAN` formats to `""`.
    pub fn format_timestamp(&self, seconds: f64) -> Result<String, Error> {
        if seconds.is_nan() {
            return Ok(String::new());
        }
        let millis = (seconds * 1000.0).floor();
        // Up to the end of the year 9999 (and a day for the offset).
        if !(-1e15..=253_402_387_200_000.0).contains(&millis) {
            return Err(Error::Unsupported("dates after the year 9999".to_owned()));
        }
        #[expect(
            clippy::cast_possible_truncation,
            reason = "checked to be in range above"
        )]
        self.format_millis(millis as i64)
    }

    /// `format($dateTime)` with a `DateTimeInterface`: its instant, to the
    /// millisecond, in the formatter's zone (not the object's).
    pub fn format_datetime(&self, datetime: &php_date::DateTimeImmutable) -> Result<String, Error> {
        let seconds: i64 = datetime.format("U").parse().unwrap_or(0);
        let micros: i64 = datetime.format("u").parse().unwrap_or(0);
        self.format_millis(seconds * 1000 + micros / 1000)
    }

    fn format_millis(&self, millis: i64) -> Result<String, Error> {
        // The zone's offset from jiff (its rules go on past the end of its
        // range, 9999-12-30 22:00 UTC); the local time from that.
        let clamped = millis.clamp(
            jiff::Timestamp::MIN.as_millisecond(),
            jiff::Timestamp::MAX.as_millisecond(),
        );
        let offset = jiff::Timestamp::from_millisecond(clamped)
            .map_or(0, |ts| self.zone.tz.to_offset(ts).seconds());
        let local = millis + i64::from(offset) * 1000;
        let (days, in_day) = (local.div_euclid(86_400_000), local.rem_euclid(86_400_000));
        let (year, month, day) = week::civil_from_days(days);
        let at = Instant {
            year,
            month,
            day,
            hour: in_day / 3_600_000,
            minute: in_day / 60_000 % 60,
            second: in_day / 1000 % 60,
            millis: in_day % 1000,
            offset,
            epoch_seconds: millis.div_euclid(1000),
        };
        if year > 9999 {
            return Err(Error::Unsupported("dates after the year 9999".to_owned()));
        }
        // ICU's calendar is Julian before 1582-10-15.
        if (at.year, at.month, at.day) < (1582, 10, 15) {
            return Err(Error::Unsupported(
                "dates before 1582-10-15 (ICU's Julian calendar)".to_owned(),
            ));
        }
        self.compiled.format(&at, self.zone.icu, &self.zone.id)
    }
}
