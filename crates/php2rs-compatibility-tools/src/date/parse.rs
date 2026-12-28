//! The date texts `new DateTimeImmutable($text)`, `modify($text)` and
//! `date_parse($text)` read. Written from the PHP manual ("Supported Date
//! and Time Formats") and from the answers PHP 8.4.27 gave in the oracle
//! (`tests/date/data/php_date.json`, `date_ranges.json`).
//!
//! Read: `now`, `today`, `midnight`, `noon`, `tomorrow`, `yesterday`;
//! ISO dates `YYYY-MM-DD` and `YYYY-MM` (day 1), and with a sign
//! `[+-]YYYY-MM-DD` with four to nineteen digits of a year; slash dates
//! `YYYY/M[M]/D[D]`; American dates `M[M]/D[D]/YYYY`; pointed dates
//! `D[D]-M[M]-YYYY` (also with `.`, and a tab after the day); textual
//! dates `Month D[D][,] YYYY`, `Month YYYY`, `D[D] Month YYYY` and `D[D]-Mon-YY` (month
//! names, their three-letter abbreviations and `Sept`, any case), also
//! without a year; times `H:MM`, `HH:MM:SS` and `HH:MM:SS.frac`, also
//! after `T`/`t` or as `tHH`, `tHHMM` and `tHHMMSS`; relative offsets
//! `[+-]N unit` with `ago` (units from microseconds to years, weeks and
//! fortnights), `next`, `last`, `previous` and `this` with a unit; day
//! names (`Mon, 15 Aug 2005`, `next monday`, `first monday of`);
//! `first day of` and `last day of`; `@seconds` with up to six decimals;
//! the zones `UTC`, `GMT`, `Z`, IANA identifiers, abbreviations, military
//! letters and `+HH:MM`, `+HHMM` or `+HH` after a time.
//!
//! PHP reads more (ordinals, week numbers, 12-hour times). Such a text is
//! refused with [`ParseError::Unsupported`], never read another way.
//! Malformed texts give PHP's message where the vectors pin it: a month,
//! day, hour, minute or second that is too high ("Unexpected character"),
//! an unknown word ("The timezone could not be found in the database"), a
//! second date or time ("Double date specification", "Double time
//! specification") and a blank text ("Empty string").
//!
//! Upstream: none

use std::str;

use super::zone::{ABBREVIATIONS, DateTimeZone};

/// `first day of` or `last day of`: the day the relative month gets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DayOf {
    #[default]
    None,
    First,
    Last,
}

/// `<ordinal> <day name> of`: the month the date moves to before the day
/// name is applied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Special {
    #[default]
    None,
    /// `first monday of` (and `second`... `twelfth`, `next`): day 1 of the
    /// month the relative months give.
    DayOfWeekInMonth,
    /// `last friday of` (and `previous`, `this`): day 1 of the month after.
    LastDayOfWeekInMonth,
}

/// A day name in a relative text: the day (0 is Sunday) and how a date
/// already on that day moves: 0 moves a week (`next monday` on a Monday),
/// 1 stays (`monday`), 2 is the Monday-based week of `next week`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Weekday {
    pub day: i64,
    pub behavior: u8,
}

/// Relative offsets (`+1 day`), added field by field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Relative {
    /// `first day of` / `last day of`, applied after the offsets.
    pub day_of: DayOf,
    /// A day name (`monday`, `next tuesday`), applied before the offsets.
    pub weekday: Option<Weekday>,
    /// `first monday of`, applied first.
    pub special: Special,
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub microsecond: i64,
}

impl Relative {
    fn negate(&mut self) {
        for field in [
            &mut self.year,
            &mut self.month,
            &mut self.day,
            &mut self.hour,
            &mut self.minute,
            &mut self.second,
            &mut self.microsecond,
        ] {
            *field = -*field;
        }
    }
}

/// What a date text sets; `None` is `date_parse()`'s `false`.
#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Parsed {
    pub year: Option<i64>,
    pub month: Option<i64>,
    pub day: Option<i64>,
    pub hour: Option<i64>,
    pub minute: Option<i64>,
    pub second: Option<i64>,
    /// `fraction`, in microseconds.
    pub fraction: Option<i64>,
    pub relative: Relative,
    pub zone: Option<DateTimeZone>,
    /// An `@seconds` text: `modify()` takes its `+00:00` zone too.
    pub timestamp: bool,
    pub(crate) have_date: bool,
    pub(crate) have_time: bool,
    have_relative: bool,
    /// The time is midnight because of a day name (`monday`), not written.
    pub(crate) day_name_time: bool,
}

impl Parsed {
    /// Whether the text names a day (`monday`, `first monday of`).
    const fn has_day_name(&self) -> bool {
        self.relative.weekday.is_some() || !matches!(self.relative.special, Special::None)
    }
}

/// Why a text was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ParseError {
    /// PHP's first error: position, the byte there, message.
    Malformed {
        position: usize,
        character: u8,
        message: &'static str,
    },
    /// A text outside what this port reads.
    Unsupported,
}

impl ParseError {
    /// `Unknown or bad format (...) at position N (c): message`, the
    /// message of `DateInterval::createFromDateString()`.
    pub(crate) fn interval_message(&self, text: &str) -> Option<String> {
        match self {
            Self::Malformed {
                position,
                character,
                message,
            } => Some(format!(
                "Unknown or bad format ({text}) at position {position} ({}): {message}",
                char::from(*character)
            )),
            Self::Unsupported => None,
        }
    }

    /// `Failed to parse time string (...) at position N (c): message`.
    pub fn message(&self, text: &str) -> Option<String> {
        match self {
            Self::Malformed {
                position,
                character,
                message,
            } => Some(format!(
                "Failed to parse time string ({text}) at position {position} ({}): {message}",
                char::from(*character)
            )),
            Self::Unsupported => None,
        }
    }
}

const NOT_FOUND: &str = "The timezone could not be found in the database";

/// Words of PHP's date formats this port does not read (from the manual,
/// the same list as php-value's `dateparse`), plus the day and month
/// names. A text with one of them is refused. (`ut` is not one: PHP 8.4
/// finds no zone `ut`, as recorded.)
const KEYWORDS: &[&str] = &[
    "now",
    "today",
    "midnight",
    "noon",
    "tomorrow",
    "yesterday",
    "ago",
    "back",
    "front",
    "of",
    "at",
    "next",
    "last",
    "previous",
    "this",
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "weekday",
    "weekdays",
    "ms",
    "msec",
    "msecs",
    "millisecond",
    "milliseconds",
    "usec",
    "usecs",
    "microsecond",
    "microseconds",
    "sec",
    "secs",
    "seconds",
    "min",
    "mins",
    "minute",
    "minutes",
    "hour",
    "hours",
    "day",
    "days",
    "week",
    "weeks",
    "fortnight",
    "fortnights",
    "forthnight",
    "forthnights",
    "month",
    "months",
    "year",
    "years",
    "am",
    "pm",
    "utc",
    "gmt",
    "z",
    "t",
    "sept",
    "tues",
    "wednes",
    "thur",
    "thurs",
    "i",
    "ii",
    "iii",
    "iv",
    "v",
    "vi",
    "vii",
    "viii",
    "ix",
    "x",
    "xi",
    "xii",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "mon",
    "tue",
    "wed",
    "thu",
    "fri",
    "sat",
    "sun",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "jan",
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "oct",
    "nov",
    "dec",
];

/// A relative unit: (field, multiplier).
#[derive(Clone, Copy)]
enum Unit {
    Year,
    Month,
    Day(i64),
    Hour,
    Minute,
    Second,
    Microsecond(i64),
}

fn unit(word: &[u8]) -> Option<Unit> {
    let lower = word.to_ascii_lowercase();
    Some(match lower.as_slice() {
        b"sec" | b"secs" | b"second" | b"seconds" => Unit::Second,
        b"min" | b"mins" | b"minute" | b"minutes" => Unit::Minute,
        b"hour" | b"hours" => Unit::Hour,
        b"day" | b"days" => Unit::Day(1),
        b"week" | b"weeks" => Unit::Day(7),
        b"fortnight" | b"fortnights" => Unit::Day(14),
        b"month" | b"months" => Unit::Month,
        b"year" | b"years" => Unit::Year,
        b"ms" | b"msec" | b"msecs" | b"millisecond" | b"milliseconds" => Unit::Microsecond(1000),
        b"usec" | b"usecs" | b"microsecond" | b"microseconds" | b"\xC2\xB5s" | b"\xC2\xB5sec"
        | b"\xC2\xB5secs" => Unit::Microsecond(1),
        _ => return None,
    })
}

/// The longest unit that starts `word` (shorter than it), and its length.
/// `None` when no unit starts it, or when one of PHP's other relative
/// words (a day name or `weekday`) starts it as long: PHP's scanner may
/// read that one, which this port does not.
fn longest_unit_prefix(word: &[u8]) -> Option<(usize, Unit)> {
    const OTHER_WORDS: [&[u8]; 16] = [
        b"monday",
        b"mon",
        b"tuesday",
        b"tue",
        b"wednesday",
        b"wed",
        b"thursday",
        b"thu",
        b"friday",
        b"fri",
        b"saturday",
        b"sat",
        b"sunday",
        b"sun",
        b"weekday",
        b"weekdays",
    ];
    let lower = word.to_ascii_lowercase();
    let (length, found) = (1..word.len())
        .rev()
        .find_map(|length| unit(&word[..length]).map(|found| (length, found)))?;
    let other = OTHER_WORDS
        .iter()
        .filter(|other| lower.starts_with(other))
        .map(|other| other.len())
        .max()
        .unwrap_or(0);
    (other < length).then_some((length, found))
}

/// The day (0 is Sunday) a day name or its abbreviation names.
const fn weekday_number(lower: &[u8]) -> Option<i64> {
    Some(match lower {
        b"sunday" | b"sun" => 0,
        b"monday" | b"mon" => 1,
        b"tuesday" | b"tue" => 2,
        b"wednesday" | b"wed" => 3,
        b"thursday" | b"thu" => 4,
        b"friday" | b"fri" => 5,
        b"saturday" | b"sat" => 6,
        _ => return None,
    })
}

/// `first` to `twelfth`.
fn ordinal_number(lower: &[u8]) -> Option<i64> {
    const ORDINALS: [&[u8]; 12] = [
        b"first",
        b"second",
        b"third",
        b"fourth",
        b"fifth",
        b"sixth",
        b"seventh",
        b"eighth",
        b"ninth",
        b"tenth",
        b"eleventh",
        b"twelfth",
    ];
    ORDINALS
        .iter()
        .zip(1..)
        .find(|(name, _)| **name == lower)
        .map(|(_, n)| n)
}

/// The length of the longest `[+-]` hour (`[01]?[0-9]` or `2[0-4]`) and
/// minute (`[0-5]?[0-9]`) PHP's scanner reads as a zone correction from
/// `digits`.
fn zone_correction_length(digits: &[u8]) -> usize {
    let hour_ok = |h: &[u8]| match h {
        [a] => a.is_ascii_digit(),
        [a, b] => {
            (matches!(a, b'0' | b'1') && b.is_ascii_digit())
                || (*a == b'2' && (b'0'..=b'4').contains(b))
        }
        _ => false,
    };
    let minute_len = |m: &[u8]| match m {
        [a, b, ..] if (b'0'..=b'5').contains(a) && b.is_ascii_digit() => 2,
        [a, ..] if a.is_ascii_digit() => 1,
        _ => 0,
    };
    (1..=2.min(digits.len()))
        .filter(|&h| hour_ok(&digits[..h]))
        .map(|h| h + minute_len(&digits[h..]))
        .max()
        .unwrap_or(0)
}

/// Whether `digits` are an hour, a minute and a second of two digits each.
fn is_long_zone_correction(digits: &[u8]) -> bool {
    digits.len() == 6
        && zone_correction_length(&digits[..4]) == 4
        && matches!(digits[4], b'0'..=b'5')
}

/// The month a month name or its abbreviation (`sept` too) names.
fn month_number(lower: &[u8]) -> Option<i64> {
    const NAMES: [&[u8]; 12] = [
        b"january",
        b"february",
        b"march",
        b"april",
        b"may",
        b"june",
        b"july",
        b"august",
        b"september",
        b"october",
        b"november",
        b"december",
    ];
    if lower == b"sept" {
        return Some(9);
    }
    NAMES
        .iter()
        .zip(1..)
        .find(|(name, _)| **name == lower || (lower.len() == 3 && name.starts_with(lower)))
        .map(|(_, month)| month)
}

const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

type Step = Result<(), ParseError>;

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
    out: Parsed,
    has_second_zone: bool,
}

/// Reads a date text.
pub(crate) fn parse(text: &str) -> Result<Parsed, ParseError> {
    let s = text.as_bytes();
    if s.iter().all(|&b| is_space(b)) {
        return Err(ParseError::Malformed {
            position: 0,
            character: s.first().copied().unwrap_or(b' '),
            message: "Empty string",
        });
    }
    // The positions in messages do not count the spaces in front.
    let spaces = s.iter().take_while(|&&b| is_space(b)).count();
    let s = &s[spaces..];
    let mut p = Parser {
        s,
        pos: 0,
        out: Parsed::default(),
        has_second_zone: false,
    };
    if let Some(at) = s.iter().position(|&b| b == b'@') {
        p.timestamp(at)?;
        return Ok(p.out);
    }
    loop {
        while p.pos < s.len() && (is_space(s[p.pos]) || s[p.pos] == b',') {
            p.pos += 1;
        }
        let Some(&c) = s.get(p.pos) else { break };
        let start = p.pos;
        match c {
            b'0'..=b'9' => p.number(start)?,
            b'+' | b'-' => p.signed(start)?,
            b't' | b'T' if p.peek(1).is_some_and(|b| b.is_ascii_digit()) => p.t_time(start)?,
            b'a'..=b'z' | b'A'..=b'Z' => p.word(start)?,
            _ => return Err(ParseError::Unsupported),
        }
    }
    Ok(p.out)
}

impl Parser<'_> {
    fn peek(&self, ahead: usize) -> Option<u8> {
        self.s.get(self.pos + ahead).copied()
    }

    fn at_end_or_space(&self) -> bool {
        self.s.get(self.pos).is_none_or(|&b| is_space(b))
    }

    fn expect_separator(&self) -> Step {
        self.at_end_or_space().ok_or(ParseError::Unsupported)
    }

    fn digit_count(&self) -> usize {
        self.s[self.pos..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    }

    /// Reads `n` digits as a number (at most 18, so it fits).
    fn digits(&mut self, n: usize) -> Result<i64, ParseError> {
        if n == 0 || n > 18 {
            return Err(ParseError::Unsupported);
        }
        let value = self.s[self.pos..self.pos + n]
            .iter()
            .fold(0i64, |acc, b| acc * 10 + i64::from(b - b'0'));
        self.pos += n;
        Ok(value)
    }

    fn malformed(&self, position: usize, message: &'static str) -> ParseError {
        ParseError::Malformed {
            position,
            character: self.s.get(position).copied().unwrap_or(b' '),
            message,
        }
    }

    /// `@seconds[.fraction]`, alone in the text.
    fn timestamp(&mut self, at: usize) -> Step {
        let before_ok = self.s[..at].iter().all(|&b| is_space(b));
        if !before_ok {
            return Err(ParseError::Unsupported);
        }
        self.pos = at + 1;
        let negative = self.peek(0) == Some(b'-');
        if negative {
            self.pos += 1;
        }
        let n = self.digit_count();
        let seconds = self.digits(n)?;
        let micro = if self.peek(0) == Some(b'.') {
            self.pos += 1;
            let n = self.digit_count();
            if n == 0 || n > 6 {
                return Err(ParseError::Unsupported);
            }
            self.digits(n)? * 10i64.pow(u32::try_from(6 - n).unwrap_or(0))
        } else {
            0
        };
        if !self.s[self.pos..].iter().all(|&b| is_space(b)) {
            return Err(ParseError::Unsupported);
        }
        let sign = if negative { -1 } else { 1 };
        let out = &mut self.out;
        out.year = Some(1970);
        out.month = Some(1);
        out.day = Some(1);
        out.hour = Some(0);
        out.minute = Some(0);
        out.second = Some(0);
        out.fraction = Some(0);
        out.relative.second = sign * seconds;
        out.relative.microsecond = sign * micro;
        out.zone = Some(DateTimeZone::offset(0));
        out.timestamp = true;
        Ok(())
    }

    fn number(&mut self, start: usize) -> Step {
        let n = self.digit_count();
        let next = self.peek(n);
        if n == 4 && next == Some(b'-') && self.peek(5).is_some_and(|b| b.is_ascii_digit()) {
            return self.date(start, 1, 4);
        }
        if n == 4 && next == Some(b'/') {
            return self.slash_date(start);
        }
        // After a time, four digits are the year (`Nov 6 08:49:37 1994`),
        // also when the text has a year already.
        if n == 4 && self.out.have_time && next.is_none_or(is_space) {
            self.out.year = Some(self.digits(4)?);
            return Ok(());
        }
        if let Some(parts) = self.pointed_date_parts(n) {
            return self.pointed_date(start, parts);
        }
        if let Some(parts) = self.american_date_parts(n) {
            return self.american_date(start, parts);
        }
        if let Some(error) = self.date_out_of_range(start) {
            return Err(error);
        }
        if (1..=2).contains(&n) && next == Some(b':') {
            return self.time(start);
        }
        if (1..=2).contains(&n)
            && let Some((month, end)) = self.month_name_after(start + n)
        {
            return self.day_month_date(start, n, month, end);
        }
        if n <= 13 && self.unit_follows(start + n) {
            let value = self.digits(n)?;
            return self.relative(value);
        }
        // `3600.5`: PHP reads `3600.` and stops at the next digit.
        if n == 4 && next == Some(b'.') && self.peek(5).is_some_and(|b| b.is_ascii_digit()) {
            return Err(self.malformed(start + 5, "Unexpected character"));
        }
        if n <= 3 && self.number_stands_alone(start, n) {
            return Err(self.malformed(start, "Unexpected character"));
        }
        Err(ParseError::Unsupported)
    }

    /// Whether a unit word (or a word a unit starts) follows `at` after
    /// spaces.
    fn unit_follows(&self, mut at: usize) -> bool {
        while self.s.get(at).is_some_and(|&b| is_space(b)) {
            at += 1;
        }
        let end = at
            + self.s[at.min(self.s.len())..]
                .iter()
                .take_while(|&&b| b.is_ascii_alphabetic() || matches!(b, 0xc2 | 0xb5))
                .count();
        let word = &self.s[at.min(self.s.len())..end.min(self.s.len())];
        !word.is_empty() && (unit(word).is_some() || longest_unit_prefix(word).is_some())
    }

    /// A number of one to three digits that PHP reads as nothing: at the
    /// end, before a `.` that makes no time (`36.5`), or before a word
    /// that is no keyword (`1 dya`). PHP stops at its first digit.
    fn number_stands_alone(&self, start: usize, n: usize) -> bool {
        let after = start + n;
        match self.s.get(after) {
            None => true,
            Some(b'.') => {
                let value = self.s[start..after]
                    .iter()
                    .fold(0, |acc, b| acc * 10 + u32::from(b - b'0'));
                value > 24
            }
            Some(&b) if is_space(b) => {
                let mut at = after;
                while self.s.get(at).is_some_and(|&b| is_space(b)) {
                    at += 1;
                }
                let end = at
                    + self.s[at..]
                        .iter()
                        .take_while(|b| b.is_ascii_alphabetic())
                        .count();
                let lower = self.s[at..end].to_ascii_lowercase();
                // `15 Janx` is 15 January and the zone `x`.
                let starts_with_month = lower
                    .get(..3)
                    .is_some_and(|start| month_number(start).is_some());
                end > at
                    && !starts_with_month
                    && self.s.get(end).is_none_or(|&b| is_space(b))
                    && !KEYWORDS.iter().any(|k| k.as_bytes() == lower.as_slice())
                    && !ABBREVIATIONS
                        .iter()
                        .any(|a| a.as_bytes() == lower.as_slice())
            }
            Some(_) => false,
        }
    }

    /// `YYYY-MM[-DD]`, then `T` and a time, a separator or the end.
    /// The year has `sign` and `year_digits` digits.
    fn date(&mut self, start: usize, sign: i64, year_digits: usize) -> Step {
        if self.out.have_date {
            return Err(self.malformed(start, "Double date specification"));
        }
        let year = sign * self.digits(year_digits)?;
        self.pos += 1;
        let n = self.digit_count();
        if n > 2 {
            return Err(ParseError::Unsupported);
        }
        // PHP reads one digit of a month above 12 or a day above 31, and
        // stops at the next one.
        let second_digit = self.pos + 1;
        let month = self.digits(n)?;
        let month_error = self.malformed(second_digit, "Unexpected character");
        let day = if self.peek(0) == Some(b'-') {
            self.pos += 1;
            let n = self.digit_count();
            if !(1..=2).contains(&n) {
                return Err(ParseError::Unsupported);
            }
            let second_digit = self.pos + 1;
            let day = self.digits(n)?;
            if month <= 12 && day > 31 {
                return Err(if self.no_word_follows() {
                    self.malformed(second_digit, "Unexpected character")
                } else {
                    ParseError::Unsupported
                });
            }
            day
        } else {
            1
        };
        if month > 12 {
            return Err(if self.no_word_follows() {
                month_error
            } else {
                ParseError::Unsupported
            });
        }
        self.out.year = Some(year);
        self.out.month = Some(month);
        self.out.day = Some(day);
        self.out.have_date = true;
        if matches!(self.peek(0), Some(b'T' | b't'))
            && self.peek(1).is_some_and(|b| b.is_ascii_digit())
        {
            let at = self.pos;
            return self.t_time(at);
        }
        self.expect_separator()
    }

    /// Whether the text ends here or goes on with a time: no word that a
    /// digit before it could belong to (`2024-01-32 days` is the 3rd and
    /// `2 days`).
    fn no_word_follows(&self) -> bool {
        match self.peek(0) {
            None => true,
            Some(b'T' | b't' | b' ') => self.peek(1).is_some_and(|b| b.is_ascii_digit()),
            Some(_) => false,
        }
    }

    /// `YYYY/M[M]/D[D]`. PHP reads a month above 12 or a missing day as
    /// an unexpected `/`, and a day digit that would make the day above 31
    /// as an unexpected character.
    fn slash_date(&mut self, start: usize) -> Step {
        if self.out.have_date {
            return Err(self.malformed(start, "Double date specification"));
        }
        let slash = start + 4;
        let year = self.digits(4)?;
        self.pos += 1;
        let n = self.digit_count();
        let month_ok = match n {
            1 => true,
            2 => {
                self.s[self.pos] <= b'1'
                    && (self.s[self.pos] == b'0' || self.s[self.pos + 1] <= b'2')
            }
            _ => false,
        };
        if n == 0 || !month_ok || self.peek(n) != Some(b'/') {
            return Err(self.malformed(slash, "Unexpected character"));
        }
        let month = self.digits(n)?;
        self.pos += 1;
        let day = self.day_of_month()?;
        if self.peek(0).is_some_and(|b| b.is_ascii_digit()) {
            return Err(self.malformed(self.pos, "Unexpected character"));
        }
        self.out.year = Some(year);
        self.out.month = Some(month);
        self.out.day = Some(day);
        self.out.have_date = true;
        if matches!(self.peek(0), Some(b'T' | b't'))
            && self.peek(1).is_some_and(|b| b.is_ascii_digit())
        {
            let at = self.pos;
            return self.t_time(at);
        }
        self.expect_separator()
    }

    /// The digit counts of day and month when a pointed date
    /// `D[D][.\t-]M[M][.-]YYYY` starts here (`n` digits): PHP's day is
    /// `[0-2]?[0-9]` or `3[01]`, its month `0?[0-9]` or `1[0-2]`, and the
    /// four-digit year must not go on with a digit.
    fn pointed_date_parts(&self, n: usize) -> Option<(usize, usize)> {
        let at = |i: usize| self.peek(i).unwrap_or(0);
        let day_ok = match n {
            1 => true,
            2 => at(0) <= b'2' || (at(0) == b'3' && at(1) <= b'1'),
            _ => false,
        };
        if !day_ok || !matches!(at(n), b'.' | b'\t' | b'-') {
            return None;
        }
        let m = self.s[(self.pos + n + 1).min(self.s.len())..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let first = at(n + 1);
        let month_ok = match m {
            1 => true,
            2 => first == b'0' || (first == b'1' && at(n + 2) <= b'2'),
            _ => false,
        };
        let year = n + m + 2;
        let year_ok = matches!(at(year - 1), b'.' | b'-')
            && (year..year + 4).all(|i| at(i).is_ascii_digit())
            && !at(year + 4).is_ascii_digit();
        (month_ok && year_ok).then_some((n, m))
    }

    /// `D[D][.\t-]M[M][.-]YYYY`, PHP's `pointeddate4`, then a separator
    /// or the end.
    fn pointed_date(&mut self, start: usize, (n, m): (usize, usize)) -> Step {
        if self.out.have_date {
            return Err(self.malformed(start, "Double date specification"));
        }
        let day = self.digits(n)?;
        self.pos += 1;
        let month = self.digits(m)?;
        self.pos += 1;
        let year = self.digits(4)?;
        self.out.year = Some(year);
        self.out.month = Some(month);
        self.out.day = Some(day);
        self.out.have_date = true;
        self.expect_separator()
    }

    /// The digit counts of month and day when an American date
    /// `M[M]/D[D]/YYYY` (or a year of two digits) starts here (`n` digits).
    fn american_date_parts(&self, n: usize) -> Option<(usize, usize)> {
        let at = |i: usize| self.peek(i).unwrap_or(0);
        let digits = |from: usize| {
            (from..from + 5)
                .take_while(|&i| at(i).is_ascii_digit())
                .count()
        };
        let month_ok = n == 1 || (n == 2 && (at(0) == b'0' || (at(0) == b'1' && at(1) <= b'2')));
        if !month_ok || at(n) != b'/' {
            return None;
        }
        let d = digits(n + 1);
        let first = at(n + 1);
        let day_ok = d == 1 || (d == 2 && (first <= b'2' || (first == b'3' && at(n + 2) <= b'1')));
        (day_ok && at(n + d + 1) == b'/' && matches!(digits(n + d + 2), 2 | 4)).then_some((n, d))
    }

    /// `M[M]/D[D]/YYYY` or `M[M]/D[D]/YY`, then a separator or the end.
    fn american_date(&mut self, start: usize, (n, d): (usize, usize)) -> Step {
        let month = self.digits(n)?;
        self.pos += 1;
        let day = self.digits(d)?;
        self.pos += 1;
        let year = self.short_or_long_year()?;
        self.set_date(start, Some(year), month, day)?;
        self.expect_separator()
    }

    /// A year of four digits, or of two: 70 to 99 are 19xx, the rest 20xx.
    fn short_or_long_year(&mut self) -> Result<i64, ParseError> {
        match self.digit_count() {
            4 => self.digits(4),
            2 => self
                .digits(2)
                .map(|year| year + if year < 70 { 2000 } else { 1900 }),
            _ => Err(ParseError::Unsupported),
        }
    }

    fn set_date(&mut self, start: usize, year: Option<i64>, month: i64, day: i64) -> Step {
        if self.out.have_date {
            return Err(self.malformed(start, "Double date specification"));
        }
        if year.is_some() {
            self.out.year = year;
        }
        self.out.month = Some(month);
        self.out.day = Some(day);
        self.out.have_date = true;
        Ok(())
    }

    /// PHP's error for a text that is only a date of two, two and four
    /// digits (`32.12.2024`, `13/13/2024`) with a day or a month that is
    /// too high: it depends on what else PHP can read in those digits,
    /// such as the time `01.13.20`.
    fn date_out_of_range(&self, start: usize) -> Option<ParseError> {
        let &[
            a,
            b,
            separator @ (b'-' | b'.' | b'/'),
            c,
            d,
            second,
            ref year @ ..,
        ] = &self.s[start..]
        else {
            return None;
        };
        let two = |a: u8, b: u8| {
            (a.is_ascii_digit() && b.is_ascii_digit()).then(|| (a - b'0') * 10 + (b - b'0'))
        };
        let (left, right) = (two(a, b)?, two(c, d)?);
        if start != 0
            || second != separator
            || year.len() != 4
            || !year.iter().all(u8::is_ascii_digit)
        {
            return None;
        }
        let (at, message) = match (separator, left, right) {
            (b'-', 32.., ..=12) | (b'.', ..=24, 13..=59) => (8, "Unexpected character"),
            (b'.', ..=24, 60..) => (4, "Double time specification"),
            (b'/', ..=12, 32..) => (4, "Double date specification"),
            _ => (0, "Unexpected character"),
        };
        Some(self.malformed(at, message))
    }

    /// The month whose name follows `at` after spaces, dots and dashes,
    /// and where the name ends.
    fn month_name_after(&self, mut at: usize) -> Option<(i64, usize)> {
        while matches!(self.s.get(at), Some(b' ' | b'\t' | b'.' | b'-')) {
            at += 1;
        }
        let length = self.s[at..]
            .iter()
            .take_while(|b| b.is_ascii_alphabetic())
            .count();
        let month = month_number(&self.s[at..at + length].to_ascii_lowercase())?;
        Some((month, at + length))
    }

    /// `D[D] Month YYYY`, `D[D]-Mon-YY` or `D[D] Month`: the day has `n`
    /// digits and the month name ends at `end`.
    fn day_month_date(&mut self, start: usize, n: usize, month: i64, end: usize) -> Step {
        let day = self.digits(n)?;
        if day > 31 {
            return Err(self.malformed(start, "Unexpected character"));
        }
        self.pos = end;
        while matches!(self.peek(0), Some(b' ' | b'\t' | b'.' | b'-')) {
            self.pos += 1;
        }
        let year = if self.digit_count() == 0 {
            self.pos = end;
            None
        } else {
            Some(self.short_or_long_year()?)
        };
        self.expect_separator()?;
        self.set_date(start, year, month, day)
    }

    /// A day of one or two digits, as PHP reads it: two digits only when
    /// they make at most 31.
    fn day_of_month(&mut self) -> Result<i64, ParseError> {
        let n = self.digit_count();
        if n == 0 {
            return Err(ParseError::Unsupported);
        }
        let two = n >= 2
            && match self.s[self.pos] {
                b'0'..=b'2' => true,
                b'3' => self.s[self.pos + 1] <= b'1',
                _ => false,
            };
        self.digits(if two { 2 } else { 1 })
    }

    /// `HH:MM` with an hour of `n` digits, both in their range.
    fn starts_with_time(&self, n: usize) -> bool {
        let text = &self.s[self.pos..];
        let hour = text[..n]
            .iter()
            .fold(0, |hour, digit| hour * 10 + (digit - b'0'));
        hour <= 24 && matches!(text.get(n..n + 3), Some([b':', b'0'..=b'5', b'0'..=b'9']))
    }

    /// `Month D[D][,] YYYY` or `Month D[D]` after the month name: the
    /// month is `month`, the day starts at the current position.
    fn textual_date(&mut self, start: usize, month: i64) -> Step {
        if self.out.have_date {
            return Err(self.malformed(start, "Double date specification"));
        }
        while matches!(self.peek(0), Some(b' ' | b'\t' | b'.')) {
            self.pos += 1;
        }
        let day_start = self.pos;
        let n = self.digit_count();
        let in_range = match n {
            1 => true,
            2 => {
                self.s[self.pos] <= b'2'
                    || (self.s[self.pos] == b'3' && self.s[self.pos + 1] <= b'1')
            }
            _ => false,
        };
        if n == 3 || (n == 2 && !in_range) {
            return Err(self.malformed(day_start, "Unexpected character"));
        }
        if n == 4 {
            // `March 2014`: the first day.
            let year = self.digits(4)?;
            self.expect_separator()?;
            return self.set_date(start, Some(year), month, 1);
        }
        if !in_range {
            return Err(ParseError::Unsupported);
        }
        let day = self.digits(n)?;
        let after_day = self.pos;
        while matches!(self.peek(0), Some(b' ' | b'\t' | b',' | b'.')) {
            self.pos += 1;
        }
        let year_start = self.pos;
        match self.digit_count() {
            4 => {
                let year = self.digits(4)?;
                self.out.year = Some(year);
            }
            n if n > 4 => return Err(self.malformed(year_start + 4, "Unexpected character")),
            // `Month D` without a year, before the end or a space and
            // no digit: the year stays unset.
            // PHP also reads `s`, `t`, `n`, `d`, `r` and `h` after the
            // day (`Sep 8 noon` is `Sep 8 n` and the zone `oon`): such a
            // text is refused.
            0 if !matches!(
                self.peek(0).map(|b| b.to_ascii_lowercase()),
                Some(b's' | b't' | b'n' | b'd' | b'r' | b'h')
            ) =>
            {
                self.pos = after_day;
                self.expect_separator()?;
            }
            // `Sep 8 10:00`: a date without a year, then a time.
            n @ 1..=2 if year_start > after_day && self.starts_with_time(n) => {
                // PHP reads no fraction in this form: it stops after the `.`.
                let seconds = self.s[year_start + n + 3..].strip_prefix(b":");
                if let Some([b'0'..=b'5', b'0'..=b'9', b'.', b'0'..=b'9', ..]) = seconds {
                    return Err(self.malformed(year_start + n + 7, "Unexpected character"));
                }
                self.pos = after_day;
                self.expect_day_separator()?;
                return self.set_date(start, None, month, day);
            }
            // Two-digit years and the rest.
            _ => return Err(ParseError::Unsupported),
        }
        self.out.month = Some(month);
        self.out.day = Some(day);
        self.out.have_date = true;
        self.expect_separator()
    }

    fn set_time(&mut self, start: usize, h: i64, i: i64, s: i64, fraction: Option<i64>) -> Step {
        if self.out.have_time {
            return Err(self.malformed(start, "Double time specification"));
        }
        if h > 24 || i > 59 || s > 60 {
            return Err(ParseError::Unsupported);
        }
        self.out.hour = Some(h);
        self.out.minute = Some(i);
        self.out.second = Some(s);
        self.out.fraction = fraction;
        self.out.have_time = true;
        self.out.day_name_time = false;
        Ok(())
    }

    /// `H:MM`, `HH:MM:SS` or `HH:MM:SS.frac` (minutes and seconds can have
    /// one digit); a zone may follow at once. `start` is before a `T`.
    ///
    /// PHP reads one digit of a number that is too high. When the rest is
    /// a time again (`12:61:30` is `12:6` and `1:30`), the error is a
    /// second time, else an unexpected character.
    #[allow(clippy::many_single_char_names)]
    fn time(&mut self, start: usize) -> Step {
        const UNEXPECTED: &str = "Unexpected character";
        const DOUBLE: &str = "Double time specification";
        let after_t = start != self.pos;
        let hour_at = self.pos;
        let n = self.digit_count();
        let h = self.digits(n)?;
        self.pos += 1; // ':'
        let minute_at = self.pos;
        let i = self.one_or_two_digits()?;
        if after_t && self.out.have_time {
            return Err(self.malformed(start, DOUBLE));
        }
        if h > 24 {
            return Err(if after_t {
                self.malformed(hour_at + 1, DOUBLE)
            } else {
                self.malformed(hour_at, UNEXPECTED)
            });
        }
        if self.out.have_time {
            return Err(self.malformed(start, DOUBLE));
        }
        let mut s = 0;
        let mut fraction = 0;
        if self.peek(0) == Some(b':') {
            self.pos += 1;
            let second_at = self.pos;
            s = self.one_or_two_digits()?;
            if i > 59 {
                return Err(self.malformed(minute_at + 1, DOUBLE));
            }
            if s > 60 {
                return Err(self.zone_or_end(second_at + 1, UNEXPECTED));
            }
            if self.peek(0) == Some(b'.') {
                self.pos += 1;
                let n = self.digit_count();
                // PHP keeps six digits and drops the rest.
                for k in 0..n.min(6) {
                    fraction = fraction * 10 + i64::from(self.s[self.pos + k] - b'0');
                }
                for _ in n.min(6)..6 {
                    fraction *= 10;
                }
                self.pos += n;
            }
        }
        if i > 59 {
            return Err(self.zone_or_end(minute_at + 1, UNEXPECTED));
        }
        self.set_time(start, h, i, s, Some(fraction))?;
        match self.peek(0) {
            None | Some(b'+' | b'-' | b'a'..=b'z' | b'A'..=b'Z') => Ok(()),
            Some(b) if is_space(b) => Ok(()),
            Some(_) => Err(ParseError::Unsupported),
        }
    }

    fn one_or_two_digits(&mut self) -> Result<i64, ParseError> {
        match self.digit_count() {
            n @ 1..=2 => self.digits(n),
            _ => Err(ParseError::Unsupported),
        }
    }

    /// The error at `position` when the text ends here, also after a `Z`;
    /// before another text PHP can read the last digit with it.
    fn zone_or_end(&self, position: usize, message: &'static str) -> ParseError {
        if matches!(&self.s[self.pos..], [] | [b'Z' | b'z']) {
            self.malformed(position, message)
        } else {
            ParseError::Unsupported
        }
    }

    /// `tHH`, `tHHMM`, `tHHMMSS` or `tHH:MM...`.
    fn t_time(&mut self, start: usize) -> Step {
        self.pos += 1;
        let n = self.digit_count();
        if matches!(n, 1 | 2) && self.peek(n) == Some(b':') {
            return self.time(start);
        }
        let (h, i, s, fraction) = match n {
            2 => (self.digits(2)?, 0, 0, Some(0)),
            4 => (self.digits(2)?, self.digits(2)?, 0, None),
            6 => (self.digits(2)?, self.digits(2)?, self.digits(2)?, Some(0)),
            _ => return Err(ParseError::Unsupported),
        };
        self.set_time(start, h, i, s, fraction)?;
        self.expect_separator()
    }

    /// The digits of the year when the text goes on with `YYYY-MM-DD`, the
    /// date that may have a sign and more than four digits of a year.
    fn signed_year_digits(&self) -> Option<usize> {
        let n = self.digit_count();
        let two = |at: usize, high: u8| {
            let &[b'-', a, b] = self.s.get(self.pos + at..self.pos + at + 3)? else {
                return None;
            };
            (a.is_ascii_digit() && b.is_ascii_digit() && (a - b'0') * 10 + (b - b'0') <= high)
                .then_some(())
        };
        ((4..=19).contains(&n) && two(n, 12).is_some() && two(n + 3, 31).is_some()).then_some(n)
    }

    /// `[+-]YYYY-MM-DD`, `[+-] N unit`, or a `+HH:MM` zone after a time.
    fn signed(&mut self, start: usize) -> Step {
        let sign = if self.s[self.pos] == b'-' { -1 } else { 1 };
        self.pos += 1;
        if let Some(n) = self.signed_year_digits() {
            return self.date(start, sign, n);
        }
        let adjacent = self.peek(0).is_some_and(|b| b.is_ascii_digit());
        while self.pos < self.s.len() && is_space(self.s[self.pos]) {
            self.pos += 1;
        }
        let n = self.digit_count();
        if n == 0 {
            return Err(ParseError::Unsupported);
        }
        let mut after = self.pos + n;
        while after < self.s.len() && is_space(self.s[after]) {
            after += 1;
        }
        if self.s.get(after).is_some_and(u8::is_ascii_alphabetic)
            || self.s.get(after) == Some(&0xc2)
        {
            let value = self.digits(n)?;
            return self.relative(sign * value);
        }
        if !adjacent {
            return Err(self.malformed(start, "Unexpected character"));
        }
        let seconds = self.zone_correction(n)?;
        if self.out.zone.is_some() {
            return self.another_zone(start);
        }
        let seconds = i32::try_from(sign * seconds).map_err(|_| ParseError::Unsupported)?;
        self.out.zone = Some(DateTimeZone::offset(seconds));
        Ok(())
    }

    /// PHP ignores a second zone and refuses a third one.
    fn another_zone(&mut self, start: usize) -> Step {
        if self.has_second_zone {
            return Err(self.malformed(start, "Double timezone specification"));
        }
        self.has_second_zone = true;
        Ok(())
    }

    /// A zone correction that starts with `n` digits, in seconds: `5`,
    /// `05`, `530`, `0530`, `053000`, `5:30` or `05:30:00`.
    fn zone_correction(&mut self, n: usize) -> Result<i64, ParseError> {
        let digits = &self.s[self.pos..self.pos + n];
        // PHP reads `-3600` as the zone correction `-36` and stops at the
        // digit after it.
        let length = zone_correction_length(digits);
        if length < n && !is_long_zone_correction(digits) {
            return Err(self.malformed(self.pos + length, "Unexpected character"));
        }
        let (h, m, s) = match n {
            1 | 2 if self.peek(n) == Some(b':') => {
                let colon = self.pos + n;
                let h = self.digits(n)?;
                if h > 24 {
                    // `+99` is nine hours and nine minutes.
                    return Err(self.malformed(colon, "Unexpected character"));
                }
                self.pos += 1;
                let minutes = self.digit_count();
                let length = match self.peek(0) {
                    Some(b'0'..=b'5') => minutes.min(2),
                    _ => minutes.min(1),
                };
                if length == 0 {
                    return Err(ParseError::Unsupported);
                }
                if length < minutes {
                    return Err(self.malformed(self.pos + length, "Unexpected character"));
                }
                let m = self.digits(length)?;
                let s = if self.peek(0) == Some(b':') {
                    self.pos += 1;
                    if n != 2 || length != 2 || self.digit_count() != 2 {
                        return Err(ParseError::Unsupported);
                    }
                    self.digits(2)?
                } else {
                    0
                };
                (h, m, s)
            }
            1 | 2 => (self.digits(n)?, 0, 0),
            3 => (self.digits(1)?, self.digits(2)?, 0),
            4 => (self.digits(2)?, self.digits(2)?, 0),
            _ => (self.digits(2)?, self.digits(2)?, self.digits(2)?),
        };
        // PHP carries seconds past 59 into the minutes (`:60` is one
        // minute more).
        Ok(h * 3600 + m * 60 + s)
    }

    /// The unit after a number.
    fn relative(&mut self, value: i64) -> Step {
        while self.pos < self.s.len() && is_space(self.s[self.pos]) {
            self.pos += 1;
        }
        let start = self.pos;
        while self.pos < self.s.len()
            && (self.s[self.pos].is_ascii_alphabetic() || matches!(self.s[self.pos], 0xc2 | 0xb5))
        {
            self.pos += 1;
        }
        let word_end = self.pos;
        let (unit, rest) = if let Some(unit) = unit(&self.s[start..word_end]) {
            (unit, None)
        } else {
            // PHP reads the longest unit that starts the word, then the
            // rest of the word as a new token (`+1 minut` is `+1 min` and
            // the zone `ut`).
            let (length, unit) =
                longest_unit_prefix(&self.s[start..word_end]).ok_or(ParseError::Unsupported)?;
            self.pos = start + length;
            (unit, Some(self.pos))
        };
        // `+1 day-2 hours` and `+1 hour+05:00` need no space.
        if rest.is_none() && !matches!(self.peek(0), Some(b'+' | b'-')) {
            self.expect_separator()?;
        }
        self.add_unit(unit, value)?;
        match rest {
            Some(rest) => self.word(rest),
            None => Ok(()),
        }
    }

    /// Adds `value` units to the relative part.
    fn add_unit(&mut self, unit: Unit, value: i64) -> Step {
        let r = &mut self.out.relative;
        let add = |field: &mut i64, by: i64| -> Step {
            *field = by.checked_add(*field).ok_or(ParseError::Unsupported)?;
            Ok(())
        };
        let scaled = |m: i64| value.checked_mul(m).ok_or(ParseError::Unsupported);
        match unit {
            Unit::Year => add(&mut r.year, value)?,
            Unit::Month => add(&mut r.month, value)?,
            Unit::Day(m) => add(&mut r.day, scaled(m)?)?,
            Unit::Hour => add(&mut r.hour, value)?,
            Unit::Minute => add(&mut r.minute, value)?,
            Unit::Second => add(&mut r.second, value)?,
            Unit::Microsecond(m) => add(&mut r.microsecond, scaled(m)?)?,
        }
        self.out.have_relative = true;
        Ok(())
    }

    /// `next`, `last`, `previous` or `this` (`value`) and a unit word
    /// after spaces (`next month`), a day name (`next tuesday`) or `week`
    /// (`next week`: a Monday-based week). Another word is refused.
    fn relative_text(&mut self, value: i64) -> Step {
        if !self.peek(0).is_some_and(is_space) {
            return Err(ParseError::Unsupported);
        }
        while self.peek(0).is_some_and(is_space) {
            self.pos += 1;
        }
        let start = self.pos;
        while self.pos < self.s.len()
            && (self.s[self.pos].is_ascii_alphabetic() || matches!(self.s[self.pos], 0xc2 | 0xb5))
        {
            self.pos += 1;
        }
        let word = &self.s[start..self.pos];
        let lower = word.to_ascii_lowercase();
        // `this` keeps a date already on the day, the others move it.
        let behavior = u8::from(value == 0);
        if let Some(day) = weekday_number(&lower) {
            self.expect_day_separator()?;
            let weeks = if value > 0 { value - 1 } else { value };
            self.add_unit(Unit::Day(7), weeks)?;
            self.set_weekday(day, behavior);
            return Ok(());
        }
        if lower == b"week" {
            self.expect_day_separator()?;
            self.add_unit(Unit::Day(7), value)?;
            let r = &mut self.out.relative;
            r.weekday = Some(Weekday {
                day: r.weekday.map_or(1, |w| w.day),
                behavior: 2,
            });
            return Ok(());
        }
        if lower.starts_with(b"week") {
            return Err(ParseError::Unsupported);
        }
        let unit = unit(word).ok_or(ParseError::Unsupported)?;
        self.expect_separator()?;
        self.add_unit(unit, value)
    }

    /// The end, a space or a comma after a day name.
    fn expect_day_separator(&self) -> Step {
        self.s
            .get(self.pos)
            .is_none_or(|&b| is_space(b) || b == b',')
            .ok_or(ParseError::Unsupported)
    }

    /// A day name: the day, and how a date on that day moves (a
    /// Monday-based week stays one). The time becomes midnight, but a
    /// time after the day name is read.
    const fn set_weekday(&mut self, day: i64, behavior: u8) {
        if self.out.hour.is_none() {
            self.out.day_name_time = true;
        }
        self.out.hour = Some(0);
        self.out.minute = Some(0);
        self.out.second = Some(0);
        self.out.fraction = Some(0);
        self.out.have_time = false;
        let r = &mut self.out.relative;
        let behavior = match r.weekday {
            Some(Weekday { behavior: 2, .. }) => 2,
            _ => behavior,
        };
        r.weekday = Some(Weekday { day, behavior });
        self.out.have_relative = true;
    }

    /// A day name alone (`monday`) or an ordinal word that starts
    /// `<ordinal> <day name> of`; `None` for another word.
    fn day_name_word(&mut self, lower: &[u8]) -> Option<Step> {
        let ordinal = ordinal_number(lower).or(match lower {
            b"next" => Some(1),
            b"last" | b"previous" => Some(-1),
            b"this" => Some(0),
            _ => None,
        });
        if let Some(amount) = ordinal
            && let Some(step) = self.weekday_of(amount)
        {
            return Some(step);
        }
        let day = weekday_number(lower)?;
        Some(
            self.expect_day_separator()
                .map(|()| self.set_weekday(day, 1)),
        )
    }

    /// `<ordinal> <day name> of` after the ordinal word (`first`... or
    /// `next`, `last`, `previous`, `this`: `amount`), when the text has
    /// that form; `None` otherwise (nothing is read).
    fn weekday_of(&mut self, amount: i64) -> Option<Step> {
        let mut at = self.pos;
        if !self.s.get(at).is_some_and(|&b| is_space(b)) {
            return None;
        }
        while self.s.get(at).is_some_and(|&b| is_space(b)) {
            at += 1;
        }
        let name_end = at
            + self.s[at..]
                .iter()
                .take_while(|b| b.is_ascii_alphabetic())
                .count();
        let day = weekday_number(&self.s[at..name_end].to_ascii_lowercase())?;
        let mut of = name_end;
        if !self.s.get(of).is_some_and(|&b| is_space(b)) {
            return None;
        }
        while self.s.get(of).is_some_and(|&b| is_space(b)) {
            of += 1;
        }
        let of_word = self.s.get(of..of + 2)?;
        if !of_word.eq_ignore_ascii_case(b"of") || !self.s.get(of + 2).is_none_or(|&b| is_space(b))
        {
            return None;
        }
        self.pos = of + 2;
        Some((|| {
            if !matches!(self.out.relative.special, Special::None) {
                return Err(ParseError::Unsupported);
            }
            let (special, weeks, behavior) = if amount > 0 {
                (Special::DayOfWeekInMonth, amount - 1, 1)
            } else {
                (Special::LastDayOfWeekInMonth, amount, u8::from(amount == 0))
            };
            self.out.relative.special = special;
            self.add_unit(Unit::Day(7), weeks)?;
            self.set_weekday(day, behavior);
            Ok(())
        })())
    }

    /// ` day of` after `first` or `last`, then the end or a space.
    fn day_of(&mut self, day_of: DayOf) -> Step {
        const REST: &[u8] = b" day of";
        let rest = self.s.get(self.pos..self.pos + REST.len());
        if !rest.is_some_and(|rest| rest.eq_ignore_ascii_case(REST))
            || self.out.relative.day_of != DayOf::None
        {
            return Err(ParseError::Unsupported);
        }
        self.pos += REST.len();
        self.expect_separator()?;
        self.out.relative.day_of = day_of;
        self.out.have_relative = true;
        Ok(())
    }

    const fn reset_time(&mut self, hour: i64) {
        self.out.hour = Some(hour);
        self.out.minute = Some(0);
        self.out.second = Some(0);
        self.out.fraction = Some(0);
        self.out.day_name_time = false;
    }

    fn word(&mut self, start: usize) -> Step {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_alphabetic() {
            self.pos += 1;
        }
        let word = &self.s[start..self.pos];
        let capitalized = word[0].is_ascii_uppercase()
            && word.len() > 1
            && word[1..].iter().all(u8::is_ascii_lowercase);
        let continues = matches!(self.peek(0), Some(b'/' | b'_' | b'-'))
            && self.peek(1).is_some_and(|b| b.is_ascii_alphabetic());
        if capitalized && continues {
            while matches!(self.peek(0), Some(b'/' | b'_' | b'-'))
                && self.peek(1).is_some_and(|b| b.is_ascii_alphabetic())
            {
                self.pos += 1;
                while self.pos < self.s.len() && self.s[self.pos].is_ascii_alphabetic() {
                    self.pos += 1;
                }
            }
            self.expect_separator()?;
            if self.out.zone.is_some() {
                return self.another_zone(start);
            }
            let name =
                str::from_utf8(&self.s[start..self.pos]).map_err(|_| ParseError::Unsupported)?;
            return match DateTimeZone::identifier(name) {
                Some(zone) => {
                    self.out.zone = Some(zone);
                    Ok(())
                }
                None => Err(self.malformed(start, NOT_FOUND)),
            };
        }
        let lower = word.to_ascii_lowercase();
        let day_of_follows = self
            .s
            .get(self.pos..self.pos + 4)
            .is_some_and(|rest| rest.eq_ignore_ascii_case(b" day"));
        match lower.as_slice() {
            b"first" if day_of_follows => return self.day_of(DayOf::First),
            b"last" if day_of_follows => return self.day_of(DayOf::Last),
            _ => {}
        }
        if let Some(step) = self.day_name_word(&lower) {
            return step;
        }
        match lower.as_slice() {
            b"next" => return self.relative_text(1),
            b"last" | b"previous" => return self.relative_text(-1),
            b"this" => return self.relative_text(0),
            _ => {}
        }
        if let Some(month) = month_number(&lower) {
            let mut at = self.pos;
            while matches!(self.s.get(at), Some(b' ' | b'\t' | b'.')) {
                at += 1;
            }
            if self.s.get(at).is_some_and(u8::is_ascii_digit) {
                return self.textual_date(start, month);
            }
        }
        self.expect_separator()?;
        match lower.as_slice() {
            b"now" => {}
            b"today" | b"midnight" => {
                self.reset_time(0);
                self.out.have_time = false;
            }
            b"noon" => {
                self.reset_time(12);
                self.out.have_time = true;
            }
            b"tomorrow" | b"yesterday" => {
                self.out.relative.day += if lower == b"tomorrow" { 1 } else { -1 };
                self.out.have_relative = true;
                self.reset_time(0);
                self.out.have_time = false;
            }
            b"ago" if self.out.have_relative && !self.out.has_day_name() => {
                self.out.relative.negate();
            }
            b"utc" | b"gmt" | b"z" => {
                // `UTC` as written is the identifier, other cases the
                // abbreviation, as for `new DateTimeZone()`.
                let is_identifier = word == b"UTC";
                if self.out.zone.is_some() {
                    return self.another_zone(start);
                }
                self.out.zone = if is_identifier {
                    Some(DateTimeZone::utc())
                } else {
                    DateTimeZone::abbreviation(&String::from_utf8_lossy(&lower))
                };
            }
            // PHP 8.4 reads these as an unknown zone, not as a day.
            b"tues" | b"wednes" | b"thur" | b"thurs" if self.out.zone.is_none() => {
                return Err(self.malformed(start, NOT_FOUND));
            }
            _ => return self.zone_word(start, &lower),
        }
        Ok(())
    }

    /// A word that is no keyword: a zone abbreviation or identifier
    /// without `/`, like `Japan`, or an unknown word.
    fn zone_word(&mut self, start: usize, lower: &[u8]) -> Step {
        let is_keyword = |w: &[u8]| KEYWORDS.iter().any(|k| k.as_bytes() == w);
        let is_abbreviation = |w: &[u8]| ABBREVIATIONS.iter().any(|a| a.as_bytes() == w);
        // A keyword may start a longer word PHP still reads (`mondays`).
        if KEYWORDS
            .iter()
            .any(|k| k.len() >= 3 && lower.starts_with(k.as_bytes()))
            || (is_keyword(lower) && lower.len() > 1)
        {
            return Err(ParseError::Unsupported);
        }
        let word = &self.s[start..self.pos];
        if is_abbreviation(lower) {
            if self.out.zone.is_some() {
                return self.another_zone(start);
            }
            self.out.zone = str::from_utf8(lower)
                .ok()
                .and_then(DateTimeZone::abbreviation);
            return Ok(());
        }
        if word.len() > 6 {
            // PHP reads a zone of at most six letters, unless a longer
            // keyword starts the word.
            let prefix = &lower[..6];
            if KEYWORDS
                .iter()
                .any(|k| k.len() > 6 && lower.starts_with(k.as_bytes()))
                || is_abbreviation(prefix)
                || str::from_utf8(&word[..6])
                    .ok()
                    .and_then(DateTimeZone::identifier)
                    .is_some()
            {
                return Err(ParseError::Unsupported);
            }
            if self.out.zone.is_some() {
                return Err(ParseError::Unsupported);
            }
            return Err(self.malformed(start, NOT_FOUND));
        }
        if self.out.zone.is_some() {
            return self.another_zone(start);
        }
        match str::from_utf8(word).ok().and_then(DateTimeZone::identifier) {
            Some(zone) => {
                self.out.zone = Some(zone);
                Ok(())
            }
            None => Err(self.malformed(start, NOT_FOUND)),
        }
    }
}
