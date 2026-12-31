//! `DateTimeImmutable::add()`, `sub()` and `diff()` with a `DateInterval`.
//!
//! Written from what PHP 8.4.27 answered in the oracle
//! (`oracle/recorders/php_date_intervals.php`, `tests/data/intervals.json`):
//!
//! - `add()`/`sub()`: the years, months and days of the interval move the
//!   wall-clock date (out-of-range days roll over, as `setDate()` does,
//!   and the DST flag of the start date picks an occurrence in a fold),
//!   then the hours, minutes, seconds and microseconds are added to the
//!   instant as elapsed time. `invert` and `sub()` each flip the sign.
//! - `diff()`: between two dates whose zones have fixed offsets (the
//!   target read in this date's offset when the two differ; a target in
//!   an identifier zone is first read at the offset it has then), the
//!   fields of the later local time minus those of the earlier one, with
//!   borrows; a negative day count borrows the length of the month before
//!   the later date's month (then of the month before that), or, for an
//!   inverted interval, of the earlier date's month (then of the next).
//!   `days` is the number of whole days between the two instants.
//!
//! Refused ([`DateError::Unsupported`]): `diff()` from a date in an
//! identifier zone other than `UTC` (PHP corrects the fields for DST in
//! ways not recorded), `diff()` across two offsets when the target falls
//! in another month in this date's offset (PHP's fields there are
//! irregular, such as a year of -1), and an `add()`/`sub()`
//! with microseconds that ends in a repeated (fold) hour, where PHP places
//! the local time again.
//!
//! Upstream: none

use super::civil::{Fields, days_in_month};
use super::datetime::DateTimeImmutable;
use super::error::DateError;
use super::methods::call_interval;
use super::zone::{DateTimeZone, Hint};
use crate::value::date_interval::DateInterval;
use crate::value::deep_clone::{DeepCloner, NotInstantiable};
use crate::value::value::{Object, new_object};
use crate::value::{Key, PhpArray, PhpObject, PhpString, Thrown, Value};

/// What `diff()` returns: the interval and its `days` property. As a PHP
/// object it is a `DateInterval` whose `days` is that number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateDiff {
    /// `y`, `m`, `d`, `h`, `i`, `s`, `f` and `invert`.
    pub interval: DateInterval,
    /// `days`: whole days between the two instants.
    pub days: i64,
}

impl PhpObject for DateDiff {
    fn deep_clone(&self, _: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(*self))
    }

    fn class(&self) -> &str {
        DateInterval::CLASS
    }

    fn methods(&self) -> Vec<String> {
        self.interval.methods()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        call_interval(&self.interval, Some(self.days), name, arguments)
    }

    /// The properties of the interval, `days` being the number of days.
    fn properties(&self) -> PhpArray {
        let mut properties = self.interval.properties();
        properties.insert("days", Value::Int(self.days));
        properties
    }

    fn property(&self, name: &[u8]) -> Option<Value> {
        self.properties()
            .get(&Key::from(PhpString::from(name.to_vec())))
            .cloned()
    }
}

const US_PER_SECOND: i64 = 1_000_000;

fn out_of_range() -> DateError {
    DateError::Unsupported("date out of the supported range".to_owned())
}

impl DateTimeImmutable {
    /// `add($interval)`.
    pub fn add(&self, interval: &DateInterval) -> Result<Self, DateError> {
        self.shift(interval, 1)
    }

    /// `sub($interval)`.
    pub fn sub(&self, interval: &DateInterval) -> Result<Self, DateError> {
        self.shift(interval, -1)
    }

    fn shift(&self, interval: &DateInterval, sign: i64) -> Result<Self, DateError> {
        let bias = if interval.invert { -sign } else { sign };
        let scaled = |v: i64| v.checked_mul(bias).ok_or_else(out_of_range);
        let moved = if interval.y != 0 || interval.m != 0 || interval.d != 0 {
            let info = self.zone_info();
            let mut f = Fields::from_local(self.local_seconds(&info), self.get_microsecond());
            f.year = f
                .year
                .checked_add(scaled(interval.y)?)
                .ok_or_else(out_of_range)?;
            f.month = f
                .month
                .checked_add(scaled(interval.m)?)
                .ok_or_else(out_of_range)?;
            f.day = f
                .day
                .checked_add(scaled(interval.d)?)
                .ok_or_else(out_of_range)?;
            Self::from_fields(f, self.zone().clone(), Hint::Dst(info.dst))
                .ok_or_else(out_of_range)?
        } else {
            self.clone()
        };
        let seconds = interval
            .h
            .checked_mul(3600)
            .and_then(|h| interval.i.checked_mul(60)?.checked_add(h))
            .and_then(|hi| hi.checked_add(interval.s))
            .ok_or_else(out_of_range)?;
        let total_us = i128::from(moved.get_timestamp()) * i128::from(US_PER_SECOND)
            + i128::from(moved.get_microsecond())
            + i128::from(bias)
                * (i128::from(seconds) * i128::from(US_PER_SECOND)
                    + i128::from(interval.microsecond));
        let sse = i64::try_from(total_us.div_euclid(i128::from(US_PER_SECOND)))
            .map_err(|_| out_of_range())?;
        let us = u32::try_from(total_us.rem_euclid(i128::from(US_PER_SECOND)))
            .map_err(|_| out_of_range())?;
        let result = Self::from_parts(sse, us, self.zone().clone());
        if interval.microsecond != 0 {
            let info = result.zone_info();
            if result.zone().in_fold(result.local_seconds(&info)) {
                return Err(DateError::Unsupported(
                    "add()/sub() with microseconds ending in a repeated hour".to_owned(),
                ));
            }
        }
        Ok(result)
    }

    /// `diff($targetObject)`: from this date to `target`; `invert` is set
    /// when `target` is earlier.
    pub fn diff(&self, target: &Self) -> Result<DateDiff, DateError> {
        // From a date of a fixed offset, a target in an identifier zone is
        // read at the offset it has at its instant.
        let target =
            &if self.zone().fixed_offset().is_some() && target.zone().fixed_offset().is_none() {
                target.set_timezone(&DateTimeZone::offset(target.zone_info().offset))
            } else {
                target.clone()
            };
        let (Some(own), Some(other)) = (self.zone().fixed_offset(), target.zone().fixed_offset())
        else {
            return Err(DateError::Unsupported(
                "diff() with a date of an identifier zone".to_owned(),
            ));
        };
        // Across two offsets, the target is read in this date's offset.
        let target = if own == other {
            target.clone()
        } else {
            let moved = target.set_timezone(self.zone());
            if moved.format("Y-m") != target.format("Y-m") {
                return Err(DateError::Unsupported(
                    "diff() across offsets that put the target in another month".to_owned(),
                ));
            }
            moved
        };
        let invert = target < *self;
        let (early, late) = if invert {
            (&target, self)
        } else {
            (self, &target)
        };
        let (from, to) = (early.fields(), late.fields());

        let mut micros = to.microsecond - from.microsecond;
        let mut seconds = to.second - from.second;
        let mut minutes = to.minute - from.minute;
        let mut hours = to.hour - from.hour;
        let mut days = to.day - from.day;
        let mut months = to.month - from.month;
        let mut years = to.year - from.year;
        if micros < 0 {
            micros += US_PER_SECOND;
            seconds -= 1;
        }
        if seconds < 0 {
            seconds += 60;
            minutes -= 1;
        }
        if minutes < 0 {
            minutes += 60;
            hours -= 1;
        }
        if hours < 0 {
            hours += 24;
            days -= 1;
        }
        // The month whose length a negative day count borrows.
        let (mut year, mut month) = if invert {
            (from.year, from.month)
        } else if to.month == 1 {
            (to.year - 1, 12)
        } else {
            (to.year, to.month - 1)
        };
        while days < 0 {
            days += days_in_month(year, month);
            months -= 1;
            if invert {
                (year, month) = if month == 12 {
                    (year + 1, 1)
                } else {
                    (year, month + 1)
                };
            } else {
                (year, month) = if month == 1 {
                    (year - 1, 12)
                } else {
                    (year, month - 1)
                };
            }
        }
        if months < 0 {
            months += 12;
            years -= 1;
        }

        let elapsed = (i128::from(late.get_timestamp()) - i128::from(early.get_timestamp()))
            * i128::from(US_PER_SECOND)
            + i128::from(late.get_microsecond())
            - i128::from(early.get_microsecond());
        let whole_days = i64::try_from(elapsed / (86_400 * i128::from(US_PER_SECOND)))
            .map_err(|_| out_of_range())?;
        Ok(DateDiff {
            interval: DateInterval {
                y: years,
                m: months,
                d: days,
                h: hours,
                i: minutes,
                s: seconds,
                microsecond: micros,
                invert,
            },
            days: whole_days,
        })
    }
}
