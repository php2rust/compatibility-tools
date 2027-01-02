//! `DateTimeZone`: an IANA identifier (type 3), a fixed UTC offset
//! (type 1) or an abbreviation (type 2: `EST`, `EDT`, `GMT`, `Z`...; the
//! offset and DST flag PHP gives each key of `listAbbreviations()` are in
//! `data/abbreviations.tsv`). Identifiers come from the IANA time zone
//! database that jiff bundles; PHP bundles its own copy of the same
//! database. `getTransitions()` reads the same database.
//!
//! Names follow PHP: `new DateTimeZone('europe/paris')` finds
//! `Europe/Paris` but keeps the name as written; `UTC` written exactly so
//! is an identifier, any other case of it an abbreviation.
//!
//! Upstream: none

use std::str;
use std::sync::LazyLock;

use jiff::tz::{AmbiguousOffset, TimeZone as JiffZone};
use jiff::{civil, tz};

use super::civil::{Fields, SECONDS_PER_DAY};
use super::error::DateError;
use super::from_format;
use crate::value::datetime;

/// The largest offset that `new DateTimeZone()` takes: `+99:59:59`.
const MAX_OFFSET: i32 = 99 * 3600 + 59 * 60 + 59;

/// One abbreviation: the key (lower case), the name PHP gives it, its UTC
/// offset in seconds with DST included, and its DST flag.
#[derive(Debug)]
struct Abbreviation {
    key: String,
    name: String,
    offset: i32,
    dst: bool,
}

/// `data/abbreviations.tsv`, written from the oracle's answers.
static ABBREVIATION_TABLE: LazyLock<Vec<Abbreviation>> = LazyLock::new(|| {
    include_str!("../../data/date/abbreviations.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some(Abbreviation {
                key: fields.next()?.to_owned(),
                name: fields.next()?.to_owned(),
                offset: fields.next()?.parse().ok()?,
                dst: fields.next()? == "1",
            })
        })
        .collect()
});

/// A time in which a zone's daylight saving time is the *earlier* one: the
/// summer time is the standard time, and the winter has a negative save.
/// jiff's database marks the summer there, PHP's marks the winter.
struct NegativeSave {
    zones: &'static [&'static str],
    start: i64,
    end: i64,
    /// The offset of the standard time.
    standard: i32,
}

const NEGATIVE_SAVES: &[NegativeSave] = &[
    // Since the end of October 2018, until September 2026.
    NegativeSave {
        zones: &["Africa/Casablanca", "Africa/El_Aaiun"],
        start: 1_540_692_000,
        end: 1_789_866_000,
        standard: 3600,
    },
    NegativeSave {
        zones: &["Africa/Windhoek"],
        start: 764_200_800,
        end: 1_508_796_000,
        standard: 7200,
    },
    NegativeSave {
        zones: &["Europe/Dublin", "Eire"],
        start: -37_242_000,
        end: i64::MAX,
        standard: 3600,
    },
    // The winter of 1946.
    NegativeSave {
        zones: &["Europe/Prague", "Europe/Bratislava"],
        start: -728_517_600,
        end: -721_260_000,
        standard: 3600,
    },
];

impl NegativeSave {
    fn of(zone: &str) -> Option<&'static Self> {
        NEGATIVE_SAVES
            .iter()
            .find(|save| save.zones.iter().any(|z| z.eq_ignore_ascii_case(zone)))
    }
}

/// One entry of `DateTimeZone::getTransitions()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transition {
    /// `ts`: the instant, in seconds since the epoch.
    pub ts: i64,
    /// `time`: the instant as `Y-m-d\TH:i:sP` in UTC.
    pub time: String,
    /// `offset`: the UTC offset from this instant on, in seconds.
    pub offset: i32,
    /// `isdst`.
    pub isdst: bool,
    /// `abbr`.
    pub abbr: String,
}

/// `DateTimeZone`.
#[derive(Debug, Clone)]
pub struct DateTimeZone {
    kind: Kind,
}

#[derive(Debug, Clone)]
enum Kind {
    /// `timezone_type` 3.
    Id { name: String, tz: JiffZone },
    /// `timezone_type` 1, in seconds east of UTC.
    Offset(i32),
    /// `timezone_type` 2: name, offset in seconds (DST included), DST.
    Abbr {
        name: String,
        offset: i32,
        dst: bool,
    },
}

/// What a zone says about one instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OffsetInfo {
    pub offset: i32,
    pub dst: bool,
    pub abbreviation: String,
}

/// How a local time that occurs twice (a fall-back hour) or never (a
/// spring-forward gap) becomes an instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hint {
    /// Copying fields without DST information (`__unserialize()`, the
    /// constructor with a zone argument): the offset in effect at the
    /// local time read as UTC.
    None,
    /// Prefer the occurrence with this DST flag (`modify()` and the
    /// setters keep the flag of the date they change; an identifier
    /// written in the date text asks for DST).
    Dst(bool),
}

/// 400 Gregorian years, after which the calendar (and a POSIX rule)
/// repeats.
const PERIOD: i64 = 146_097 * SECONDS_PER_DAY;
/// jiff answers for years -9999 to 9999; instants beyond about year 8000
/// are moved into range by whole periods.
const LIMIT: i64 = 190_000_000_000;

const fn shift(seconds: i64) -> (i64, i64) {
    if seconds > LIMIT {
        let k = (seconds - LIMIT) / PERIOD + 1;
        (seconds - k * PERIOD, k * PERIOD)
    } else if seconds < -LIMIT {
        let k = (-LIMIT - seconds) / PERIOD + 1;
        (seconds + k * PERIOD, -k * PERIOD)
    } else {
        (seconds, 0)
    }
}

impl DateTimeZone {
    /// `new DateTimeZone($timezone)`.
    pub fn new(timezone: &str) -> Result<Self, DateError> {
        let bad = || {
            DateError::InvalidTimeZone(format!(
                "DateTimeZone::__construct(): Unknown or bad timezone ({timezone})"
            ))
        };
        // PHP reads the text as `createFromFormat()` reads a zone.
        let mut end = 0;
        let zone = from_format::zone(timezone.as_bytes(), &mut end);
        match zone.filter(|_| end == timezone.len()) {
            Some(zone) if zone.fixed_offset().is_some_and(|o| o.abs() > MAX_OFFSET) => {
                Err(DateError::InvalidTimeZone(format!(
                    "DateTimeZone::__construct(): Timezone offset is out of range ({timezone})"
                )))
            }
            Some(zone) => Ok(zone),
            None => Err(bad()),
        }
    }

    /// An IANA identifier, found without regard to case and named as
    /// written. `None` when the database has no such zone.
    pub(crate) fn identifier(name: &str) -> Option<Self> {
        if !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
            || name.eq_ignore_ascii_case("Etc/Unknown")
        {
            return None;
        }
        let tz = JiffZone::get(name).ok()?;
        Some(Self {
            kind: Kind::Id {
                name: name.to_owned(),
                tz,
            },
        })
    }

    /// `new DateTimeZone('UTC')`.
    pub fn utc() -> Self {
        Self {
            kind: Kind::Id {
                name: "UTC".to_owned(),
                tz: JiffZone::UTC,
            },
        }
    }

    /// A type 1 zone (`+02:00`), as `@timestamp` and `P` give.
    pub(crate) const fn offset(seconds: i32) -> Self {
        Self {
            kind: Kind::Offset(seconds),
        }
    }

    /// The zone with the offset 0.
    pub(crate) fn without_offset(self) -> Self {
        match self.kind {
            Kind::Abbr { name, .. } => Self {
                kind: Kind::Abbr {
                    name,
                    offset: 0,
                    dst: false,
                },
            },
            Kind::Id { .. } | Kind::Offset(_) => Self::offset(0),
        }
    }

    /// The type 2 zone of an abbreviation, in any case (`est`, `EDT`,
    /// `Z`). `None` when PHP knows no such abbreviation.
    pub(crate) fn abbreviation(name: &str) -> Option<Self> {
        ABBREVIATION_TABLE
            .iter()
            .find(|a| a.key.eq_ignore_ascii_case(name))
            .map(|a| Self {
                kind: Kind::Abbr {
                    name: a.name.clone(),
                    offset: a.offset,
                    dst: a.dst,
                },
            })
    }

    /// `getName()`.
    pub fn get_name(&self) -> String {
        match &self.kind {
            Kind::Id { name, .. } | Kind::Abbr { name, .. } => name.clone(),
            Kind::Offset(seconds) => offset_name(*seconds),
        }
    }

    /// `timezone_type` of `(array) $date`: 1 offset, 2 abbreviation, 3
    /// identifier.
    pub const fn timezone_type(&self) -> u8 {
        match self.kind {
            Kind::Offset(_) => 1,
            Kind::Abbr { .. } => 2,
            Kind::Id { .. } => 3,
        }
    }

    pub(crate) const fn is_identifier(&self) -> bool {
        matches!(self.kind, Kind::Id { .. })
    }

    /// `getTransitions($timestampBegin, $timestampEnd)`: `None` (PHP's
    /// `false`) for offset and abbreviation zones. For an identifier, the
    /// state at `$timestampBegin` first, then each transition from
    /// `$timestampBegin` to `$timestampEnd`, both included (a transition at
    /// `$timestampBegin` is listed twice, as PHP does).
    pub fn get_transitions(
        &self,
        timestamp_begin: i64,
        timestamp_end: i64,
    ) -> Option<Vec<Transition>> {
        let Kind::Id { tz, name } = &self.kind else {
            return None;
        };
        let entry = |ts: i64, info: OffsetInfo| Transition {
            ts,
            time: utc_text(ts),
            offset: info.offset,
            isdst: info.dst,
            abbr: info.abbreviation,
        };
        let mut transitions = vec![entry(timestamp_begin, self.info(timestamp_begin))];
        if timestamp_end < timestamp_begin {
            return Some(transitions);
        }
        let Ok(start) =
            jiff::Timestamp::new(timestamp_begin.saturating_sub(1).clamp(-LIMIT, LIMIT), 0)
        else {
            return Some(transitions);
        };
        let save = NegativeSave::of(name);
        let mut times: Vec<i64> = tz
            .following(start)
            .map(|transition| transition.timestamp().as_second())
            .take_while(|ts| *ts <= timestamp_end)
            .collect();
        if let Some(save) = save {
            // The start changes the flag, also when it changes no offset.
            if (timestamp_begin..=timestamp_end).contains(&save.start) {
                times.push(save.start);
                times.sort_unstable();
                times.dedup();
            }
            times.retain(|ts| self.info(*ts) != self.info(ts - 1));
        }
        transitions.extend(times.into_iter().map(|ts| entry(ts, self.info(ts))));
        Some(transitions)
    }

    /// The offset, DST flag and abbreviation in effect at an instant.
    pub(crate) fn info(&self, sse: i64) -> OffsetInfo {
        match &self.kind {
            Kind::Offset(seconds) => OffsetInfo {
                offset: *seconds,
                dst: false,
                // timelib writes it into 9 bytes (`GMT+hhmm` and the
                // NUL), so an offset of 100 hours or more is cut short.
                abbreviation: {
                    let mut text = format!("GMT{}", offset_text(*seconds, false));
                    text.truncate(8);
                    text
                },
            },
            Kind::Abbr { name, offset, dst } => OffsetInfo {
                offset: *offset,
                dst: *dst,
                abbreviation: name.clone(),
            },
            Kind::Id { tz, name } => {
                let (shifted, _) = shift(sse);
                match jiff::Timestamp::new(shifted, 0) {
                    Ok(ts) => {
                        let info = tz.to_offset_info(ts);
                        let offset = info.offset().seconds();
                        let dst = match NegativeSave::of(name) {
                            Some(save) if (save.start..save.end).contains(&sse) => {
                                offset < save.standard
                            }
                            _ => info.dst().is_dst(),
                        };
                        OffsetInfo {
                            offset,
                            dst,
                            abbreviation: info.abbreviation().to_owned(),
                        }
                    }
                    // Unreachable after the shift; UTC keeps the value total.
                    Err(_) => OffsetInfo {
                        offset: 0,
                        dst: false,
                        abbreviation: "UTC".to_owned(),
                    },
                }
            }
        }
    }

    /// The offsets jiff gives for a local time in an identifier zone.
    fn ambiguous(&self, local: i64) -> Option<AmbiguousOffset> {
        let Kind::Id { tz, .. } = &self.kind else {
            return None;
        };
        let (shifted, _) = shift(local);
        let f = Fields::from_local(shifted, 0);
        let civil = civil::DateTime::new(
            i16::try_from(f.year).ok()?,
            i8::try_from(f.month).ok()?,
            i8::try_from(f.day).ok()?,
            i8::try_from(f.hour).ok()?,
            i8::try_from(f.minute).ok()?,
            i8::try_from(f.second).ok()?,
            0,
        )
        .ok()?;
        Some(tz.to_ambiguous_timestamp(civil).offset())
    }

    /// Whether a local time falls in a spring-forward gap.
    pub(crate) fn in_gap(&self, local: i64) -> bool {
        matches!(self.ambiguous(local), Some(AmbiguousOffset::Gap { .. }))
    }

    /// Whether a local time occurs twice (a fall-back hour).
    pub(crate) fn in_fold(&self, local: i64) -> bool {
        matches!(self.ambiguous(local), Some(AmbiguousOffset::Fold { .. }))
    }

    /// The DST flag of an offset zone or an abbreviation; `None` for an
    /// identifier.
    pub(crate) const fn fixed_dst(&self) -> Option<bool> {
        match &self.kind {
            Kind::Offset(_) => Some(false),
            Kind::Abbr { dst, .. } => Some(*dst),
            Kind::Id { .. } => None,
        }
    }

    /// The offset of a zone that has only one: an offset zone, an
    /// abbreviation, or the identifier `UTC`. `None` for other identifiers.
    pub(crate) fn fixed_offset(&self) -> Option<i32> {
        match &self.kind {
            Kind::Offset(seconds) => Some(*seconds),
            Kind::Abbr { offset, .. } => Some(*offset),
            Kind::Id { name, .. } if name.eq_ignore_ascii_case("UTC") => Some(0),
            Kind::Id { .. } => None,
        }
    }

    /// The instant (seconds since the epoch) of a local time, given as
    /// local seconds since 1970-01-01 00:00:00.
    pub(crate) fn to_instant(&self, local: i64, hint: Hint) -> i64 {
        match &self.kind {
            Kind::Offset(seconds) => return local - i64::from(*seconds),
            Kind::Abbr { offset, .. } => return local - i64::from(*offset),
            Kind::Id { .. } => {}
        }
        let instant = |offset: tz::Offset| local - i64::from(offset.seconds());
        match self.ambiguous(local) {
            None => local,
            Some(AmbiguousOffset::Unambiguous { offset }) => instant(offset),
            // PHP moves a time in a gap forward by the gap's length.
            Some(AmbiguousOffset::Gap { before, .. }) => instant(before),
            Some(AmbiguousOffset::Fold { before, after }) => {
                let (early, late) = (instant(before), instant(after));
                if let Hint::Dst(dst) = hint {
                    if self.info(early).dst == dst {
                        return early;
                    }
                    if self.info(late).dst == dst {
                        return late;
                    }
                }
                if self.info(local).offset == after.seconds() {
                    late
                } else {
                    early
                }
            }
        }
    }
}

impl PartialEq for DateTimeZone {
    fn eq(&self, other: &Self) -> bool {
        self.timezone_type() == other.timezone_type() && self.get_name() == other.get_name()
    }
}

/// `+HH:MM` (`P`, type 1 names, with `:SS` when there are seconds) or
/// `+HHMM` (`O`).
pub(crate) fn offset_text(seconds: i32, colon: bool) -> String {
    let sign = if seconds < 0 { '-' } else { '+' };
    let abs = seconds.unsigned_abs();
    let (h, m) = (abs / 3600, abs / 60 % 60);
    if colon {
        format!("{sign}{h:02}:{m:02}")
    } else {
        format!("{sign}{h:02}{m:02}")
    }
}

/// An instant as `Y-m-d\TH:i:s+00:00`.
fn utc_text(ts: i64) -> String {
    let f = Fields::from_local(ts, 0);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00",
        f.year, f.month, f.day, f.hour, f.minute, f.second
    )
}

fn offset_name(seconds: i32) -> String {
    let s = seconds.unsigned_abs() % 60;
    if s == 0 {
        offset_text(seconds, true)
    } else {
        format!("{}:{s:02}", offset_text(seconds, true))
    }
}

/// `date_default_timezone_get()`: `UTC` unless set, PHP's own default
/// without `date.timezone` in php.ini. The default is php-value's
/// (`crate::value::datetime`, kept per thread), so both crates share one.
pub fn date_default_timezone_get() -> DateTimeZone {
    let name = datetime::date_default_timezone_get().name();
    if name == "UTC" {
        DateTimeZone::utc()
    } else {
        DateTimeZone::identifier(&name).unwrap_or_else(DateTimeZone::utc)
    }
}

/// `date_default_timezone_set()`: only identifiers are accepted, as in
/// PHP (which warns and returns false for anything else).
pub fn date_default_timezone_set(timezone_identifier: &str) -> bool {
    datetime::date_default_timezone_set(timezone_identifier)
}
