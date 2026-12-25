//! `IntlDateFormatter`: `new IntlDateFormatter($locale, $dateType,
//! $timeType, $timezone, $calendar, $pattern)`, `format()`, the getters and
//! `setCalendar()`.
//!
//! Upstream: none (PHP's ext/intl)

use std::cell::Cell;
use std::sync::OnceLock;

use icu_calendar::AnyCalendarKind;
use icu_calendar::preferences::CalendarPreferences;
use icu_time::TimeZone;
use jiff::tz::{Offset, TimeZone as JiffZone};

use crate::intl_format::date_parse::{Context, Outcome, Symbols};
use crate::intl_format::date_pattern::{Compiled, Instant, ROC_ERA_START};
use crate::intl_format::date_patterns::{self, STYLES};
use crate::intl_format::zone_parse::{Gmt, Name, TimeType};
use crate::intl_format::{Error, IntlCalendar, NumberFormatter, parse_calendar, week};
use crate::{date, intl};

/// The formatter's time zone.
#[derive(Debug, Clone)]
pub(crate) struct Zone {
    /// The identifier as given.
    id: String,
    /// For the local time.
    pub(crate) tz: JiffZone,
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
    /// `isLenient()`.
    lenient: bool,
    /// `getErrorCode()`: 0, or `U_PARSE_ERROR` after a failed parse.
    error: Cell<i32>,
    /// ICU's default century start for two-digit years: milliseconds and
    /// year; `None` for 80 years before now.
    century: Option<(i64, i64)>,
    /// What `parse()` reads besides the pattern, made at its first call.
    parse_data: OnceLock<Result<ParseData, Error>>,
}

/// The names, numbers and zone formats `parse()` matches.
#[derive(Debug)]
struct ParseData {
    symbols: Symbols,
    number: NumberFormatter,
    gmt: Gmt,
    names: Vec<Name>,
}

/// ICU's `U_PARSE_ERROR`.
const U_PARSE_ERROR: i32 = 9;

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

pub(crate) fn zone(id: &str) -> Result<Zone, Error> {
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

/// The Julian day number of 1970-01-01.
const JULIAN_DAY_OF_EPOCH: i64 = 2_440_588;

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
            _ => intl::Locale::get_default(),
        };
        if locale.len() > intl::MAX_LOCALE_LEN {
            return Err(Error::IntlException(format!(
                "Locale string too long, should be no longer than {} characters: U_ILLEGAL_ARGUMENT_ERROR",
                intl::MAX_LOCALE_LEN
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
            (None, Calendar::Type(_)) => date::date_default_timezone_get().get_name(),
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
        let mut compiled = Compiled::new(
            &pattern,
            &icu_locale,
            calendar_object.week(),
            gmt,
            resolved.names,
        )?;
        compiled.set_roc(calendar_object.get_type() == "roc");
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
            lenient: true,
            error: Cell::new(0),
            century: None,
            parse_data: OnceLock::new(),
        })
    }

    /// The calendar a formatter of a locale formats with: `getCalendar()`
    /// and its calendar object. Only the Gregorian calendar and, as a
    /// calendar object, ICU's `roc` calendar (the Gregorian one with the
    /// years of the Republic of China) are written.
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
                if !matches!(object.get_type(), "gregorian" | "roc") {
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
        self.compiled.set_roc(object.get_type() == "roc");
        self.parse_data = OnceLock::new();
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

    /// `getTimeZone()`.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a zone ID `IntlTimeZone` does not read.
    pub fn get_time_zone(&self) -> Result<intl::IntlTimeZone, Error> {
        intl::IntlTimeZone::create_time_zone(&self.zone.id)
            .map_err(|e| Error::Unsupported(e.to_string()))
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
    pub fn format_datetime(&self, datetime: &date::DateTimeImmutable) -> Result<String, Error> {
        let seconds: i64 = datetime.format("U").parse().unwrap_or(0);
        let micros: i64 = datetime.format("u").parse().unwrap_or(0);
        self.format_millis(seconds * 1000 + micros / 1000)
    }

    fn format_millis(&self, millis: i64) -> Result<String, Error> {
        self.error.set(0);
        let proleptic = self.calendar_object.cutover() == parse_calendar::Cutover::PROLEPTIC;
        Self::format_with(&self.compiled, &self.zone, millis, proleptic)
    }

    /// The text of an instant; `proleptic`: the calendar is Gregorian
    /// before 1582-10-15 too (`setGregorianChange(-PHP_FLOAT_MAX)`).
    fn format_with(
        compiled: &Compiled,
        zone: &Zone,
        millis: i64,
        proleptic: bool,
    ) -> Result<String, Error> {
        // The zone's offset from jiff (its rules go on past the end of its
        // range, 9999-12-30 22:00 UTC); the local time from that.
        let clamped = millis.clamp(
            jiff::Timestamp::MIN.as_millisecond(),
            jiff::Timestamp::MAX.as_millisecond(),
        );
        let offset = jiff::Timestamp::from_millisecond(clamped)
            .map_or(0, |ts| zone.tz.to_offset(ts).seconds());
        let local = millis + i64::from(offset) * 1000;
        let (days, in_day) = (local.div_euclid(86_400_000), local.rem_euclid(86_400_000));
        // ICU's calendar is Julian before 1582-10-15, unless it is
        // proleptic.
        let julian =
            !proleptic && days + JULIAN_DAY_OF_EPOCH < parse_calendar::Cutover::DEFAULT.julian_day;
        let (year, month, day) = if julian {
            week::julian_from_days(days)
        } else {
            week::civil_from_days(days)
        };
        let at = Instant {
            days,
            julian,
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
        // In 1582 ICU's year has the ten days fewer the change to the
        // Gregorian calendar takes away.
        if !proleptic && at.year == 1582 && compiled.counts_from_year_start() {
            return Err(Error::Unsupported(
                "the day of year and week fields in 1582 (ICU's Julian calendar)".to_owned(),
            ));
        }
        compiled.format(&at, zone.icu, &zone.id)
    }
}

impl IntlDateFormatter {
    /// `setPattern($pattern)`.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a pattern field this port does not write.
    pub fn set_pattern(&mut self, pattern: &str) -> Result<bool, Error> {
        self.compiled = self.compiled.sibling(pattern)?;
        pattern.clone_into(&mut self.pattern);
        self.parse_data = OnceLock::new();
        Ok(true)
    }

    /// `setTimeZone($timezone)` with a zone identifier, or `None` for
    /// `date_default_timezone_get()`.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a zone ICU does not know.
    pub fn set_time_zone(&mut self, timezone: Option<&str>) -> Result<bool, Error> {
        let id = timezone.map_or_else(
            || date::date_default_timezone_get().get_name(),
            ToOwned::to_owned,
        );
        self.zone = zone(&id)
            .map_err(|_| Error::Unsupported(format!("setTimeZone() with the zone \"{id}\"")))?;
        self.parse_data = OnceLock::new();
        Ok(true)
    }

    /// `setLenient($lenient)`.
    pub const fn set_lenient(&mut self, lenient: bool) {
        self.lenient = lenient;
    }

    /// `isLenient()`.
    #[must_use]
    pub const fn is_lenient(&self) -> bool {
        self.lenient
    }

    /// `getErrorCode()` (and `intl_get_error_code()` after a call on this
    /// formatter): 0, or 9 (`U_PARSE_ERROR`) after a failed `parse()`.
    #[must_use]
    pub const fn get_error_code(&self) -> i32 {
        self.error.get()
    }

    /// `getErrorMessage()`.
    #[must_use]
    pub const fn get_error_message(&self) -> &'static str {
        if self.error.get() == U_PARSE_ERROR {
            "Date parsing failed: U_PARSE_ERROR"
        } else {
            "U_ZERO_ERROR"
        }
    }

    /// Where two-digit years start (ICU's `set2DigitYearStart()`, which
    /// PHP does not offer), in milliseconds since the epoch: ICU's default
    /// is 80 years before now.
    pub fn set_two_digit_year_start(&mut self, millis: i64) {
        let days = millis.div_euclid(86_400_000);
        self.century = Some((millis, week::civil_from_days(days).0));
    }

    /// The default century's start: milliseconds and year, a year of the
    /// `roc` calendar for `roc`.
    fn century(&self, roc: bool) -> (i64, i64) {
        let (millis, year) = self.gregorian_century();
        if roc {
            (millis, year - ROC_ERA_START)
        } else {
            (millis, year)
        }
    }

    fn gregorian_century(&self) -> (i64, i64) {
        if let Some(c) = self.century {
            return c;
        }
        // ICU: `Calendar::add(UCAL_YEAR, -80)` on the current time (UTC).
        let now = jiff::Timestamp::now().as_millisecond();
        let (days, in_day) = (now.div_euclid(86_400_000), now.rem_euclid(86_400_000));
        let (year, month, day) = week::civil_from_days(days);
        let year = year - 80;
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let day = if month == 2 && day == 29 && !leap {
            28
        } else {
            day
        };
        (
            week::days_from_civil(year, month, day) * 86_400_000 + in_day,
            year,
        )
    }

    /// `parse($string, $offset)` of a formatter that is not lenient: the
    /// seconds since the epoch (the milliseconds parsed, truncated), or
    /// `None` (PHP's `false`, `getErrorCode()` 9). `offset` is a byte
    /// offset in `text`, where parsing starts and, after the call, where it
    /// stopped or failed.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a lenient formatter (PHP's default:
    /// `setLenient(false)` first), an offset inside a character, and the
    /// pattern fields and zone names README.md lists.
    pub fn parse(&self, text: &str, offset: Option<&mut usize>) -> Result<Option<i64>, Error> {
        if self.lenient {
            return Err(Error::Unsupported(
                "parse() of a lenient formatter (setLenient(false) first)".to_owned(),
            ));
        }
        let start_byte = offset.as_deref().copied().unwrap_or(0);
        if start_byte > text.len() {
            self.error.set(0);
            return Ok(None);
        }
        if !text.is_char_boundary(start_byte) {
            return Err(Error::Unsupported(
                "parse() from an offset inside a character".to_owned(),
            ));
        }
        let chars: Vec<char> = text.chars().collect();
        let start = text[..start_byte].chars().count();
        let roc = self.calendar_object.get_type() == "roc";
        let data = self
            .parse_data
            .get_or_init(|| self.make_parse_data())
            .as_ref()
            .map_err(Clone::clone)?;
        let mut setup = data.number.parse_setup()?;
        setup.group_sizes = None;
        setup.integer_only = true;
        setup.lenient = false;
        let context = Context {
            pattern: self.pattern.chars().collect(),
            symbols: &data.symbols,
            setup,
            gmt: &data.gmt,
            names: &data.names,
            first_day: i64::from(self.calendar_object.get_first_day_of_week()),
            min_days: i64::from(self.calendar_object.get_minimal_days_in_first_week()),
            cutover: self.calendar_object.cutover(),
            zone: parse_calendar::Zone::Tz(self.zone.tz.clone()),
            century: self.century(roc),
            roc,
        };
        let byte_at = |index: usize| {
            chars[..index.min(chars.len())]
                .iter()
                .map(|c| c.len_utf8())
                .sum()
        };
        let (result, index) = match context.parse(&chars, start)? {
            Outcome::Parsed { millis, index } => {
                self.error.set(0);
                (Some(millis / 1000), index)
            }
            Outcome::Failed { error_index } => {
                self.error.set(U_PARSE_ERROR);
                (None, error_index)
            }
        };
        if let Some(offset) = offset {
            *offset = byte_at(index);
        }
        Ok(result)
    }

    /// The names of a list of instants (year, month, day, hour) in a
    /// one-field pattern.
    fn names_of(
        &self,
        pattern: &str,
        instants: &[(i64, i64, i64, i64)],
    ) -> Result<Vec<String>, Error> {
        let mut compiled = self.compiled.sibling(pattern)?;
        // The names parse() reads: the Gregorian ones (parse() refuses the
        // era of the roc calendar).
        compiled.set_roc(false);
        instants
            .iter()
            .map(|&(year, month, day, hour)| {
                let days = week::days_from_civil(year, month, day);
                let at = Instant {
                    days,
                    julian: false,
                    year,
                    month,
                    day,
                    hour,
                    minute: 0,
                    second: 0,
                    millis: 0,
                    offset: 0,
                    epoch_seconds: days * 86_400 + hour * 3600,
                };
                compiled.format(&at, TimeZone::UNKNOWN, "UTC")
            })
            .collect()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "the symbols, the GMT format and the zone names, in one place"
    )]
    fn make_parse_data(&self) -> Result<ParseData, Error> {
        let months: Vec<_> = (1..=12).map(|m| (2023, m, 15, 12)).collect();
        // 2023-01-01 is a Sunday; index 0 is ICU's empty name.
        let days: Vec<_> = (0..=7).map(|d| (2023, 1, d.max(1), 12)).collect();
        let quarters = [
            (2023, 2, 15, 12),
            (2023, 5, 15, 12),
            (2023, 8, 15, 12),
            (2023, 11, 15, 12),
        ];
        let eras = [(0, 6, 15, 12), (2000, 6, 15, 12)];
        let am_pm = [(2023, 6, 15, 9), (2023, 6, 15, 15)];
        let weekdays = |p: &str| -> Result<Vec<String>, Error> {
            let mut names = self.names_of(p, &days)?;
            if let Some(first) = names.first_mut() {
                first.clear();
            }
            Ok(names)
        };
        let symbols = Symbols {
            eras: [
                self.names_of("G", &eras)?,
                self.names_of("GGGG", &eras)?,
                self.names_of("GGGGG", &eras)?,
            ],
            months: [
                self.names_of("MMMM", &months)?,
                self.names_of("MMM", &months)?,
                self.names_of("LLLL", &months)?,
                self.names_of("LLL", &months)?,
            ],
            weekdays: [
                weekdays("EEEE")?,
                weekdays("EEE")?,
                weekdays("EEEEEE")?,
                weekdays("EEEEE")?,
                weekdays("cccc")?,
                weekdays("ccc")?,
                weekdays("cccccc")?,
            ],
            am_pm: [
                self.names_of("a", &am_pm)?,
                self.names_of("aaaa", &am_pm)?,
                self.names_of("aaaaa", &am_pm)?,
            ],
            quarters: [
                self.names_of("QQQQ", &quarters)?,
                self.names_of("QQQ", &quarters)?,
                self.names_of("QQQQQ", &quarters)?,
                self.names_of("qqqq", &quarters)?,
                self.names_of("qqq", &quarters)?,
                self.names_of("qqqqq", &quarters)?,
            ],
        };
        if let Some((_, keywords)) = self.requested.split_once('@')
            && keywords.to_ascii_lowercase().contains("numbers")
        {
            return Err(Error::Unsupported(
                "parse() with the locale keyword \"numbers\"".to_owned(),
            ));
        }
        let number = NumberFormatter::new(Some(&self.requested), NumberFormatter::DECIMAL)?;
        let (format, hour_format) = self.compiled.gmt_patterns();
        let gmt = Gmt::new(format, hour_format, &self.compiled.gmt_zero()?);
        let mut names = Vec::new();
        for zone_id in [self.zone.id.as_str(), "UTC"] {
            let Ok(z) = zone(zone_id) else { continue };
            if z.icu == TimeZone::UNKNOWN {
                continue;
            }
            for long in [false, true] {
                let compiled = self.compiled.sibling(if long { "zzzz" } else { "z" })?;
                let now = jiff::Timestamp::now().as_second();
                let year = week::civil_from_days(now.div_euclid(86_400)).0;
                for month in [1, 7] {
                    let seconds = week::days_from_civil(year, month, 15) * 86_400 + 43_200;
                    let Ok(ts) = jiff::Timestamp::from_second(seconds) else {
                        continue;
                    };
                    let info = z.tz.to_offset_info(ts);
                    let millis = ts.as_millisecond();
                    let text = Self::format_with(&compiled, &z, millis, false)?;
                    if text == compiled.gmt(info.offset().seconds(), long) {
                        continue;
                    }
                    let time_type = if info.dst().is_dst() {
                        TimeType::Daylight
                    } else {
                        TimeType::Standard
                    };
                    let id = if zone_id == "UTC" { "Etc/UTC" } else { zone_id };
                    let text: Vec<char> = text.chars().collect();
                    if !names
                        .iter()
                        .any(|n: &Name| n.text == text && n.long == long)
                    {
                        names.push(Name {
                            text,
                            long,
                            zone: id.to_owned(),
                            time_type,
                        });
                    }
                }
            }
        }
        Ok(ParseData {
            symbols,
            number,
            gmt,
            names,
        })
    }
}
