//! `DateTimeImmutable::createFromFormat()` for formats made of `Y`, `y`, `m`,
//! `n`, `d`, `j`, `z` (after the year), `H`, `G`, `h`, `g`, `a` and `A`
//! (`am`, `pm`, `a.m.`, `p.m.`), `i`, `s`, `u`, `v`, `U`, the textual months
//! `F` and `M`, the separators `; : / . , - ( )`, spaces, escaped
//! characters (`\T`), the resets `!` and `|`, `+` (trailing data is a
//! warning), and the zone characters `e`, `P`, `p`, `T` and `O` when the
//! text holds an offset (`+02:00`, `-0530`, `GMT+2`), `Z`, `UTC`, `GMT`,
//! `UCT` or an IANA identifier. Other format characters, and the other
//! zone abbreviations, are refused as unsupported.
//!
//! The rules come from the PHP manual and the answers PHP 8.4.27 gave in
//! the oracle (tests/data/php.json): a number field that meets other
//! characters records "Unexpected data found." and skips to the next
//! digit (with the field's own message when there is none); `i` and `s`
//! need two digits; a separator that does not match records "The
//! separation symbol could not be found" and does not advance; a space
//! skips any spaces and tabs; text left over is "Trailing data", a format
//! left over "Not enough data available to satisfy format". Errors are
//! keyed by position, a later one replacing an earlier one at the same
//! position, as `getLastErrors()` shows them. Invalid dates and times
//! (February 30, hour 24) roll over with a warning, as in PHP. A time
//! field the format names sets the others it does not name to 0.
//!
//! `F` and `M` read a run of letters and look it up without regard to
//! case among the month names, their three-letter forms, `sept` and the
//! Roman numerals `i` to `xii`; a run that is none of them is "A textual
//! month could not be found".
//!
//! Upstream: none

use std::collections::BTreeMap;
use std::str;

use super::civil::Fields;
use super::datetime::DateTimeImmutable;
use super::error::DateError;
use super::zone::{ABBREVIATIONS, DateTimeZone, Hint, date_default_timezone_get};

/// `DateTimeImmutable::getLastErrors()` after a failed or warned parse.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastErrors {
    pub warning_count: usize,
    pub warnings: BTreeMap<usize, String>,
    pub error_count: usize,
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

#[derive(Default)]
struct Values {
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    hour: Option<i64>,
    minute: Option<i64>,
    second: Option<i64>,
    microsecond: Option<i64>,
    timestamp: Option<i64>,
    zone: Option<DateTimeZone>,
    reset: bool,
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

/// A format character that matches itself: ASCII, not a letter (the
/// letters are format characters or refused), and none of `#`, `?` and
/// `*`, which match classes of bytes and are refused.
const fn is_literal(c: char) -> bool {
    c.is_ascii() && !c.is_ascii_alphabetic() && !matches!(c, '#' | '?' | '*')
}

const fn field(c: char) -> Option<Field> {
    let (max, exact, message) = match c {
        'Y' => (4, false, "A four digit year could not be found"),
        'y' => (2, false, "A two digit year could not be found"),
        'm' | 'n' => (2, false, "A two digit month could not be found"),
        'd' | 'j' => (2, false, "A two digit day could not be found"),
        'H' | 'G' | 'h' | 'g' => (2, false, "A two digit hour could not be found"),
        'z' => (3, false, "A three digit day-of-year could not be found"),
        'i' => (2, true, "A two digit minute could not be found"),
        's' => (2, true, "A two digit second could not be found"),
        'u' => (6, false, "A six digit microsecond could not be found"),
        'v' => (3, false, "A three digit millisecond could not be found"),
        _ => return None,
    };
    Some(Field {
        max,
        exact,
        message,
    })
}

#[allow(clippy::too_many_lines, clippy::many_single_char_names)]
pub(crate) fn create_from_format(
    format: &str,
    datetime: &str,
    timezone: Option<&DateTimeZone>,
    now: (i64, u32),
) -> Result<(DateTimeImmutable, LastErrors), FormatError> {
    let unsupported = || FormatError::Date(DateError::unsupported("date format", format));
    let s = datetime.as_bytes();
    let mut ptr = 0;
    let mut v = Values::default();
    let mut log = LastErrors::default();
    let mut trailing_is_warning = false;
    let mut chars = format.chars().peekable();
    while let Some(&c) = chars.peek() {
        if ptr >= s.len() && !matches!(c, '!' | '|' | '+') {
            break;
        }
        chars.next();
        match c {
            '!' => {
                v = Values {
                    reset: true,
                    ..Values::default()
                }
            }
            '|' => v.reset = true,
            '+' => trailing_is_warning = true,
            'F' | 'M' => {
                let start = ptr;
                while ptr < s.len() && s[ptr].is_ascii_alphabetic() {
                    ptr += 1;
                }
                match textual_month(&s[start..ptr]) {
                    Some(month) => v.month = Some(month),
                    None => log.error(start, "A textual month could not be found"),
                }
            }
            ' ' => {
                while ptr < s.len() && matches!(s[ptr], b' ' | b'\t') {
                    ptr += 1;
                }
            }
            // An escaped character must be the next one; one that is not
            // records an error at the position and does not advance, as a
            // separator does. Neither message can show in
            // `getLastErrors()`: what follows always records its own error
            // at the same position.
            '\\' => match chars.next() {
                None => log.error(ptr, "Escaped character expected"),
                // PHP escapes one byte: a multibyte character is refused.
                Some(escaped) if !escaped.is_ascii() => return Err(unsupported()),
                Some(escaped) => {
                    if char::from(s[ptr]) == escaped {
                        ptr += 1;
                    } else {
                        log.error(ptr, "The escaped character could not be found");
                    }
                }
            },
            ';' | ':' | '/' | '.' | ',' | '-' | '(' | ')' => {
                if char::from(s[ptr]) == c {
                    ptr += 1;
                } else {
                    log.error(ptr, "The separation symbol could not be found");
                }
            }
            'U' => {
                let start = ptr;
                if !(s[ptr].is_ascii_digit() || matches!(s[ptr], b'+' | b'-')) {
                    log.error(start, "Unexpected data found.");
                    while ptr < s.len() && !s[ptr].is_ascii_digit() {
                        ptr += 1;
                    }
                    if ptr >= s.len() {
                        log.error(start, "Found unexpected data");
                        continue;
                    }
                }
                let begin = ptr;
                if matches!(s[ptr], b'+' | b'-') {
                    ptr += 1;
                }
                let n = s[ptr..].iter().take_while(|b| b.is_ascii_digit()).count();
                if n == 0 {
                    return Err(unsupported());
                }
                ptr += n;
                let number = str::from_utf8(&s[begin..ptr]).map_err(|_| unsupported())?;
                match number.parse::<i64>() {
                    Ok(value) => v.timestamp = Some(value),
                    Err(_) => log.error(start, "Number out of range"),
                }
            }
            // The meridian after the hour: `am`, `pm`, `a.m.` or `p.m.`,
            // any case. Other texts are refused.
            'a' | 'A' => {
                let hour = v.hour.ok_or_else(unsupported)?;
                let len = meridian(&s[ptr..]).ok_or_else(unsupported)?;
                let pm = s[ptr].eq_ignore_ascii_case(&b'p');
                ptr += len;
                v.hour = Some(match (pm, hour) {
                    (false, 12) => 0,
                    (true, 12) | (false, _) => hour,
                    (true, _) => hour + 12,
                });
            }
            'e' | 'P' | 'p' | 'T' | 'O' => {
                let start = ptr;
                match zone(s, &mut ptr).map_err(|()| unsupported())? {
                    Some(parsed) => v.zone = Some(parsed),
                    None => log.error(start, "The timezone could not be found in the database"),
                }
            }
            // Any other byte that is no format character (a digit, `_`,
            // `@`...) must be the next one; it is skipped either way.
            c if field(c).is_none() && is_literal(c) => {
                if char::from(s[ptr]) != c {
                    log.error(ptr, "The format separator does not match");
                }
                ptr += 1;
            }
            c => {
                let f = field(c).ok_or_else(unsupported)?;
                let start = ptr;
                if !s[ptr].is_ascii_digit() {
                    log.error(start, "Unexpected data found.");
                    while ptr < s.len() && !s[ptr].is_ascii_digit() {
                        ptr += 1;
                    }
                    if ptr >= s.len() {
                        log.error(start, f.message);
                        continue;
                    }
                }
                let n = s[ptr..]
                    .iter()
                    .take(f.max)
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                let value = s[ptr..ptr + n]
                    .iter()
                    .fold(0i64, |acc, b| acc * 10 + i64::from(b - b'0'));
                ptr += n;
                if f.exact && n != f.max {
                    log.error(start, f.message);
                    continue;
                }
                match c {
                    'Y' => v.year = Some(value),
                    // Two digits: 70 to 99 are 19xx, the rest 20xx.
                    'y' => v.year = Some(value + if value < 70 { 2000 } else { 1900 }),
                    'm' | 'n' => v.month = Some(value),
                    'd' | 'j' => v.day = Some(value),
                    'H' | 'G' => v.hour = Some(value),
                    'h' | 'g' => {
                        if value > 12 {
                            log.error(start, "Hour cannot be higher than 12");
                        }
                        v.hour = Some(value);
                    }
                    // Day of the year from 0: January 1 plus that many
                    // days, in the year read before (a later year moves
                    // it, as timelib normalizes at once).
                    'z' => {
                        let year = v.year.ok_or_else(unsupported)?;
                        let (year, month, day) = day_of_year(year, value);
                        v.year = Some(year);
                        v.month = Some(month);
                        v.day = Some(day);
                    }
                    'i' => v.minute = Some(value),
                    's' => v.second = Some(value),
                    // `u` and `v`: the digits are the start of six.
                    _ => {
                        v.microsecond = Some(value * 10i64.pow(u32::try_from(6 - n).unwrap_or(0)));
                    }
                }
            }
        }
    }
    if ptr < s.len() {
        if trailing_is_warning {
            log.warning(ptr, "Trailing data");
        } else {
            log.error(ptr, "Trailing data");
        }
    } else if chars.any(|c| !matches!(c, '!' | '|' | '+')) {
        log.error(ptr, "Not enough data available to satisfy format");
    }
    if log.error_count > 0 {
        return Err(FormatError::Failed(log));
    }
    let date = build(&v, timezone, now, ptr, &mut log).ok_or_else(unsupported)?;
    Ok((date, log))
}

/// The length of a meridian at the start of `s`: `am`, `pm`, `a.m.` or
/// `p.m.`, any case.
fn meridian(s: &[u8]) -> Option<usize> {
    let lower = s
        .iter()
        .take(4)
        .map(u8::to_ascii_lowercase)
        .collect::<Vec<_>>();
    if lower.starts_with(b"a.m.") || lower.starts_with(b"p.m.") {
        Some(4)
    } else if lower.starts_with(b"am") || lower.starts_with(b"pm") {
        Some(2)
    } else {
        None
    }
}

/// The date `days` days after January 1 of `year`.
const fn day_of_year(mut year: i64, days: i64) -> (i64, i64, i64) {
    let (mut month, mut day) = (1, days + 1);
    while day > super::civil::days_in_month(year, month) {
        day -= super::civil::days_in_month(year, month);
        month += 1;
        if month > 12 {
            month = 1;
            year += 1;
        }
    }
    (year, month, day)
}

/// Reads a zone as timelib's `timelib_parse_zone()` does: spaces, tabs
/// and `(` before it, as many `)` after it as `(` were read. `Ok(None)` is
/// PHP's "could not be found"; `Err` a zone this port does not read (the
/// abbreviations other than `UTC`, `GMT`, `UCT` and `Z`).
fn zone(s: &[u8], ptr: &mut usize) -> Result<Option<DateTimeZone>, ()> {
    let mut open = 0;
    while *ptr < s.len() && matches!(s[*ptr], b' ' | b'\t' | b'(') {
        if s[*ptr] == b'(' {
            open += 1;
        }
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
        let end = s[*ptr..]
            .iter()
            .position(|b| matches!(b, b')' | b' '))
            .map_or(s.len(), |n| *ptr + n);
        let word = str::from_utf8(&s[*ptr..end]).map_err(|_| ())?;
        let found = if word == "UTC" {
            Some(DateTimeZone::utc())
        } else if (word.len() > 1 && ABBREVIATIONS.contains(&word.to_ascii_lowercase().as_str()))
            || (word.len() == 1 && word.eq_ignore_ascii_case("z"))
        {
            DateTimeZone::abbreviation(word)
        } else if word.len() == 1 && ABBREVIATIONS.contains(&word.to_ascii_lowercase().as_str()) {
            // A military letter: not read here.
            return Err(());
        } else {
            DateTimeZone::identifier(word)
        };
        *ptr = end;
        found
    };
    while open > 0 && *ptr < s.len() && s[*ptr] == b')' {
        open -= 1;
        *ptr += 1;
    }
    Ok(found)
}

/// timelib's `timelib_parse_tz_cor()`: the seconds of the digits and
/// colons after a sign, by their count (`H`, `HH`, `H:M`, `HHMM`,
/// `HH:MM`, `HHMMSS`, `HH:MM:SS`). Each number is read as `strtol()`
/// reads it, so `+:30` is 0 and `+100:00` one minute.
fn offset_correction(text: &[u8]) -> Option<i64> {
    let strtol = |b: &[u8]| {
        b.iter()
            .take_while(|c| c.is_ascii_digit())
            .fold(0i64, |acc, c| acc * 10 + i64::from(c - b'0'))
    };
    let hms = |h: i64, m: i64, sec: i64| h * 3600 + m * 60 + sec;
    match text.len() {
        1 | 2 => Some(hms(strtol(text), 0, 0)),
        3 | 4 if text[1] == b':' => Some(hms(strtol(text), strtol(&text[2..]), 0)),
        3..=5 if text[2] == b':' => Some(hms(strtol(text), strtol(&text[3..]), 0)),
        3 | 4 => {
            let n = strtol(text);
            Some(hms(n / 100, n % 100, 0))
        }
        6 => {
            let n = strtol(text);
            Some(hms(n / 10000, n / 100 % 100, n % 100))
        }
        8 if text[2] == b':' && text[5] == b':' => {
            Some(hms(strtol(text), strtol(&text[3..]), strtol(&text[6..])))
        }
        _ => None,
    }
}

fn build(
    v: &Values,
    timezone: Option<&DateTimeZone>,
    now: (i64, u32),
    end: usize,
    log: &mut LastErrors,
) -> Option<DateTimeImmutable> {
    if let Some(seconds) = v.timestamp {
        if v.zone.is_some()
            || v.year.is_some()
            || v.month.is_some()
            || v.day.is_some()
            || v.hour.is_some()
            || v.minute.is_some()
            || v.second.is_some()
        {
            return None;
        }
        let us = u32::try_from(v.microsecond.unwrap_or(0)).ok()?;
        return Some(DateTimeImmutable::from_parts(
            seconds,
            us,
            DateTimeZone::offset(0),
        ));
    }
    let zone = timezone.cloned().unwrap_or_else(date_default_timezone_get);
    let base = if v.reset {
        Fields {
            year: 1970,
            month: 1,
            day: 1,
            ..Fields::default()
        }
    } else {
        DateTimeImmutable::from_parts(now.0, now.1, zone.clone()).fields()
    };
    let time_given = [v.hour, v.minute, v.second]
        .iter()
        .filter(|x| x.is_some())
        .count();
    // a time field given sets the others to 0
    let base = if time_given > 0 {
        Fields {
            hour: 0,
            minute: 0,
            second: 0,
            ..base
        }
    } else {
        base
    };
    let any = v.year.is_some()
        || v.month.is_some()
        || v.day.is_some()
        || time_given > 0
        || v.microsecond.is_some();
    let f = Fields {
        year: v.year.unwrap_or(base.year),
        month: v.month.unwrap_or(base.month),
        day: v.day.unwrap_or(base.day),
        hour: v.hour.unwrap_or(base.hour),
        minute: v.minute.unwrap_or(base.minute),
        second: v.second.unwrap_or(base.second),
        microsecond: v
            .microsecond
            .unwrap_or(if any || v.reset { 0 } else { base.microsecond }),
    };
    let valid_date = (1..=12).contains(&f.month)
        && f.day >= 1
        && f.day <= super::civil::days_in_month(f.year, f.month);
    if !valid_date {
        log.warning(end, "The parsed date was invalid");
    } else if f.hour > 23 || f.minute > 59 || f.second > 59 {
        log.warning(end, "The parsed time was invalid");
    }
    // The fields not in the text come from the current time in the given
    // zone; a zone in the text then names the zone of the result.
    DateTimeImmutable::from_fields(f, v.zone.clone().unwrap_or(zone), Hint::None)
}
