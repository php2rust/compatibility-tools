//! ICU's Gregorian calendar as `IntlDateFormatter::parse()` fills it: the
//! fields the pattern sets, each with the order it was set in (its stamp),
//! resolved, and checked where the calendar is not lenient, into an
//! instant.
//!
//! Ported from ICU 78's `i18n/calendar.cpp` and `i18n/gregocal.cpp`
//! (Unicode License V3, `LICENSE-ICU`). Upstream: none (ICU, which PHP's
//! ext/intl parses with)

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, TimeZone};

use crate::intl_format::date_pattern::ROC_ERA_START;
use crate::intl_format::week;

/// ICU's calendar fields (`UCalendarDateFields`).
pub mod field {
    pub const ERA: usize = 0;
    pub const YEAR: usize = 1;
    pub const MONTH: usize = 2;
    pub const WEEK_OF_YEAR: usize = 3;
    pub const WEEK_OF_MONTH: usize = 4;
    pub const DATE: usize = 5;
    pub const DAY_OF_YEAR: usize = 6;
    pub const DAY_OF_WEEK: usize = 7;
    pub const DAY_OF_WEEK_IN_MONTH: usize = 8;
    pub const AM_PM: usize = 9;
    pub const HOUR: usize = 10;
    pub const HOUR_OF_DAY: usize = 11;
    pub const MINUTE: usize = 12;
    pub const SECOND: usize = 13;
    pub const MILLISECOND: usize = 14;
    pub const ZONE_OFFSET: usize = 15;
    pub const DST_OFFSET: usize = 16;
    pub const YEAR_WOY: usize = 17;
    pub const DOW_LOCAL: usize = 18;
    pub const EXTENDED_YEAR: usize = 19;
    pub const COUNT: usize = 20;
}

use field::{
    AM_PM, COUNT, DATE, DAY_OF_WEEK, DAY_OF_WEEK_IN_MONTH, DAY_OF_YEAR, DOW_LOCAL, DST_OFFSET, ERA,
    EXTENDED_YEAR, HOUR, HOUR_OF_DAY, MILLISECOND, MINUTE, MONTH, SECOND, WEEK_OF_MONTH,
    WEEK_OF_YEAR, YEAR, YEAR_WOY, ZONE_OFFSET,
};

const UNSET: i32 = 0;
const INTERNALLY_SET: i32 = 1;
const MINIMUM_USER_STAMP: i32 = 2;

const ONE_HOUR: i64 = 3_600_000;
const ONE_DAY: i64 = 86_400_000;
/// The Julian day of 1970-01-01.
const EPOCH_JULIAN_DAY: i64 = 2_440_588;
/// The Julian day of January 1 of the year 1 (Gregorian).
const JAN_1_1_JULIAN_DAY: i64 = 1_721_426;
const NUM_DAYS: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
const LEAP_NUM_DAYS: [i64; 12] = [0, 31, 60, 91, 121, 152, 182, 213, 244, 274, 305, 335];
const MONTH_LENGTH: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
const LEAP_MONTH_LENGTH: [i64; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// A line of a resolution table whose first field it resolves to, not one
/// that must be set.
const REMAP: usize = 0x100;

type Table = &'static [&'static [&'static [usize]]];

/// ICU's `kDatePrecedence`.
const DATE_PRECEDENCE: Table = &[
    &[
        &[DATE],
        &[WEEK_OF_YEAR, DAY_OF_WEEK],
        &[WEEK_OF_MONTH, DAY_OF_WEEK],
        &[DAY_OF_WEEK_IN_MONTH, DAY_OF_WEEK],
        &[WEEK_OF_YEAR, DOW_LOCAL],
        &[WEEK_OF_MONTH, DOW_LOCAL],
        &[DAY_OF_WEEK_IN_MONTH, DOW_LOCAL],
        &[DAY_OF_YEAR],
        &[REMAP | DATE, YEAR],
        &[REMAP | WEEK_OF_YEAR, YEAR_WOY],
    ],
    &[
        &[WEEK_OF_YEAR],
        &[WEEK_OF_MONTH],
        &[DAY_OF_WEEK_IN_MONTH],
        &[REMAP | DAY_OF_WEEK_IN_MONTH, DAY_OF_WEEK],
        &[REMAP | DAY_OF_WEEK_IN_MONTH, DOW_LOCAL],
    ],
];

/// ICU's `kDOWPrecedence`.
const DOW_PRECEDENCE: Table = &[&[&[DAY_OF_WEEK], &[DOW_LOCAL]]];

/// ICU's `kYearPrecedence`.
const YEAR_PRECEDENCE: Table = &[&[&[YEAR], &[EXTENDED_YEAR], &[YEAR_WOY, WEEK_OF_YEAR]]];

/// Where the Julian calendar ends: ICU's `fCutoverJulianDay` (compared
/// with Julian days) and `fGregorianCutoverYear`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cutover {
    pub julian_day: i64,
    pub year: i64,
}

impl Cutover {
    /// 1582-10-15, ICU's default.
    pub const DEFAULT: Self = Self {
        julian_day: 2_299_161,
        year: 1582,
    };
    /// `setGregorianChange()` with a date before ICU's first day
    /// (`-PHP_FLOAT_MAX`): every date is Gregorian.
    pub const PROLEPTIC: Self = Self {
        julian_day: i32::MIN as i64,
        year: i64::MIN / 4,
    };
}

/// The zone a calendar computes local times in.
#[derive(Debug, Clone)]
pub enum Zone {
    /// A fixed offset, in milliseconds east of UTC.
    Offset(i64),
    Tz(TimeZone),
}

impl Zone {
    /// The offset (milliseconds) at an instant (milliseconds).
    pub fn offset_at(&self, millis: i64) -> i64 {
        match self {
            Self::Offset(o) => *o,
            Self::Tz(tz) => i64::from(tz.to_offset(clamped(in_range(millis))).seconds()) * 1000,
        }
    }

    /// ICU's `getOffsetFromLocal()` with the former offset for a skipped
    /// local time and the latter for a repeated one.
    pub fn offset_from_local(&self, wall: i64) -> i64 {
        match self {
            Self::Offset(o) => *o,
            Self::Tz(tz) => {
                let Some(dt) = civil(in_range(wall)) else {
                    // Past jiff's years: the offset at its first or last
                    // instant.
                    return self.offset_at(wall);
                };
                match tz.to_ambiguous_timestamp(dt).offset() {
                    AmbiguousOffset::Unambiguous { offset } => i64::from(offset.seconds()) * 1000,
                    AmbiguousOffset::Gap { before: offset, .. }
                    | AmbiguousOffset::Fold { after: offset, .. } => {
                        i64::from(offset.seconds()) * 1000
                    }
                }
            }
        }
    }
}

/// The 400-year Gregorian cycle, in milliseconds.
const CYCLE: i64 = 146_097 * ONE_DAY;

/// A time after jiff's last year moved back by whole 400-year cycles
/// (same dates, same weekdays) into its last cycle: past the zone data,
/// ICU applies the zone's final rule, which is the same every year.
pub const fn in_range(millis: i64) -> i64 {
    // 9600-01-01T00:00Z, the start of jiff's last whole cycle, plus a day
    // for the zone offsets.
    const LAST: i64 = 240_779_520_000_000;
    if millis < LAST + CYCLE - ONE_DAY {
        return millis;
    }
    let cycles = (millis - LAST).div_euclid(CYCLE);
    let shifted = millis - cycles * CYCLE;
    if shifted >= LAST + CYCLE - ONE_DAY {
        shifted - CYCLE
    } else {
        shifted
    }
}

pub fn clamped(millis: i64) -> Timestamp {
    let m = millis.clamp(
        Timestamp::MIN.as_millisecond(),
        Timestamp::MAX.as_millisecond(),
    );
    Timestamp::from_millisecond(m).unwrap_or(Timestamp::UNIX_EPOCH)
}

/// The civil date and time of local milliseconds, in jiff's years.
pub fn civil(wall: i64) -> Option<DateTime> {
    let (days, in_day) = (wall.div_euclid(ONE_DAY), wall.rem_euclid(ONE_DAY));
    let (y, m, d) = week::civil_from_days(days);
    DateTime::new(
        i16::try_from(y).ok()?,
        i8::try_from(m).ok()?,
        i8::try_from(d).ok()?,
        i8::try_from(in_day / ONE_HOUR).ok()?,
        i8::try_from(in_day / 60_000 % 60).ok()?,
        i8::try_from(in_day / 1000 % 60).ok()?,
        i32::try_from(in_day % 1000 * 1_000_000).ok()?,
    )
    .ok()
}

/// A Gregorian calendar being filled by a parse (ICU clears a copy of the
/// formatter's calendar first).
#[derive(Debug, Clone)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "ICU's fIsGregorian and fInvertGregorian"
)]
pub struct ParseCalendar {
    fields: [i64; COUNT],
    stamps: [i32; COUNT],
    next_stamp: i32,
    /// 1 (Sunday) ... 7 (Saturday).
    first_day: i64,
    min_days: i64,
    cutover: Cutover,
    pub zone: Zone,
    is_gregorian: bool,
    invert_gregorian: bool,
    /// ICU's `TaiwanCalendar` (the `roc` calendar): its own extended year.
    roc: bool,
    /// Fields out of range move the others (January 32 is February 1).
    lenient: bool,
}

/// Why the calendar has no time: a field is out of range (ICU's
/// `U_ILLEGAL_ARGUMENT_ERROR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Illegal;

impl ParseCalendar {
    pub const fn new(first_day: i64, min_days: i64, cutover: Cutover, zone: Zone) -> Self {
        Self {
            fields: [0; COUNT],
            stamps: [UNSET; COUNT],
            next_stamp: MINIMUM_USER_STAMP,
            first_day,
            min_days,
            cutover,
            zone,
            is_gregorian: true,
            invert_gregorian: false,
            roc: false,
            lenient: false,
        }
    }

    /// The calendar as ICU's `TaiwanCalendar` (`roc`).
    #[must_use]
    pub const fn with_roc(mut self, roc: bool) -> Self {
        self.roc = roc;
        self
    }

    /// `setLenient()`.
    #[must_use]
    pub const fn with_lenient(mut self, lenient: bool) -> Self {
        self.lenient = lenient;
        self
    }

    pub const fn set(&mut self, field: usize, value: i64) {
        self.fields[field] = value;
        self.stamps[field] = self.next_stamp;
        self.next_stamp += 1;
    }

    pub const fn is_set(&self, field: usize) -> bool {
        self.stamps[field] != UNSET
    }

    /// ICU's `internalGet()`: 0 for a field never set.
    pub const fn get(&self, field: usize) -> i64 {
        self.fields[field]
    }

    const fn get_or(&self, field: usize, default: i64) -> i64 {
        if self.stamps[field] > UNSET {
            self.fields[field]
        } else {
            default
        }
    }

    const fn internal_set(&mut self, field: usize, value: i64) {
        self.fields[field] = value;
        self.stamps[field] = INTERNALLY_SET;
    }

    const fn newer_field(&self, default: usize, alternate: usize) -> usize {
        if self.stamps[alternate] > self.stamps[default] {
            alternate
        } else {
            default
        }
    }

    fn resolve_fields(&self, table: Table) -> Option<usize> {
        let mut best: Option<usize> = None;
        for group in table {
            if best.is_some() {
                break;
            }
            let mut best_stamp = UNSET;
            'lines: for line in *group {
                let mut line_stamp = UNSET;
                let from = usize::from(line[0] >= REMAP);
                for &f in &line[from..] {
                    let s = self.stamps[f];
                    if s == UNSET {
                        continue 'lines;
                    }
                    line_stamp = line_stamp.max(s);
                }
                if line_stamp > best_stamp {
                    let temp = line[0];
                    if temp >= REMAP {
                        let temp = temp & (REMAP - 1);
                        if temp != DATE || self.stamps[WEEK_OF_MONTH] < self.stamps[temp] {
                            best = Some(temp);
                        }
                        if best == Some(temp) {
                            best_stamp = line_stamp;
                        }
                    } else {
                        best = Some(temp);
                        best_stamp = line_stamp;
                    }
                }
            }
        }
        best
    }

    /// The smallest and largest value of a field (ICU's minimum and
    /// maximum limits).
    const fn limits(&self, field: usize) -> (i64, i64) {
        match field {
            ERA | AM_PM => (0, 1),
            YEAR => (1, 144_683),
            MONTH | HOUR => (0, 11),
            WEEK_OF_YEAR => (1, 53),
            WEEK_OF_MONTH => (
                if self.min_days == 1 { 1 } else { 0 },
                (31 + 6 + (7 - self.min_days)) / 7,
            ),
            DATE => (1, 31),
            DAY_OF_YEAR => (1, 366),
            DAY_OF_WEEK | DOW_LOCAL => (1, 7),
            DAY_OF_WEEK_IN_MONTH => (-1, 5),
            HOUR_OF_DAY => (0, 23),
            MINUTE | SECOND => (0, 59),
            MILLISECOND => (0, 999),
            ZONE_OFFSET => (-24 * ONE_HOUR, 30 * ONE_HOUR),
            DST_OFFSET => (-ONE_HOUR, 2 * ONE_HOUR),
            _ => (-140_742, 144_683),
        }
    }

    /// `getMaximum()` and `getMinimum()`, which parse checks numbers with.
    pub const fn maximum(&self, field: usize) -> i64 {
        self.limits(field).1
    }

    pub const fn minimum(&self, field: usize) -> i64 {
        self.limits(field).0
    }

    const fn is_leap_year(&self, year: i64) -> bool {
        if year >= self.cutover.year {
            year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
        } else {
            year.trailing_zeros() >= 2
        }
    }

    fn month_length(&self, mut year: i64, mut month: i64) -> i64 {
        if !(0..=11).contains(&month) {
            year += month.div_euclid(12);
            month = month.rem_euclid(12);
        }
        let i = usize::try_from(month).unwrap_or(0);
        if self.is_leap_year(year) {
            LEAP_MONTH_LENGTH[i]
        } else {
            MONTH_LENGTH[i]
        }
    }

    fn validate_fields(&mut self) -> Result<(), Illegal> {
        for f in 0..COUNT {
            if self.stamps[f] < MINIMUM_USER_STAMP {
                continue;
            }
            let value = self.fields[f];
            let (min, max) = match f {
                DATE => {
                    let y = self.extended_year()?;
                    (1, self.month_length(y, self.get(MONTH)))
                }
                DAY_OF_YEAR => {
                    let y = self.extended_year()?;
                    (1, if self.is_leap_year(y) { 366 } else { 365 })
                }
                DAY_OF_WEEK_IN_MONTH => {
                    if value == 0 {
                        return Err(Illegal);
                    }
                    self.limits(f)
                }
                _ => self.limits(f),
            };
            if value < min || value > max {
                return Err(Illegal);
            }
        }
        Ok(())
    }

    /// `GregorianCalendar::handleGetExtendedYear()`.
    fn extended_year(&mut self) -> Result<i64, Illegal> {
        if self.roc {
            return self.roc_extended_year();
        }
        let field = self.newer_field(self.newer_field(EXTENDED_YEAR, YEAR), YEAR_WOY);
        match field {
            EXTENDED_YEAR => Ok(self.get_or(EXTENDED_YEAR, 1970)),
            YEAR => match self.get_or(ERA, 1) {
                0 => Ok(1 - self.get_or(YEAR, 1)),
                1 => Ok(self.get_or(YEAR, 1970)),
                _ => Err(Illegal),
            },
            _ => {
                let mut year_woy = self.get(YEAR_WOY);
                if self.get_or(ERA, 1) == 0 {
                    year_woy = 1 - year_woy;
                }
                Ok(self.extended_year_from_week_fields(year_woy, self.get(WEEK_OF_YEAR)))
            }
        }
    }

    /// `TaiwanCalendar::handleGetExtendedYear()`.
    const fn roc_extended_year(&self) -> Result<i64, Illegal> {
        const START: i64 = ROC_ERA_START;
        if self.newer_field(EXTENDED_YEAR, YEAR) == EXTENDED_YEAR
            && self.newer_field(EXTENDED_YEAR, ERA) == EXTENDED_YEAR
        {
            return Ok(self.get_or(EXTENDED_YEAR, 1970));
        }
        match self.get_or(ERA, 1) {
            1 => Ok(self.get_or(YEAR, 1) + START),
            0 => Ok(1 - self.get_or(YEAR, 1) + START),
            _ => Err(Illegal),
        }
    }

    /// `Calendar::handleGetExtendedYearFromWeekFields()`.
    fn extended_year_from_week_fields(&mut self, year_woy: i64, woy: i64) -> i64 {
        let best = self.resolve_fields(DATE_PRECEDENCE);
        let dow_local = self.local_dow();
        let jan1_start = self.month_start(year_woy, 0);
        let next_jan1_start = self.month_start(year_woy + 1, 0);
        let mut first = day_of_week(jan1_start + 1) - self.first_day;
        if first < 0 {
            first += 7;
        }
        let jan1_in_prev_year = 7 - first < self.min_days;
        match best {
            Some(WEEK_OF_YEAR) => {
                if woy == 1 {
                    if jan1_in_prev_year || dow_local >= first {
                        year_woy
                    } else {
                        year_woy - 1
                    }
                } else if woy >= 52 {
                    let mut jd = jan1_start + (7 - first) + (woy - 1) * 7 + dow_local;
                    if !jan1_in_prev_year {
                        jd -= 7;
                    }
                    if jd + 1 >= next_jan1_start {
                        year_woy + 1
                    } else {
                        year_woy
                    }
                } else {
                    year_woy
                }
            }
            Some(DATE) => {
                let m = self.get(MONTH);
                if m == 0 && woy >= 52 {
                    year_woy + 1
                } else if woy == 1 && m != 0 {
                    year_woy - 1
                } else {
                    year_woy
                }
            }
            _ => year_woy,
        }
    }

    /// `Calendar::getLocalDOW()`: 0 ... 6 from the week's first day.
    fn local_dow(&self) -> i64 {
        let dow = match self.resolve_fields(DOW_PRECEDENCE) {
            Some(DAY_OF_WEEK) => self.get(DAY_OF_WEEK) - self.first_day,
            Some(DOW_LOCAL) => self.get(DOW_LOCAL) - 1,
            _ => 0,
        };
        dow.rem_euclid(7)
    }

    /// `GregorianCalendar::handleComputeMonthStart()`: the Julian day
    /// before the first day of a month.
    fn month_start(&mut self, mut eyear: i64, mut month: i64) -> i64 {
        if !(0..=11).contains(&month) {
            eyear += month.div_euclid(12);
            month = month.rem_euclid(12);
        }
        let mut is_leap = eyear % 4 == 0;
        let y = eyear - 1;
        let mut julian_day = 365 * y + y.div_euclid(4) + JAN_1_1_JULIAN_DAY - 3;
        self.is_gregorian = eyear >= self.cutover.year;
        if self.invert_gregorian {
            self.is_gregorian = !self.is_gregorian;
        }
        if self.is_gregorian {
            is_leap = is_leap && (eyear % 100 != 0 || eyear % 400 == 0);
            julian_day += gregorian_shift(eyear);
        }
        if month != 0 {
            let i = usize::try_from(month).unwrap_or(0);
            julian_day += if is_leap {
                LEAP_NUM_DAYS[i]
            } else {
                NUM_DAYS[i]
            };
        }
        julian_day
    }

    /// `GregorianCalendar::handleComputeJulianDay()`.
    fn gregorian_julian_day(&mut self, best: usize) -> Result<i64, Illegal> {
        self.invert_gregorian = false;
        let mut jd = self.julian_day(best)?;
        let cutover_year = self.get(EXTENDED_YEAR) == self.cutover.year;
        if best == WEEK_OF_YEAR && cutover_year && jd >= self.cutover.julian_day {
            self.invert_gregorian = true;
            return self.julian_day(best);
        }
        if self.is_gregorian != (jd >= self.cutover.julian_day) {
            self.invert_gregorian = true;
            jd = self.julian_day(best)?;
        }
        if self.is_gregorian && self.get(EXTENDED_YEAR) == self.cutover.year {
            if best == DAY_OF_YEAR {
                jd -= gregorian_shift(self.get(EXTENDED_YEAR));
            } else if best == WEEK_OF_MONTH {
                jd += 14;
            }
        }
        Ok(jd)
    }

    /// `Calendar::handleComputeJulianDay()`.
    fn julian_day(&mut self, best: usize) -> Result<i64, Illegal> {
        let use_month = matches!(best, DATE | WEEK_OF_MONTH | DAY_OF_WEEK_IN_MONTH);
        let year = if best == WEEK_OF_YEAR && self.newer_field(YEAR_WOY, YEAR) == YEAR_WOY {
            self.get(YEAR_WOY)
        } else {
            self.extended_year()?
        };
        self.internal_set(EXTENDED_YEAR, year);
        if year > i64::from(i32::MAX / 400) {
            return Err(Illegal);
        }
        let month = if self.is_set(MONTH) {
            self.get(MONTH)
        } else {
            0
        };
        // ICU keeps this sum in 32 bits.
        let mut julian_day = wrapped(self.month_start(year, if use_month { month } else { 0 }));
        if best == DATE {
            let day = if self.is_set(DATE) {
                self.get_or(DATE, 1)
            } else {
                1
            };
            return int32(day + julian_day);
        }
        if best == DAY_OF_YEAR {
            return int32(self.get(DAY_OF_YEAR) + julian_day);
        }
        let first_day = self.first_day;
        let mut first = day_of_week(julian_day + 1) - first_day;
        if first < 0 {
            first += 7;
        }
        if self.resolve_fields(DOW_PRECEDENCE) == Some(DOW_LOCAL) {
            int32(self.get(DOW_LOCAL) - 1)?;
        }
        let dow_local = self.local_dow();
        let mut date = 1 - first + dow_local;
        if best == DAY_OF_WEEK_IN_MONTH {
            if date < 1 {
                date += 7;
            }
            let dim = self.get_or(DAY_OF_WEEK_IN_MONTH, 1);
            if dim >= 0 {
                date += 7 * (dim - 1);
            } else {
                let m = self.get_or(MONTH, 0);
                let month_length = self.month_length(year, m);
                date += ((month_length - date) / 7 + dim + 1) * 7;
            }
        } else {
            if best == WEEK_OF_YEAR
                && (!self.is_set(YEAR_WOY)
                    || (self.resolve_fields(YEAR_PRECEDENCE) != Some(YEAR_WOY)
                        && self.stamps[YEAR_WOY] != INTERNALLY_SET))
            {
                let woy = self.get(best);
                let next_julian_day = wrapped(self.month_start(year + 1, 0));
                let mut next_first = day_of_week(next_julian_day + 1) - first_day;
                if next_first < 0 {
                    next_first += 7;
                }
                if woy == 1 {
                    if next_first > 0 && 7 - next_first >= self.min_days {
                        julian_day = next_julian_day;
                        first = day_of_week(julian_day + 1) - first_day;
                        if first < 0 {
                            first += 7;
                        }
                        date = 1 - first + dow_local;
                    }
                } else if woy >= 52 {
                    let mut test_date = date;
                    if 7 - first < self.min_days {
                        test_date += 7;
                    }
                    test_date += (woy - 1) * 7;
                    if julian_day + test_date > next_julian_day {
                        julian_day = wrapped(self.month_start(year - 1, 0));
                        first = day_of_week(julian_day + 1) - first_day;
                        if first < 0 {
                            first += 7;
                        }
                        date = 1 - first + dow_local;
                    }
                }
            }
            if 7 - first < self.min_days {
                date += 7;
            }
            date = int32(date + int32(7 * (self.get(best) - 1))?)?;
        }
        int32(julian_day + int32(date)?)
    }

    /// `Calendar::computeMillisInDay()`.
    fn millis_in_day(&self) -> i64 {
        let hour_of_day_stamp = self.stamps[HOUR_OF_DAY];
        let hour_stamp = self.stamps[HOUR].max(self.stamps[AM_PM]);
        let best = hour_stamp.max(hour_of_day_stamp);
        let mut millis = 0;
        if best != UNSET {
            if best == hour_of_day_stamp {
                millis += self.get(HOUR_OF_DAY);
            } else {
                millis += self.get(HOUR);
                millis += if self.get(AM_PM) % 2 == 0 { 0 } else { 12 };
            }
        }
        millis *= 60;
        millis += self.get(MINUTE);
        millis *= 60;
        millis += self.get(SECOND);
        millis *= 1000;
        millis + self.get(MILLISECOND)
    }

    /// The local milliseconds of the fields, ignoring the zone (ICU's
    /// `getTime()` with zero zone and daylight offsets).
    pub fn local_millis(&self) -> Result<i64, Illegal> {
        let mut copy = self.clone();
        copy.set(ZONE_OFFSET, 0);
        copy.set(DST_OFFSET, 0);
        copy.time()
    }

    /// `Calendar::getTime()`: the milliseconds since the epoch.
    pub fn time(&mut self) -> Result<i64, Illegal> {
        if !self.lenient {
            self.validate_fields()?;
        }
        let best = self.resolve_fields(DATE_PRECEDENCE).unwrap_or(DATE);
        let julian_day = self.gregorian_julian_day(best)?;
        let millis = (julian_day - EPOCH_JULIAN_DAY) * ONE_DAY;
        let millis_in_day = self.millis_in_day();
        let wall = float_sum(millis, millis_in_day);
        if self.stamps[ZONE_OFFSET] >= MINIMUM_USER_STAMP
            || self.stamps[DST_OFFSET] >= MINIMUM_USER_STAMP
        {
            let standard = float_sum(wall, -self.get(ZONE_OFFSET));
            return Ok(float_sum(standard, -self.get(DST_OFFSET)));
        }
        let zone_offset = self.zone.offset_from_local(wall);
        let time = float_sum(wall, -zone_offset);
        if !self.lenient && self.zone.offset_at(time) != zone_offset {
            // A local time the zone skips.
            return Err(Illegal);
        }
        Ok(time)
    }
}

/// A sum ICU checks for an overflow of its 32 bits.
fn int32(value: i64) -> Result<i64, Illegal> {
    i32::try_from(value).map(i64::from).map_err(|_| Illegal)
}

/// A sum of ICU's times, which are floats.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "as ICU's float"
)]
const fn float_sum(a: i64, b: i64) -> i64 {
    (a as f64 + b as f64) as i64
}

/// A sum ICU cuts to 32 bits.
#[expect(clippy::cast_possible_truncation, reason = "as ICU's cast")]
fn wrapped(value: i64) -> i64 {
    i64::from(value as i32)
}

/// `Calendar::julianDayToDayOfWeek()`: 1 (Sunday) ... 7.
const fn day_of_week(julian: i64) -> i64 {
    (julian + 1).rem_euclid(7) + 1
}

/// `Grego::gregorianShift()`.
const fn gregorian_shift(eyear: i64) -> i64 {
    let y = eyear - 1;
    y.div_euclid(400) - y.div_euclid(100) + 2
}
