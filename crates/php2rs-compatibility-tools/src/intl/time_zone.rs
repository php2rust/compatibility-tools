//! `IntlTimeZone::createTimeZone()` and `getID()`: ICU 78.3's zone IDs
//! (`data/icu_timezone_ids.txt`, written from the oracle's answers by
//! `scripts/record.sh intl-timezone-locale`) and custom `GMT+hh:mm` IDs.

use std::error::Error;
use std::fmt::{self, Display, Formatter};
use std::ops::Range;
use std::sync::LazyLock;

static IDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    include_str!("../../data/intl/icu_timezone_ids.txt")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .collect()
});

/// ICU's ID for a zone it does not know.
pub const UNKNOWN_ZONE_ID: &str = "Etc/Unknown";

/// A zone ID this port does not read: a custom ID with digits that are not
/// ASCII (ICU reads any Unicode decimal digit there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedTimeZoneId(pub String);

impl Display for UnsupportedTimeZoneId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "IntlTimeZone::createTimeZone({:?}): custom IDs with digits other than ASCII are not supported",
            self.0
        )
    }
}

impl Error for UnsupportedTimeZoneId {}

/// `IntlTimeZone`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntlTimeZone {
    id: String,
}

impl IntlTimeZone {
    /// `IntlTimeZone::createTimeZone($timezoneId)`: an ICU zone ID as
    /// written (case-sensitive), a custom `GMT` offset (normalised), or
    /// ICU's unknown zone (`Etc/Unknown`).
    pub fn create_time_zone(timezone_id: &str) -> Result<Self, UnsupportedTimeZoneId> {
        if IDS.binary_search(&timezone_id).is_ok() {
            return Ok(Self {
                id: timezone_id.to_owned(),
            });
        }
        let id = match custom_id(timezone_id) {
            Custom::Id(id) => id,
            Custom::Unknown => UNKNOWN_ZONE_ID.to_owned(),
            Custom::Unsupported => return Err(UnsupportedTimeZoneId(timezone_id.to_owned())),
        };
        Ok(Self { id })
    }

    /// `getID()`.
    pub fn get_id(&self) -> &str {
        &self.id
    }

    /// `IntlTimeZone::createEnumeration()`: ICU's zone IDs.
    pub fn create_enumeration() -> impl Iterator<Item = &'static str> {
        IDS.iter().copied()
    }
}

enum Custom {
    Id(String),
    Unknown,
    Unsupported,
}

/// Fields of one to two ASCII digits, then exactly two.
fn colon_fields(rest: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = rest.split(':').collect();
    let number = |part: &str, lengths: &[usize]| -> Option<u32> {
        (lengths.contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };
    match parts.as_slice() {
        [h, m] => Some((number(h, &[1, 2])?, number(m, &[2])?, 0)),
        [h, m, s] => Some((number(h, &[1, 2])?, number(m, &[2])?, number(s, &[2])?)),
        _ => None,
    }
}

/// `h`, `hh`, `hmm`, `hhmm`, `hmmss`, `hhmmss`.
fn digit_fields(rest: &str) -> Option<(u32, u32, u32)> {
    if !rest.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n = |range: Range<usize>| rest.get(range).and_then(|s| s.parse().ok());
    match rest.len() {
        1 | 2 => Some((n(0..rest.len())?, 0, 0)),
        3 => Some((n(0..1)?, n(1..3)?, 0)),
        4 => Some((n(0..2)?, n(2..4)?, 0)),
        5 => Some((n(0..1)?, n(1..3)?, n(3..5)?)),
        6 => Some((n(0..2)?, n(2..4)?, n(4..6)?)),
        _ => None,
    }
}

/// A custom ID: `GMT` (any case), a sign, then hours, minutes and seconds
/// in one of ICU's forms, each in range.
fn custom_id(id: &str) -> Custom {
    let Some(prefix) = id.get(..3) else {
        return Custom::Unknown;
    };
    if !prefix.eq_ignore_ascii_case("GMT") {
        return Custom::Unknown;
    }
    let rest = &id[3..];
    let (sign, rest) = match rest.as_bytes().first() {
        Some(b'+') => ('+', &rest[1..]),
        Some(b'-') => ('-', &rest[1..]),
        _ => return Custom::Unknown,
    };
    if !rest.is_ascii() {
        return Custom::Unsupported;
    }
    let fields = if rest.contains(':') {
        colon_fields(rest)
    } else {
        digit_fields(rest)
    };
    let Some((h, m, s)) = fields else {
        return Custom::Unknown;
    };
    if h > 23 || m > 59 || s > 59 {
        return Custom::Unknown;
    }
    if h == 0 && m == 0 && s == 0 {
        return Custom::Id("GMT".to_owned());
    }
    if s == 0 {
        Custom::Id(format!("GMT{sign}{h:02}:{m:02}"))
    } else {
        Custom::Id(format!("GMT{sign}{h:02}:{m:02}:{s:02}"))
    }
}
