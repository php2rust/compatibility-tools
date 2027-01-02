//! `DateTimeImmutable::createFromFormat()`: every format character of the
//! manual's table.
//!
//! The rules come from the PHP manual and the answers PHP 8.4.27 gave in
//! the oracle (`tests/date/data/php_date.json` and `from_format.json`):
//!
//! - A number field that meets other characters records "Unexpected data
//!   found." and skips to the next digit (with the field's own message when
//!   there is none); `i` and `s` need two digits. `U`, `X` and `x` read any
//!   signs before the digits.
//! - A separator that does not match records an error and does not advance;
//!   any other byte that is no format character advances. A space skips any
//!   spaces and tabs.
//! - `D` and `l` move the date forward to a day of the week, `U` gives
//!   every field at `+00:00`, and a later field changes it.
//! - Text left over is "Trailing data", a format left over "Not enough data
//!   available to satisfy format". Errors are keyed by position, a later one
//!   replacing an earlier one at the same position, as `getLastErrors()`
//!   shows them.
//! - Invalid dates and times (February 30, hour 24) roll over with a
//!   warning. A time field the format names sets the others it does not name
//!   to 0.
//!
//! A date outside the range of the timestamps, where PHP's numbers
//! overflow, is refused as unsupported.

use std::collections::BTreeMap;
use std::str;

use super::civil::Fields;
use super::datetime::DateTimeImmutable;
use super::error::DateError;
use super::parse::{Parsed, Weekday};
use super::zone::{DateTimeZone, Hint, date_default_timezone_get};

/// `DateTimeImmutable::getLastErrors()` after a failed or warned parse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastErrors {
    /// Also counts the warnings that another one at the same position
    /// replaced.
    pub warning_count: usize,
    /// The last warning at each byte position of the text.
    pub warnings: BTreeMap<usize, String>,
    /// Also counts the errors that another one at the same position replaced.
    pub error_count: usize,
    /// The last error at each byte position of the text.
    pub errors: BTreeMap<usize, String>,
}

impl LastErrors {
    fn error(&mut self, position: usize, message: &str) {
        self.error_count += 1;
        self.errors.insert(position, message.to_owned());
    }

    fn warning(&mut self, position: usize, message: &str) {
        self.warning_count += 1;
        self.warnings.insert(position, message.to_owned());
    }
}

/// Why `createFromFormat()` gave no date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// PHP's `false`, with what `getLastErrors()` would hold.
    Failed(LastErrors),
    /// A format or value outside what this port reads.
    Date(DateError),
}

/// What the format has read.
#[derive(Default)]
struct Values {
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    hour: Option<i64>,
    minute: Option<i64>,
    second: Option<i64>,
    microsecond: Option<i64>,
    /// `D` and `l`: the day of the week, 0 for Sunday.
    weekday: Option<i64>,
    zone: Option<DateTimeZone>,
}

impl Values {
    /// `!`: every field is that of the epoch. An identifier is reset too;
    /// another zone and a day of the week stay.
    fn reset(&mut self) {
        *self = Self {
            zone: self.zone.take().filter(|zone| !zone.is_identifier()),
            weekday: self.weekday,
            ..Self::default()
        };
        self.fill();
    }

    /// `|`: every field that is not read yet is that of the epoch.
    fn fill(&mut self) {
        self.year.get_or_insert(1970);
        self.month.get_or_insert(1);
        self.day.get_or_insert(1);
        self.fill_time();
    }

    /// `U`: every field is that of a timestamp at `+00:00`, except the
    /// microseconds.
    fn set_timestamp(&mut self, seconds: i64) {
        self.set_fields(&Fields::from_local(seconds, 0));
        self.zone = Some(DateTimeZone::offset(0));
    }

    const fn set_fields(&mut self, fields: &Fields) {
        self.year = Some(fields.year);
        self.month = Some(fields.month);
        self.day = Some(fields.day);
        self.hour = Some(fields.hour);
        self.minute = Some(fields.minute);
        self.second = Some(fields.second);
    }

    /// `z`: the date that many days after January 1 of the year read
    /// before; a later year keeps the month and the day.
    ///
    /// When seconds are read before it, PHP rolls the time over too, with
    /// the number that it keeps for an hour or a minute that is not set.
    fn set_day_of_year(&mut self, year: i64, day: i64) {
        const NOT_SET: i64 = -9_999_999;
        let mut fields = Fields {
            year,
            month: 1,
            day: day + 1,
            ..Fields::default()
        };
        if let Some(second) = self.second {
            fields.hour = self.hour.unwrap_or(NOT_SET);
            fields.minute = self.minute.unwrap_or(NOT_SET);
            fields.second = second;
        }
        let Some((local, _)) = fields.to_local() else {
            return;
        };
        let time = (self.hour, self.minute, self.second);
        self.set_fields(&Fields::from_local(local, 0));
        if time.2.is_none() {
            (self.hour, self.minute, self.second) = time;
        }
    }

    fn fill_time(&mut self) {
        self.hour.get_or_insert(0);
        self.minute.get_or_insert(0);
        self.second.get_or_insert(0);
        self.microsecond.get_or_insert(0);
    }
}

/// The words `F` and `M` take for each month, lowercase.
const MONTHS: [&[&str]; 12] = [
    &["january", "jan", "i"],
    &["february", "feb", "ii"],
    &["march", "mar", "iii"],
    &["april", "apr", "iv"],
    &["may", "v"],
    &["june", "jun", "vi"],
    &["july", "jul", "vii"],
    &["august", "aug", "viii"],
    &["september", "sep", "sept", "ix"],
    &["october", "oct", "x"],
    &["november", "nov", "xi"],
    &["december", "dec", "xii"],
];

/// The month of a word, as `F` and `M` read it.
fn textual_month(word: &[u8]) -> Option<i64> {
    let word = str::from_utf8(word).ok()?.to_ascii_lowercase();
    (1..)
        .zip(MONTHS)
        .find(|(_, words)| words.contains(&word.as_str()))
        .map(|(month, _)| month)
}

struct Field {
    max: usize,
    exact: bool,
    message: &'static str,
}

const fn field(c: u8) -> Option<Field> {
    let (max, exact, message) = match c {
        b'Y' => (4, false, "A four digit year could not be found"),
        b'y' => (2, false, "A two digit year could not be found"),
        b'm' | b'n' => (2, false, "A two digit month could not be found"),
        b'd' | b'j' => (2, false, "A two digit day could not be found"),
        b'H' | b'G' | b'h' | b'g' => (2, false, "A two digit hour could not be found"),
        b'z' => (3, false, "A three digit day-of-year could not be found"),
        b'i' => (2, true, "A two digit minute could not be found"),
        b's' => (2, true, "A two digit second could not be found"),
        b'u' => (6, false, "A six digit microsecond could not be found"),
        b'v' => (3, false, "A three digit millisecond could not be found"),
        _ => return None,
    };
    Some(Field {
        max,
        exact,
        message,
    })
}

/// The text and the place where the format has come to.
struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    log: LastErrors,
}

impl Reader<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    const fn is_at_end(&self) -> bool {
        self.at >= self.text.len()
    }

    fn eat(&mut self, byte: u8) -> bool {
        let found = self.peek() == Some(byte);
        self.at += usize::from(found);
        found
    }

    fn skip_while(&mut self, matches: impl Fn(u8) -> bool) {
        self.at += self.text[self.at..]
            .iter()
            .take_while(|&&b| matches(b))
            .count();
    }

    /// The bytes that match, from here on.
    fn take_while(&mut self, matches: impl Fn(u8) -> bool) -> &[u8] {
        let start = self.at;
        self.skip_while(matches);
        &self.text[start..self.at]
    }

    /// At most `max` digits.
    fn digits(&mut self, max: usize) -> &[u8] {
        let start = self.at;
        self.at += self.text[start..]
            .iter()
            .take(max)
            .take_while(|b| b.is_ascii_digit())
            .count();
        &self.text[start..self.at]
    }

    /// The digits of a field and their number, after any other characters.
    fn number(&mut self, field: &Field) -> Option<(i64, u32)> {
        let start = self.at;
        self.skip_while(|b| !b.is_ascii_digit());
        let digits = self.digits(field.max);
        let count = digits.len();
        let value = digits
            .iter()
            .fold(0, |value, b| value * 10 + i64::from(b - b'0'));
        if count == 0 || (field.exact && count != field.max) {
            self.log.error(start, field.message);
            return None;
        }
        Some((value, u32::try_from(count).unwrap_or(0)))
    }

    /// A number with any signs before it, each `-` changing the sign. PHP
    /// gives its errors without a position.
    fn signed_number(&mut self, max: usize) -> Option<i64> {
        let start = self.at;
        let is_sign = |b| matches!(b, b'+' | b'-');
        if !self
            .peek()
            .is_some_and(|b| is_sign(b) || b.is_ascii_digit())
        {
            self.log.error(start, UNEXPECTED);
        }
        self.skip_while(|b| !is_sign(b) && !b.is_ascii_digit());
        let signs = self.take_while(is_sign);
        let is_negative = signs.iter().fold(false, |is, &b| is ^ (b == b'-'));
        self.skip_while(|b| !b.is_ascii_digit());
        let digits = self.digits(max);
        if digits.is_empty() {
            self.log.error(0, "Found unexpected data");
            return None;
        }
        // At most 24 digits.
        let value = digits
            .iter()
            .fold(0, |value, b| value * 10 + i128::from(b - b'0'));
        let value = i64::try_from(if is_negative { -value } else { value }).ok();
        if value.is_none() {
            self.log.error(0, "Number out of range");
        }
        value
    }

    /// `am`, `pm`, `a.m.` or `p.m.`, any case, after any other characters:
    /// whether it is after noon.
    fn meridian(&mut self) -> Option<bool> {
        let start = self.at;
        self.skip_while(|b| !matches!(b, b'a' | b'A' | b'p' | b'P'));
        let is_pm = self.peek().map(|b| b.eq_ignore_ascii_case(&b'p'));
        self.at += usize::from(is_pm.is_some());
        let has_points = self.eat(b'.');
        let has_m = self.eat(b'm') || self.eat(b'M');
        if is_pm.is_none() || !has_m || (has_points && !self.eat(b'.')) {
            self.log.error(start, "A meridian could not be found");
            return None;
        }
        is_pm
    }

    /// The day of the week of a word. PHP reads the units of its relative
    /// texts here too, each as a number of days from Sunday on.
    fn weekday(&mut self) -> Option<i64> {
        let start = self.at;
        let word = self
            .take_while(|b| {
                !matches!(
                    b,
                    b' ' | b'\t' | b'(' | b')' | b',' | b'-' | b'.' | b'/' | b':' | b';'
                )
            })
            .to_ascii_lowercase();
        let day = str::from_utf8(&word).ok().and_then(textual_day);
        if day.is_none() {
            self.log.error(start, "A textual day could not be found");
        }
        day
    }
}

const UNEXPECTED: &str = "Unexpected data found.";

fn textual_day(word: &str) -> Option<i64> {
    Some(match word {
        "sun" | "sunday" | "sundays" => 0,
        "tue" | "tuesday" | "tuesdays" => 2,
        "wed" | "wednesday" | "wednesdays" => 3,
        "thu" | "thursday" | "thursdays" => 4,
        "fri" | "friday" | "fridays" => 5,
        "sat" | "saturday" | "saturdays" => 6,
        "week" | "weeks" => 7,
        "fortnight" | "fortnights" | "forthnight" | "forthnights" => 14,
        "ms" | "msec" | "msecs" | "millisecond" | "milliseconds" => 1000,
        "mon" | "monday" | "mondays" | "µs" | "usec" | "usecs" | "µsec" | "µsecs"
        | "microsecond" | "microseconds" | "sec" | "secs" | "second" | "seconds" | "min"
        | "mins" | "minute" | "minutes" | "hour" | "hours" | "day" | "days" | "weekday"
        | "weekdays" | "month" | "months" | "year" | "years" => 1,
        _ => return None,
    })
}

/// Reads `datetime` in `format`. `now` is the clock, for the fields that
/// the format does not name.
pub(crate) fn create_from_format(
    format: &[u8],
    datetime: &[u8],
    timezone: Option<&DateTimeZone>,
    now: (i64, u32),
) -> Result<(DateTimeImmutable, LastErrors), FormatError> {
    let mut reader = Reader {
        text: datetime,
        at: 0,
        log: LastErrors::default(),
    };
    let mut values = Values::default();
    let mut trailing_is_warning = false;
    let mut characters = format.iter().copied().peekable();
    while let Some(c) = characters.next_if(|c| !reader.is_at_end() || is_modifier(*c)) {
        match c {
            b'!' => values.reset(),
            b'|' => values.fill(),
            b'+' => trailing_is_warning = true,
            // PHP escapes one byte.
            b'\\' => match characters.next() {
                None => reader.log.error(reader.at, "Escaped character expected"),
                Some(escaped) => {
                    if !reader.eat(escaped) {
                        let message = "The escaped character could not be found";
                        reader.log.error(reader.at, message);
                    }
                }
            },
            c => read(c, &mut reader, &mut values),
        }
    }
    let Reader { text, at, mut log } = reader;
    if at < text.len() {
        if trailing_is_warning {
            log.warning(at, "Trailing data");
        } else {
            log.error(at, "Trailing data");
        }
    } else if characters.any(|c| !is_modifier(c)) {
        log.error(at, "Not enough data available to satisfy format");
    }
    // A time field that is read sets the others to 0.
    let time = [
        values.hour,
        values.minute,
        values.second,
        values.microsecond,
    ];
    if time.iter().any(Option::is_some) {
        values.fill_time();
    }
    warn(&values, at, &mut log);
    if log.error_count > 0 {
        return Err(FormatError::Failed(log));
    }
    let date = build(values, timezone, now).ok_or_else(|| {
        FormatError::Date(DateError::unsupported(
            "date",
            &String::from_utf8_lossy(datetime),
        ))
    })?;
    Ok((date, log))
}

/// `!`, `|` and `+` read no text.
const fn is_modifier(c: u8) -> bool {
    matches!(c, b'!' | b'|' | b'+')
}

/// Reads the text of one format character.
fn read(c: u8, reader: &mut Reader<'_>, values: &mut Values) {
    let start = reader.at;
    match c {
        b'D' | b'l' => {
            if let Some(day) = reader.weekday() {
                values.weekday = Some(day);
            }
        }
        b'F' | b'M' => {
            let month = textual_month(reader.take_while(|b| b.is_ascii_alphabetic()));
            if month.is_none() {
                let message = "A textual month could not be found";
                reader.log.error(start, message);
            }
            values.month = month.or(values.month);
        }
        // An ordinal suffix that is not there is no error of its own.
        b'S' => {
            let suffix = reader.text[start..].first_chunk::<2>();
            if suffix.is_some_and(|suffix| {
                matches!(
                    &suffix.to_ascii_lowercase()[..],
                    b"st" | b"nd" | b"rd" | b"th"
                )
            }) {
                reader.at += 2;
            }
        }
        b'X' | b'x' => values.year = reader.signed_number(19).or(values.year),
        b'U' => {
            let seconds = reader.signed_number(24).unwrap_or(0);
            values.set_timestamp(seconds);
        }
        b'a' | b'A' => {
            if values.hour.is_none() {
                let message = "Meridian can only come after an hour has been found";
                reader.log.error(start, message);
            }
            if let Some(is_pm) = reader.meridian() {
                values.hour = values.hour.map(|hour| match (is_pm, hour) {
                    (false, 12) => 0,
                    (true, 12) | (false, _) => hour,
                    (true, _) => hour + 12,
                });
            }
        }
        b'e' | b'P' | b'p' | b'T' | b'O' => match zone(reader.text, &mut reader.at) {
            Some(zone) => values.zone = Some(zone),
            None => reader
                .log
                .error(start, "The timezone could not be found in the database"),
        },
        b' ' => reader.skip_while(|b| matches!(b, b' ' | b'\t')),
        b';' | b':' | b'/' | b'.' | b',' | b'-' | b'(' | b')' => {
            if !reader.eat(c) {
                let message = "The separation symbol could not be found";
                reader.log.error(start, message);
            }
        }
        b'#' => {
            let is_separator = matches!(
                reader.peek(),
                Some(b';' | b':' | b'/' | b'.' | b',' | b'-' | b'(' | b')')
            );
            reader.at += usize::from(is_separator);
            if !is_separator {
                let message = "The separation symbol ([;:/.,-]) could not be found";
                reader.log.error(start, message);
            }
        }
        b'?' => reader.at += 1,
        // At least one byte, to the next separator or digit.
        b'*' => {
            reader.at += 1;
            reader.skip_while(|b| {
                !matches!(
                    b,
                    b' ' | b'\t' | b',' | b'-' | b'.' | b'/' | b':' | b';' | b'0'..=b'9'
                )
            });
        }
        c => {
            if let Some(field) = field(c) {
                read_number(c, &field, reader, values);
                return;
            }
            // Any other byte must be the next one; it is skipped either way.
            if reader.peek() != Some(c) {
                let message = "The format separator does not match";
                reader.log.error(start, message);
            }
            reader.at += 1;
        }
    }
}

/// Reads one of the characters that [`field`] knows.
fn read_number(c: u8, field: &Field, reader: &mut Reader<'_>, values: &mut Values) {
    let start = reader.at;
    if !reader.peek().is_some_and(|b| b.is_ascii_digit()) {
        reader.log.error(start, UNEXPECTED);
    }
    if c == b'z' && values.year.is_none() {
        let message = "A 'day of year' can only come after a year has been found";
        reader.log.error(start, message);
    }
    let number = reader.number(field);
    let value = number.map(|(value, _)| value);
    // A field without a number is not set any more; `i` and `s` keep the
    // one before.
    match c {
        b'Y' => values.year = value,
        // Two digits: 70 to 99 are 19xx, the rest 20xx.
        b'y' => values.year = value.map(|year| year + if year < 70 { 2000 } else { 1900 }),
        b'm' | b'n' => values.month = value,
        b'd' | b'j' => values.day = value,
        b'h' | b'g' | b'H' | b'G' => {
            if matches!(c, b'h' | b'g') && value.is_some_and(|hour| hour > 12) {
                reader.log.error(start, "Hour cannot be higher than 12");
            }
            values.hour = value;
        }
        b'i' => values.minute = value.or(values.minute),
        b's' => values.second = value.or(values.second),
        b'z' => {
            if let (Some(year), Some(day)) = (values.year, value) {
                values.set_day_of_year(year, day);
            }
        }
        // `u` and `v`: the digits are the start of six.
        _ => {
            values.microsecond = number.map(|(value, digits)| value * 10i64.pow(6 - digits));
        }
    }
}

/// The warnings for a date or a time that does not exist.
fn warn(values: &Values, end: usize, log: &mut LastErrors) {
    let is_time = |hour, minute, second| {
        (0..24).contains(&hour) && (0..60).contains(&minute) && (0..60).contains(&second)
    };
    if let (Some(hour), Some(minute), Some(second)) = (values.hour, values.minute, values.second)
        && !is_time(hour, minute, second)
    {
        log.warning(end, "The parsed time was invalid");
    }
    if let (Some(year), Some(month), Some(day)) = (values.year, values.month, values.day)
        && !((1..=12).contains(&month)
            && (1..=super::civil::days_in_month(year, month)).contains(&day))
    {
        log.warning(end, "The parsed date was invalid");
    }
}

/// Reads a zone: spaces, tabs and `(` before it, as many `)` after it as `(`
/// were read. `None` is PHP's "could not be found".
pub(super) fn zone(s: &[u8], ptr: &mut usize) -> Option<DateTimeZone> {
    let mut open = 0;
    while let Some(b' ' | b'\t' | b'(') = s.get(*ptr) {
        open += usize::from(s[*ptr] == b'(');
        *ptr += 1;
    }
    if s[*ptr..].starts_with(b"GMT") && matches!(s.get(*ptr + 3), Some(b'+' | b'-')) {
        *ptr += 3;
    }
    let found = if let Some(&sign @ (b'+' | b'-')) = s.get(*ptr) {
        *ptr += 1;
        let begin = *ptr;
        while *ptr < s.len() && (s[*ptr].is_ascii_digit() || s[*ptr] == b':') {
            *ptr += 1;
        }
        offset_correction(&s[begin..*ptr]).map(|seconds| {
            let seconds = if sign == b'-' { -seconds } else { seconds };
            DateTimeZone::offset(i32::try_from(seconds).unwrap_or(0))
        })
    } else {
        let begin = *ptr;
        while *ptr < s.len()
            && (s[*ptr].is_ascii_alphanumeric() || matches!(s[*ptr], b'/' | b'_' | b'-' | b'+'))
        {
            *ptr += 1;
        }
        let word = str::from_utf8(&s[begin..*ptr]).ok()?;
        if word == "UTC" {
            Some(DateTimeZone::utc())
        } else {
            DateTimeZone::abbreviation(word).or_else(|| DateTimeZone::identifier(word))
        }
    };
    while open > 0 && s.get(*ptr) == Some(&b')') {
        open -= 1;
        *ptr += 1;
    }
    found
}

/// The seconds of the digits and colons after a sign, by their count (`H`, `HH`, `H:M`, `HHMM`,
/// `HH:MM`, `HHMMSS`, `HH:MM:SS`). Each number ends at the first
/// colon, so `+:30` is 0 and `+100:00` one minute.
fn offset_correction(text: &[u8]) -> Option<i64> {
    let number = |b: &[u8]| {
        b.iter()
            .take_while(|c| c.is_ascii_digit())
            .fold(0i64, |acc, c| acc * 10 + i64::from(c - b'0'))
    };
    let hms = |h: i64, m: i64, sec: i64| h * 3600 + m * 60 + sec;
    match text.len() {
        1 | 2 => Some(hms(number(text), 0, 0)),
        3 | 4 if text[1] == b':' => Some(hms(number(text), number(&text[2..]), 0)),
        3..=5 if text[2] == b':' => Some(hms(number(text), number(&text[3..]), 0)),
        3 | 4 => {
            let n = number(text);
            Some(hms(n / 100, n % 100, 0))
        }
        6 => {
            let n = number(text);
            Some(hms(n / 10000, n / 100 % 100, n % 100))
        }
        8 if text[2] == b':' && text[5] == b':' => {
            Some(hms(number(text), number(&text[3..]), number(&text[6..])))
        }
        _ => None,
    }
}

fn build(
    values: Values,
    timezone: Option<&DateTimeZone>,
    now: (i64, u32),
) -> Option<DateTimeImmutable> {
    let zone = timezone.cloned().unwrap_or_else(date_default_timezone_get);
    // The fields not in the text come from the current time in the given
    // zone; a zone in the text then names the zone of the result.
    let base = DateTimeImmutable::from_parts(now.0, now.1, zone.clone()).fields();
    let has_date = values.year.is_some() || values.month.is_some() || values.day.is_some();
    let fields = Fields {
        year: values.year.unwrap_or(base.year),
        month: values.month.unwrap_or(base.month),
        day: values.day.unwrap_or(base.day),
        hour: values.hour.unwrap_or(base.hour),
        minute: values.minute.unwrap_or(base.minute),
        second: values.second.unwrap_or(base.second),
        microsecond: values
            .microsecond
            .unwrap_or(if has_date { 0 } else { base.microsecond }),
    };
    let mut parsed = Parsed::default();
    parsed.relative.weekday = values.weekday.map(|day| Weekday { day, behavior: 1 });
    DateTimeImmutable::build(fields, &parsed, values.zone.unwrap_or(zone), Hint::None)
}
