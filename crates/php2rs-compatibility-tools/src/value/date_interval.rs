//! `DateInterval`: `new DateInterval($duration)` for ISO 8601 durations
//! and `format()`.
//!
//! The constructor reads `P[nY][nM][nW][nD][T[nH][nM][nS]]` (in that order,
//! at least one part, at least one after `T`, weeks added to days as PHP 8
//! does) and `P0001-02-03T04:05:06`. Around it can be blanks, dots, commas,
//! slashes, recurrences (`R5`) and dates (`20200102T030405Z`), and there can
//! be more than one duration. A text without a duration is PHP's "Failed to
//! parse interval (...)", any other text "Unknown or bad format (...)". Two
//! dates without a duration, for which PHP gives their difference, are
//! refused ([`Unsupported`]).

// Sources: the PHP manual and the answers of PHP 8.4.27 (`scripts/record.sh
// value-date-interval`).

use std::fmt::Write;

use crate::date::methods::call_interval;
use crate::value::array::PhpArray;
use crate::value::dateparse::Unsupported;
use crate::value::string::PhpString;
use crate::value::value::{PhpObject, Thrown, Value};

/// A `DateInterval` built from a duration: no `days` (`false`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DateInterval {
    /// `$y`: years. The next fields are `$m` months, `$d` days, `$h` hours,
    /// `$i` minutes and `$s` seconds.
    pub y: i64,
    pub m: i64,
    pub d: i64,
    pub h: i64,
    pub i: i64,
    pub s: i64,
    /// Microseconds (`$f` is this over 1,000,000).
    pub microsecond: i64,
    /// `$invert`: 1 for a negative interval.
    pub invert: bool,
}

impl DateInterval {
    pub const CLASS: &'static str = "DateInterval";

    /// `new DateInterval($duration)`: the interval, or the message of
    /// the `DateMalformedIntervalStringException` PHP throws.
    pub fn new(duration: &[u8]) -> Result<Result<Self, PhpString>, Unsupported> {
        let thrown = |reason: &[u8]| {
            let message = [reason, b" (", duration, b")"].concat();
            Ok(Err(PhpString::from(message)))
        };
        let Some(texts) = Texts::read(duration) else {
            return thrown(b"Unknown or bad format");
        };
        match texts {
            Texts {
                duration: Some(interval),
                ..
            } => Ok(Ok(interval)),
            Texts { dates: ..2, .. } => thrown(b"Failed to parse interval"),
            Texts { .. } => Err(Unsupported(String::from_utf8_lossy(duration).into_owned())),
        }
    }

    /// `format($format)` for `%Y %y %M %m %D %d %H %h %I %i %S %s %F %f %R
    /// %r %a %%`; any other `%x` is copied, as PHP copies it. `%a` is
    /// "(unknown)": an interval built from a duration has no day count.
    pub fn format(&self, format: &str) -> String {
        self.format_with_days(format, None)
    }

    /// `format($format)` of an interval with the property `days`.
    pub(crate) fn format_with_days(&self, format: &str, days: Option<i64>) -> String {
        let mut out = String::new();
        let mut chars = format.chars();
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            let _ = match chars.next() {
                Some('Y') => write!(out, "{:02}", self.y),
                Some('y') => write!(out, "{}", self.y),
                Some('M') => write!(out, "{:02}", self.m),
                Some('m') => write!(out, "{}", self.m),
                Some('D') => write!(out, "{:02}", self.d),
                Some('d') => write!(out, "{}", self.d),
                Some('H') => write!(out, "{:02}", self.h),
                Some('h') => write!(out, "{}", self.h),
                Some('I') => write!(out, "{:02}", self.i),
                Some('i') => write!(out, "{}", self.i),
                Some('S') => write!(out, "{:02}", self.s),
                Some('s') => write!(out, "{}", self.s),
                Some('F') => write!(out, "{:06}", self.microsecond),
                Some('f') => write!(out, "{}", self.microsecond),
                Some('R') => write!(out, "{}", if self.invert { '-' } else { '+' }),
                Some('r') => write!(out, "{}", if self.invert { "-" } else { "" }),
                Some('a') => match days {
                    Some(days) => write!(out, "{days}"),
                    None => write!(out, "(unknown)"),
                },
                Some(other) if other != '%' => write!(out, "%{other}"),
                Some(_) | None => write!(out, "%"),
            };
        }
        out
    }
}

/// What a text of the constructor holds.
#[derive(Default)]
struct Texts {
    /// The durations. Of two, the second one sets its years, months, hours,
    /// minutes and seconds again and adds its days.
    duration: Option<DateInterval>,
    /// The number of dates.
    dates: usize,
}

impl Texts {
    /// `None` when a part is none of the known ones.
    fn read(mut text: &[u8]) -> Option<Self> {
        // The blanks at the ends do not count, but one character stays.
        let blank = |b: u8| b.is_ascii_whitespace() || b == 0x0b;
        while let [first, rest @ ..] = text
            && !rest.is_empty()
            && blank(*first)
        {
            text = rest;
        }
        while let [rest @ .., last] = text
            && !rest.is_empty()
            && blank(*last)
        {
            text = rest;
        }
        if text.is_empty() {
            return None;
        }
        let mut texts = Self::default();
        while let Some((&first, rest)) = text.split_first() {
            text = match first {
                b' ' | b'\t' | b'\n' | b'\0' | b',' | b'.' | b'/' => rest,
                b'R' => match digits(rest) {
                    ([], _) => return None,
                    (_, rest) => rest,
                },
                b'P' => {
                    let interval = texts.duration.get_or_insert_default();
                    match numbers(rest, b"0000-00-00T00:00:00") {
                        Some((date, rest)) if is_date(&date) => {
                            [
                                interval.y, interval.m, interval.d, interval.h, interval.i,
                                interval.s,
                            ] = date;
                            rest
                        }
                        _ => interval.read(rest)?,
                    }
                }
                _ => {
                    let (date, rest) = numbers(text, b"00000000T000000Z")
                        .or_else(|| numbers(text, b"0000-00-00T00:00:00Z"))?;
                    if date[1] == 0 || date[2] == 0 || !is_date(&date) {
                        return None;
                    }
                    texts.dates += 1;
                    rest
                }
            };
        }
        Some(texts)
    }
}

/// The ranges of the numbers of a date and time. Only a duration can have
/// the month or the day 0.
const fn is_date(&[_, month, day, hour, minute, second]: &[i64; 6]) -> bool {
    month <= 12 && day <= 31 && hour <= 24 && minute <= 59 && second <= 59
}

/// The digits that a text starts with, and the rest.
fn digits(text: &[u8]) -> (&[u8], &[u8]) {
    let end = text.iter().take_while(|b| b.is_ascii_digit()).count();
    text.split_at(end)
}

/// The number of some digits.
fn number(digits: &[u8]) -> i64 {
    digits
        .iter()
        .fold(0, |number, digit| number * 10 + i64::from(digit - b'0'))
}

/// The numbers (four digits, then two digits each) of a text that starts
/// with `pattern`, in which `0` is any digit, and the rest of the text.
fn numbers<'a>(text: &'a [u8], pattern: &[u8]) -> Option<([i64; 6], &'a [u8])> {
    let (text, rest) = text.split_at_checked(pattern.len())?;
    let matches = text
        .iter()
        .zip(pattern)
        .all(|(byte, pattern)| match pattern {
            b'0' => byte.is_ascii_digit(),
            _ => byte == pattern,
        });
    if !matches {
        return None;
    }
    let digits: Vec<u8> = text.iter().copied().filter(u8::is_ascii_digit).collect();
    let two = |at: usize| number(&digits[at..at + 2]);
    let numbers = [
        number(&digits[..4]),
        two(4),
        two(6),
        two(8),
        two(10),
        two(12),
    ];
    Some((numbers, rest))
}

impl DateInterval {
    /// Reads the parts after a `P` and gives the rest of the text: numbers
    /// of up to twelve digits with their signs, each sign once and in this
    /// order, at least one, and at least one after `T`.
    fn read<'a>(&mut self, mut text: &'a [u8]) -> Option<&'a [u8]> {
        let mut signs: &[u8] = b"YMWD";
        let mut in_time = false;
        let mut parts = 0;
        loop {
            if !in_time && let Some(rest) = text.strip_prefix(b"T") {
                (text, signs, in_time, parts) = (rest, b"HMS", true, 0);
            }
            let (digits, rest) = digits(text);
            let part = rest.split_first().and_then(|(sign, rest)| {
                let position = signs.iter().position(|known| known == sign)?;
                Some((*sign, &signs[position + 1..], rest))
            });
            let Some((sign, next, rest)) = part.filter(|_| (1..=12).contains(&digits.len())) else {
                // A date can follow a duration.
                return (parts > 0).then_some(text);
            };
            signs = next;
            let number = number(digits);
            match (in_time, sign) {
                (false, b'Y') => self.y = number,
                (false, b'M') => self.m = number,
                (false, b'W') => self.d += 7 * number,
                (false, _) => self.d += number,
                (true, b'H') => self.h = number,
                (true, b'M') => self.i = number,
                (true, _) => self.s = number,
            }
            text = rest;
            parts += 1;
        }
    }
}

impl PhpObject for DateInterval {
    fn class(&self) -> &str {
        Self::CLASS
    }

    fn methods(&self) -> Vec<String> {
        vec!["format".to_owned()]
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        call_interval(self, None, name, arguments)
    }

    fn properties(&self) -> PhpArray {
        let mut properties = PhpArray::new();
        properties.insert("y", self.y.into());
        properties.insert("m", self.m.into());
        properties.insert("d", self.d.into());
        properties.insert("h", self.h.into());
        properties.insert("i", self.i.into());
        properties.insert("s", self.s.into());
        #[expect(clippy::cast_precision_loss, reason = "microseconds below 10^6")]
        properties.insert("f", (self.microsecond as f64 / 1_000_000.0).into());
        properties.insert("invert", i64::from(self.invert).into());
        properties.insert("days", false.into());
        properties.insert("from_string", false.into());
        properties
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_durations_as_php_does() {
        let data: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/value/data/date_interval.json"))
                .unwrap();
        for case in data["cases"].as_array().unwrap() {
            let digits = case[0].as_str().unwrap();
            let text: Vec<u8> = (0..digits.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&digits[i..i + 2], 16).unwrap())
                .collect();
            let shown = String::from_utf8_lossy(&text);
            let outcome = match DateInterval::new(&text) {
                Ok(Ok(interval)) => interval.format("%y %m %d %h %i %s"),
                Ok(Err(message)) if message.as_bytes().starts_with(b"Failed") => "empty".into(),
                Ok(Err(_)) => "malformed".into(),
                Err(_) => "dates".into(),
            };
            assert_eq!(case[1], outcome, "{shown:?}");
        }
    }
}
