//! ICU's date pattern syntax: fields (a letter repeated) and literal text
//! (anything else; text in single quotes, `''` a quote), formatted field by
//! field: numbers with the locale's digits, names with ICU4X's names.
//!
//! Upstream: none (PHP's ext/intl)

use std::mem;

use icu_calendar::{Date, Gregorian};
use icu_datetime::fieldsets::enums::CompositeFieldSet;
use icu_datetime::pattern::{DateTimePattern, FixedCalendarDateTimeNames};
use icu_decimal::DecimalFormatter;
use icu_decimal::options::{DecimalFormatterOptions, GroupingStrategy};
use icu_locale_core::extensions::unicode::key;
use icu_time::zone::models::AtTime;
use icu_time::zone::{UtcOffset, ZoneNameTimestamp};
use icu_time::{Time, TimeZone, TimeZoneInfo, ZonedDateTime};
use writeable::TryWriteable;

use crate::intl_format::week::{self, WeekRules};
use crate::intl_format::{Error, number_data};

/// One piece of a pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Literal(String),
    Field(char, usize),
}

/// Splits a pattern as ICU reads it. An unterminated quote runs to the end.
fn tokenize(pattern: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut literal = String::new();
    let mut chars = pattern.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        if c == '\'' {
            if chars.peek() == Some(&'\'') {
                chars.next();
                literal.push('\'');
            } else {
                quoted = !quoted;
            }
        } else if quoted || !c.is_ascii_alphabetic() {
            literal.push(c);
        } else {
            let mut count = 1;
            while chars.peek() == Some(&c) {
                chars.next();
                count += 1;
            }
            if !literal.is_empty() {
                tokens.push(Token::Literal(mem::take(&mut literal)));
            }
            tokens.push(Token::Field(c, count));
        }
    }
    if !literal.is_empty() {
        tokens.push(Token::Literal(literal));
    }
    tokens
}

/// What a field becomes.
#[derive(Debug)]
enum Part {
    Literal(String),
    /// A number from the instant, zero-padded to a width.
    Number(Numeric, usize),
    /// Two-digit year (`yy`, `YY`): the year modulo 100.
    TwoDigit(Numeric),
    /// Fractional seconds to a width (`S`...).
    Fraction(usize),
    /// A field ICU4X's names format: the pattern of that one field.
    Names(DateTimePattern),
    /// `j`, `J`, `C`: ICU writes nothing.
    Empty,
    /// A flexible day period (`B`, `BBBB`, `BBBBB`): its width, 0 to 2, in
    /// ICU's recorded names.
    DayPeriod(usize),
    /// A quarter's name (`QQQ` ... `qqqqq`): its place, 0 to 5, in ICU's
    /// recorded names.
    QuarterName(usize),
    /// The zone's identifier (`VV`).
    ZoneId,
    /// `b`: noon's name (ICU4X's `b`) at noon, else AM or PM (ICU4X's
    /// `a`); ICU writes no midnight.
    NoonOrAmPm {
        noon: DateTimePattern,
        am_pm: DateTimePattern,
    },
    /// The localized GMT format, long (`OOOO`) or short (`O`).
    Gmt {
        long: bool,
    },
    /// A specific zone name (`z`, `zzzz`): ICU4X's name, or the localized
    /// GMT format where the locale has none (ICU4X writes its own offset
    /// format then, given here to tell it apart).
    ZoneName {
        name: DateTimePattern,
        offset: DateTimePattern,
        long: bool,
    },
}

#[derive(Debug, Clone, Copy)]
enum Numeric {
    EraYear,
    WeekYear,
    ExtendedYear,
    Quarter,
    Month,
    WeekOfYear,
    WeekOfMonth,
    Day,
    DayOfYear,
    DayOfWeekInMonth,
    JulianDay,
    LocalWeekday,
    Hour12,
    Hour23,
    Hour24,
    Hour11,
    Minute,
    Second,
    MillisInDay,
}

/// The local date and time of an instant in a zone.
#[derive(Debug, Clone, Copy)]
pub struct Instant {
    /// Days since 1970-01-01.
    pub(crate) days: i64,
    /// `year`, `month` and `day` are the Julian calendar's.
    pub(crate) julian: bool,
    pub(crate) year: i64,
    pub(crate) month: i64,
    pub(crate) day: i64,
    pub(crate) hour: i64,
    pub(crate) minute: i64,
    pub(crate) second: i64,
    pub(crate) millis: i64,
    /// Seconds east of UTC.
    pub(crate) offset: i32,
    /// Seconds since the epoch.
    pub(crate) epoch_seconds: i64,
}

impl Instant {
    /// A day of the month for ICU4X's names (month, weekday, era), which
    /// it takes from a Gregorian date: for a date of the Julian calendar,
    /// the day of the Gregorian month's first week with its weekday.
    const fn day_for_names(&self) -> i64 {
        if self.julian {
            let first = week::days_from_civil(self.year, self.month, 1);
            (self.days - first).rem_euclid(7) + 1
        } else {
            self.day
        }
    }
}

/// A pattern made ready to format: its parts, the names they need and the
/// locale's digits.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "two independent facts: the calendar and the pattern"
)]
pub struct Compiled {
    parts: Vec<Part>,
    /// zoneStrings gmtFormat and hourFormat, and ICU's `z` for
    /// Europe/London in winter.
    gmt: [String; 3],
    names: FixedCalendarDateTimeNames<Gregorian, CompositeFieldSet>,
    digits: DecimalFormatter,
    /// The digits of the `numbers` keyword's system: ICU4X has not every
    /// system's, and writes Latin digits then.
    system: Option<&'static str>,
    week: WeekRules,
    /// ICU's names ICU4X has none for (`date_patterns::NAMES`).
    extra: Vec<&'static str>,
    /// The locale the names are of.
    locale: icu_locale_core::Locale,
    /// The calendar is ICU's `roc` (Republic of China): the era year
    /// counts from 1912 (`TaiwanCalendar`).
    roc: bool,
    /// The pattern has an era field (`G`), whose names ICU4X has only for
    /// the Gregorian calendar here.
    has_era: bool,
}

/// ICU's `kTaiwanEraStart`: the Gregorian year before the year 1 of the
/// `roc` calendar.
pub(crate) const ROC_ERA_START: i64 = 1911;

/// Whether a pattern has an unquoted `G`.
fn pattern_has_era(pattern: &str) -> bool {
    tokenize(pattern)
        .into_iter()
        .any(|token| matches!(token, Token::Field('G', _)))
}

fn unsupported(field: char, count: usize) -> Error {
    Error::Unsupported(format!(
        "the pattern field \"{}\"",
        String::from(field).repeat(count)
    ))
}

impl Compiled {
    #[expect(clippy::too_many_lines, reason = "one arm per ICU pattern field")]
    pub(crate) fn new(
        pattern: &str,
        locale: &icu_locale_core::Locale,
        week: WeekRules,
        gmt: [String; 3],
        extra: Vec<&'static str>,
    ) -> Result<Self, Error> {
        let mut names =
            FixedCalendarDateTimeNames::<Gregorian, CompositeFieldSet>::try_new(locale.into())
                .map_err(|e| Error::Unsupported(format!("ICU4X's names for this locale ({e})")))?;
        let mut options = DecimalFormatterOptions::default();
        options.grouping_strategy = Some(GroupingStrategy::Never);
        let digits = DecimalFormatter::try_new(locale.into(), options)
            .map_err(|e| Error::Unsupported(format!("ICU4X's digits for this locale ({e})")))?;
        let system = locale
            .extensions
            .unicode
            .keywords
            .get(&key!("nu"))
            .and_then(|system| number_data::digits_of(&system.to_string()));
        let mut parts = Vec::new();
        for token in tokenize(pattern) {
            let (c, n) = match token {
                Token::Literal(text) => {
                    parts.push(Part::Literal(text));
                    continue;
                }
                Token::Field(c, n) => (c, n),
            };
            let names_of = |text: String| -> Result<Part, Error> {
                text.parse::<DateTimePattern>()
                    .map(Part::Names)
                    .map_err(|_| unsupported(c, n))
            };
            let part = match (c, n) {
                ('G', 1..=5) => names_of(String::from('G').repeat(n))?,
                ('y', 2) => Part::TwoDigit(Numeric::EraYear),
                ('y', _) => Part::Number(Numeric::EraYear, n),
                ('Y', 2) => Part::TwoDigit(Numeric::WeekYear),
                ('Y', _) => Part::Number(Numeric::WeekYear, n),
                ('u' | 'r', _) => Part::Number(Numeric::ExtendedYear, n),
                ('Q' | 'q', 1 | 2) => Part::Number(Numeric::Quarter, n),
                ('M' | 'L', 1 | 2) => Part::Number(Numeric::Month, n),
                // Names ICU4X writes as ICU does, from the field itself.
                ('M' | 'L', 3..=5) | ('e' | 'c', 3..=6) | ('V', 1 | 3) | ('X' | 'x', 1..=5) => {
                    names_of(String::from(c).repeat(n))?
                }
                ('w', 1 | 2) => Part::Number(Numeric::WeekOfYear, n),
                ('W', 1) => Part::Number(Numeric::WeekOfMonth, n),
                ('d', 1 | 2) => Part::Number(Numeric::Day, n),
                ('D', 1..=3) => Part::Number(Numeric::DayOfYear, n),
                ('F', 1) => Part::Number(Numeric::DayOfWeekInMonth, n),
                ('g', _) => Part::Number(Numeric::JulianDay, n),
                ('E', 1..=3) => names_of("E".to_owned())?,
                ('E', 4..=6) => names_of("E".repeat(n))?,
                ('e', 1 | 2) => Part::Number(Numeric::LocalWeekday, n),
                ('c', 1 | 2) => Part::Number(Numeric::LocalWeekday, 1),
                ('a', 1..=3) => names_of("a".to_owned())?,
                ('a', 4 | 5) => names_of("a".repeat(n))?,
                ('b', 1..=5) => {
                    let width = if n <= 3 { 1 } else { n };
                    let parse =
                        |t: String| t.parse::<DateTimePattern>().map_err(|_| unsupported(c, n));
                    let (noon, am_pm) = (parse("b".repeat(width))?, parse("a".repeat(width))?);
                    for p in [&noon, &am_pm] {
                        names
                            .include_for_pattern(p)
                            .map_err(|_| unsupported(c, n))?;
                    }
                    Part::NoonOrAmPm { noon, am_pm }
                }
                ('B', 1..=3) => Part::DayPeriod(0),
                ('B', 4 | 5) => Part::DayPeriod(n - 3),
                ('Q', 3..=5) => Part::QuarterName(n - 3),
                ('q', 3..=5) => Part::QuarterName(n),
                ('h', 1 | 2) => Part::Number(Numeric::Hour12, n),
                ('H', 1 | 2) => Part::Number(Numeric::Hour23, n),
                ('k', 1 | 2) => Part::Number(Numeric::Hour24, n),
                ('K', 1 | 2) => Part::Number(Numeric::Hour11, n),
                ('j' | 'J' | 'C', _) => Part::Empty,
                ('m', 1 | 2) => Part::Number(Numeric::Minute, n),
                ('s', 1 | 2) => Part::Number(Numeric::Second, n),
                ('S', _) => Part::Fraction(n),
                ('A', _) => Part::Number(Numeric::MillisInDay, n),
                ('z', 1..=4) => {
                    let long = n == 4;
                    let parse =
                        |t: &str| t.parse::<DateTimePattern>().map_err(|_| unsupported(c, n));
                    let (name, offset) = if long {
                        (parse("zzzz")?, parse("OOOO")?)
                    } else {
                        (parse("z")?, parse("O")?)
                    };
                    for p in [&name, &offset] {
                        names
                            .include_for_pattern(p)
                            .map_err(|_| unsupported(c, n))?;
                    }
                    Part::ZoneName { name, offset, long }
                }
                ('Z', 1..=3) => names_of("xxxx".to_owned())?,
                ('Z' | 'O', 4) => Part::Gmt { long: true },
                ('O', 1) => Part::Gmt { long: false },
                ('Z', 5) => names_of("XXXXX".to_owned())?,
                ('V', 2) => Part::ZoneId,
                _ => return Err(unsupported(c, n)),
            };
            if let Part::Names(p) = &part {
                names
                    .include_for_pattern(p)
                    .map_err(|_| unsupported(c, n))?;
            }
            parts.push(part);
        }
        Ok(Self {
            parts,
            gmt,
            names,
            digits,
            system,
            week,
            extra,
            locale: locale.clone(),
            roc: false,
            has_era: pattern_has_era(pattern),
        })
    }

    /// Another pattern of the same locale, week rules and names.
    pub(crate) fn sibling(&self, pattern: &str) -> Result<Self, Error> {
        let mut sibling = Self::new(
            pattern,
            &self.locale,
            self.week,
            self.gmt.clone(),
            self.extra.clone(),
        )?;
        sibling.roc = self.roc;
        Ok(sibling)
    }

    /// Whether a field counts from the start of the year (`D`, `w`, `Y`).
    pub(crate) fn counts_from_year_start(&self) -> bool {
        self.parts.iter().any(|part| {
            matches!(
                part,
                Part::Number(
                    Numeric::DayOfYear | Numeric::WeekOfYear | Numeric::WeekYear,
                    _
                ) | Part::TwoDigit(Numeric::WeekYear)
            )
        })
    }

    /// Formats the era year of the `roc` calendar (or of the Gregorian
    /// one).
    pub(crate) const fn set_roc(&mut self, roc: bool) {
        self.roc = roc;
    }

    /// zoneStrings gmtFormat and hourFormat.
    pub(crate) fn gmt_patterns(&self) -> (&str, &str) {
        (&self.gmt[0], &self.gmt[1])
    }

    /// The GMT zero format (CLDR's gmtZeroFormat), as ICU4X writes the
    /// offset 0. Where ICU4X writes digits (it has no zero format for the
    /// locale, as for `ar` and `he`), the GMT format without its offset
    /// and bidi marks, which is what ICU 78 has for these locales.
    pub(crate) fn gmt_zero(&self) -> Result<String, Error> {
        let written = self.icu4x_gmt_zero()?;
        if written.chars().any(char::is_numeric) {
            let bare = self.gmt[0].replacen("{0}", "", 1);
            return Ok(bare
                .trim_matches(|c: char| {
                    c.is_whitespace() || matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}')
                })
                .to_owned());
        }
        Ok(written)
    }

    fn icu4x_gmt_zero(&self) -> Result<String, Error> {
        let pattern: DateTimePattern = "O"
            .parse()
            .map_err(|_| Error::Unsupported("ICU4X's GMT format".to_owned()))?;
        let mut names = FixedCalendarDateTimeNames::<Gregorian, CompositeFieldSet>::try_new(
            (&self.locale).into(),
        )
        .map_err(|e| Error::Unsupported(format!("ICU4X's names for this locale ({e})")))?;
        names
            .include_for_pattern(&pattern)
            .map_err(|_| Error::Unsupported("ICU4X's GMT format".to_owned()))?;
        let date = Date::try_new_gregorian(2000, 1, 1).map_err(|_| out_of_range())?;
        let time = Time::try_new(0, 0, 0, 0).map_err(|_| out_of_range())?;
        let zone = TimeZone::UNKNOWN
            .with_offset(UtcOffset::try_from_seconds(0).ok())
            .with_zone_name_timestamp(ZoneNameTimestamp::from_epoch_seconds(946_684_800));
        let input = ZonedDateTime { date, time, zone };
        names
            .with_pattern_unchecked(&pattern)
            .format(&input)
            .try_write_to_string()
            .map(std::borrow::Cow::into_owned)
            .map_err(|_| Error::Unsupported("ICU4X's GMT format".to_owned()))
    }

    /// The locale the names are of.
    pub(crate) const fn locale(&self) -> &icu_locale_core::Locale {
        &self.locale
    }

    /// Formats the week fields with other rules (a new calendar).
    pub(crate) const fn set_week(&mut self, week: WeekRules) {
        self.week = week;
    }

    fn number(&self, value: i64, width: usize) -> String {
        let mut d = fixed_decimal::Decimal::from(value);
        d.absolute
            .pad_start(i16::try_from(width).unwrap_or(i16::MAX));
        let text = self.digits.format(&d).to_string();
        match self.system {
            Some(system) => text
                .chars()
                .map(|c| {
                    let digit = c.to_digit(10).and_then(|digit| usize::try_from(digit).ok());
                    digit
                        .and_then(|digit| system.chars().nth(digit))
                        .unwrap_or(c)
                })
                .collect(),
            None => text,
        }
    }

    /// ICU's localized GMT format of an offset (seconds east of UTC): the
    /// hour format's positive (0 too: ICU 78 has no use for the zero
    /// format) or negative pattern in the GMT format. The long form has
    /// two-digit hours (whatever the pattern's width) and minutes; the
    /// short form has the hours unpadded and the minutes only when not
    /// zero, and drops text after them unless the offset has seconds.
    /// Seconds are added when the offset has some.
    pub(crate) fn gmt(&self, offset: i32, long: bool) -> String {
        let [format, hour, _] = &self.gmt;
        let (positive, negative) = hour.split_once(';').unwrap_or((hour, hour));
        let pattern = if offset < 0 { negative } else { positive };
        let total = i64::from(offset.unsigned_abs());
        let (h, m, sec) = (total / 3600, total / 60 % 60, total % 60);
        let hours_at = pattern.find('H').unwrap_or(pattern.len());
        let prefix = &pattern[..hours_at];
        let rest = &pattern[hours_at..];
        let width = rest.chars().take_while(|&c| c == 'H').count();
        let rest = &rest[width..];
        let minutes_at = rest.find('m').unwrap_or(rest.len());
        let separator = &rest[..minutes_at];
        let suffix = rest[minutes_at..].trim_start_matches('m');
        let mut text = prefix.to_owned();
        if long {
            // ICU's long form has two-digit hours, `H` or `HH`.
            let width = width.max(2);
            text.push_str(&self.number(h, width));
            text.push_str(separator);
            text.push_str(&self.number(m, 2));
            if sec != 0 {
                text.push_str(separator);
                text.push_str(&self.number(sec, 2));
            }
            text.push_str(suffix);
        } else {
            text.push_str(&self.number(h, 1));
            if m != 0 || sec != 0 {
                text.push_str(separator);
                text.push_str(&self.number(m, 2));
            }
            if sec != 0 {
                text.push_str(separator);
                text.push_str(&self.number(sec, 2));
                text.push_str(suffix);
            }
        }
        format.replace("{0}", &text)
    }

    const fn value(&self, field: Numeric, at: &Instant) -> i64 {
        let days = at.days;
        match field {
            Numeric::EraYear => {
                // TaiwanCalendar::handleComputeFields(): 1911 years less.
                let year = if self.roc {
                    at.year - ROC_ERA_START
                } else {
                    at.year
                };
                if year > 0 { year } else { 1 - year }
            }
            Numeric::WeekYear => self.week.week_of_year(days, at.year, at.julian).1,
            Numeric::ExtendedYear => at.year,
            Numeric::Quarter => (at.month - 1) / 3 + 1,
            Numeric::Month => at.month,
            Numeric::WeekOfYear => self.week.week_of_year(days, at.year, at.julian).0,
            Numeric::WeekOfMonth => self.week.week_of_month(days, at.day),
            Numeric::Day => at.day,
            Numeric::DayOfYear => days - week::year_start(at.year, at.julian) + 1,
            Numeric::DayOfWeekInMonth => (at.day - 1) / 7 + 1,
            Numeric::JulianDay => days + 2_440_588,
            Numeric::LocalWeekday => self.week.position(days) + 1,
            Numeric::Hour12 => match at.hour % 12 {
                0 => 12,
                h => h,
            },
            Numeric::Hour23 => at.hour,
            Numeric::Hour24 => {
                if at.hour == 0 {
                    24
                } else {
                    at.hour
                }
            }
            Numeric::Hour11 => at.hour % 12,
            Numeric::Minute => at.minute,
            Numeric::Second => at.second,
            Numeric::MillisInDay => {
                ((at.hour * 60 + at.minute) * 60 + at.second) * 1000 + at.millis
            }
        }
    }

    /// Formats an instant. `zone` is the ICU4X time zone of the
    /// formatter's zone (`TimeZone::UNKNOWN` for an offset).
    #[expect(clippy::too_many_lines, reason = "one arm per part")]
    pub(crate) fn format(
        &self,
        at: &Instant,
        zone: TimeZone,
        zone_id: &str,
    ) -> Result<String, Error> {
        if self.roc && self.has_era {
            return Err(Error::Unsupported(
                "the era names (G) of the roc calendar".to_owned(),
            ));
        }
        let mut out = String::new();
        let needs_names = self.parts.iter().any(|p| {
            matches!(
                p,
                Part::Names(_) | Part::ZoneName { .. } | Part::NoonOrAmPm { .. }
            )
        });
        let input = if needs_names {
            let date = Date::try_new_gregorian(
                i32::try_from(at.year).map_err(|_| out_of_range())?,
                u8::try_from(at.month).map_err(|_| out_of_range())?,
                u8::try_from(at.day_for_names()).map_err(|_| out_of_range())?,
            )
            .map_err(|_| out_of_range())?;
            let time = Time::try_new(
                u8::try_from(at.hour).map_err(|_| out_of_range())?,
                u8::try_from(at.minute).map_err(|_| out_of_range())?,
                u8::try_from(at.second).map_err(|_| out_of_range())?,
                u32::try_from(at.millis * 1_000_000).map_err(|_| out_of_range())?,
            )
            .map_err(|_| out_of_range())?;
            let zone = zone
                .with_offset(UtcOffset::try_from_seconds(at.offset).ok())
                .with_zone_name_timestamp(ZoneNameTimestamp::from_epoch_seconds(at.epoch_seconds));
            Some(ZonedDateTime { date, time, zone })
        } else {
            None
        };
        for part in &self.parts {
            match part {
                Part::Literal(text) => out.push_str(text),
                Part::Empty => {}
                Part::DayPeriod(width) => {
                    // ICU: noon's name in noon's minute, else the hour's
                    // period (never midnight's).
                    let noon = at.hour == 12 && at.minute == 0;
                    let hour = if noon {
                        24
                    } else {
                        usize::try_from(at.hour).unwrap_or(0)
                    };
                    out.push_str(
                        self.extra
                            .get(width * 25 + hour)
                            .copied()
                            .unwrap_or_default(),
                    );
                }
                Part::QuarterName(place) => {
                    let quarter = usize::try_from((at.month - 1) / 3).unwrap_or(0);
                    out.push_str(
                        self.extra
                            .get(75 + place * 4 + quarter)
                            .copied()
                            .unwrap_or_default(),
                    );
                }
                Part::ZoneId => out.push_str(zone_id),
                Part::NoonOrAmPm { noon, am_pm } => {
                    let Some(input) = &input else { continue };
                    let pattern = if at.hour == 12 && at.minute == 0 {
                        noon
                    } else {
                        am_pm
                    };
                    out.push_str(&self.names_text(pattern, input)?);
                }
                Part::Number(field, width) => {
                    out.push_str(&self.number(self.value(*field, at), *width));
                }
                Part::TwoDigit(field) => {
                    out.push_str(&self.number(self.value(*field, at).rem_euclid(100), 2));
                }
                Part::Fraction(width) => {
                    let digits = format!("{:03}", at.millis);
                    let text = if *width <= 3 {
                        digits[..*width].to_owned()
                    } else {
                        format!("{digits}{}", "0".repeat(width - 3))
                    };
                    let value: i64 = text.parse().unwrap_or(0);
                    out.push_str(&self.number(value, *width));
                }
                Part::Gmt { long } => out.push_str(&self.gmt(at.offset, *long)),
                Part::Names(pattern) => {
                    let Some(input) = &input else { continue };
                    out.push_str(&self.names_text(pattern, input)?);
                }
                Part::ZoneName { name, offset, long } => {
                    let Some(input) = &input else { continue };
                    let text = self.names_text(name, input)?;
                    // ICU's zones have metazones (and so names) from 1970
                    // to 9999-12-31 23:59 UTC, but UTC's names are its own,
                    // at every date; ICU4X's name, where it has none, is the GMT
                    // format with its own zero (`GMT` for `GMT+0`), so a
                    // name at offset 0 is checked against ICU's.
                    let dated = zone.0.as_str() == "utc"
                        || (0..253_402_300_740).contains(&at.epoch_seconds);
                    let named = dated
                        && (text != self.names_text(offset, input)?
                            || (!*long && at.offset == 0 && text == self.gmt[2]));
                    if named {
                        out.push_str(&text);
                    } else {
                        out.push_str(&self.gmt(at.offset, *long));
                    }
                }
            }
        }
        Ok(out)
    }
}

impl Compiled {
    fn names_text(
        &self,
        pattern: &DateTimePattern,
        input: &ZonedDateTime<Gregorian, TimeZoneInfo<AtTime>>,
    ) -> Result<String, Error> {
        self.names
            .with_pattern_unchecked(pattern)
            .format(input)
            .try_write_to_string()
            .map(std::borrow::Cow::into_owned)
            .map_err(|_| Error::Unsupported("a name ICU4X could not format here".to_owned()))
    }
}

fn out_of_range() -> Error {
    Error::Unsupported("dates after the year 9999".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Token, tokenize};

    #[test]
    fn quotes() {
        assert_eq!(
            tokenize("'at' h 'o''clock'"),
            vec![
                Token::Literal("at ".into()),
                Token::Field('h', 1),
                Token::Literal(" o'clock".into())
            ]
        );
        assert_eq!(tokenize("''"), vec![Token::Literal("'".into())]);
        assert_eq!(tokenize("'"), vec![]);
        assert_eq!(tokenize("'abc"), vec![Token::Literal("abc".into())]);
    }
}
