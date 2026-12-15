//! ICU's week numbering (`w`, `W`, `Y`): weeks start on the region's first
//! day (ICU4X's week data) and the first week of a year or month needs the
//! region's minimum number of days (CLDR's `minDays`).
//!
//! Upstream: none (PHP's ext/intl)

/// The regions whose first week needs four days (CLDR 48
/// supplementalData.xml, `<minDays count="4">`); every other region's
/// needs one.
const MIN_DAYS_4: &[&str] = &[
    "AD", "AN", "AT", "AX", "BE", "BG", "CH", "CZ", "DE", "DK", "EE", "ES", "FI", "FJ", "FO", "FR",
    "GB", "GF", "GG", "GI", "GP", "GR", "HU", "IE", "IM", "IS", "IT", "JE", "LI", "LT", "LU", "MC",
    "MQ", "NL", "NO", "PL", "PT", "RE", "RU", "SE", "SJ", "SK", "SM", "VA",
];

/// A region's week rules.
#[derive(Debug, Clone, Copy)]
pub struct WeekRules {
    /// The first day of the week, 0 for Monday ... 6 for Sunday.
    first: i64,
    /// The days the first week must have.
    min_days: i64,
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
pub const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The proleptic Gregorian date of a day since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// 0 for Monday ... 6 for Sunday.
pub const fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

const fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

const fn year_length(year: i64) -> i64 {
    if is_leap(year) { 366 } else { 365 }
}

impl WeekRules {
    /// The days a region's first week needs (CLDR's `minDays`).
    pub(crate) fn min_days_of(region: Option<&str>) -> i32 {
        if region.is_some_and(|r| MIN_DAYS_4.contains(&r)) {
            4
        } else {
            1
        }
    }

    /// The rules of a first day as ICU numbers it (1 for Sunday ... 7
    /// for Saturday) and a minimum of days.
    pub(crate) fn from_icu(first_day: i32, min_days: i32) -> Self {
        Self {
            first: (i64::from(first_day) + 5).rem_euclid(7),
            min_days: i64::from(min_days),
        }
    }

    /// A day's place in its week, 0 for the first day.
    pub(crate) const fn position(self, days: i64) -> i64 {
        (weekday(days) - self.first).rem_euclid(7)
    }

    /// The week a period's day `n` (1-based) falls in, the period starting
    /// on day `start`: week 1 is the first week with `min_days` days of
    /// the period; days before it are in week 0.
    const fn week_in(self, start: i64, n: i64) -> i64 {
        let first_position = self.position(start);
        let mut week = (n - 1 + first_position) / 7;
        if 7 - first_position >= self.min_days {
            week += 1;
        }
        week
    }

    /// The week of the year (`w`) and its year (`Y`).
    pub(crate) const fn week_of_year(self, year: i64, month: i64, day: i64) -> (i64, i64) {
        let days = days_from_civil(year, month, day);
        let jan1 = days_from_civil(year, 1, 1);
        let doy = days - jan1 + 1;
        let week = self.week_in(jan1, doy);
        if week == 0 {
            let prev = days_from_civil(year - 1, 1, 1);
            return (self.week_in(prev, doy + year_length(year - 1)), year - 1);
        }
        let next = days_from_civil(year + 1, 1, 1);
        // The week holding next year's first day is its week 1 if enough of
        // it lies in next year.
        let next_position = self.position(next);
        if next_position != 0 && 7 - next_position >= self.min_days && days >= next - next_position
        {
            return (1, year + 1);
        }
        (week, year)
    }

    /// The week of the month (`W`), 0 before the first full week.
    pub(crate) const fn week_of_month(self, year: i64, month: i64, day: i64) -> i64 {
        self.week_in(days_from_civil(year, month, 1), day)
    }
}
