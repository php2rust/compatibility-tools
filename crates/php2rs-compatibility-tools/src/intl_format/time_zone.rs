//! What `IntlTimeZone` tells of its rules: `getDisplayName()`,
//! `getRawOffset()`, `getDSTSavings()` and `useDaylightTime()`, and
//! `IntlCalendar::inDaylightTime()`, from the IANA database (as php-date
//! reads it) and the date formatter's zone names.
//!
//! Upstream: none (PHP's ext/intl)

use jiff::Timestamp;
use jiff::civil::{Time, date};
use jiff::tz::{Offset, TimeZone as JiffZone};

use crate::intl::IntlTimeZone;
use crate::intl_format::{Error, IntlDateFormatter, date_formatter};

/// The rules of an `IntlTimeZone`.
#[derive(Debug, Clone)]
pub struct TimeZoneRules {
    id: String,
    tz: JiffZone,
    /// A custom `GMT+hh:mm` zone (ICU's `SimpleTimeZone`), not one of
    /// ICU's IDs.
    custom: bool,
}

/// The zone of an ID, as the date formatter reads it.
fn rules_of(id: &str) -> Result<JiffZone, Error> {
    date_formatter::zone(id)
        .map(|zone| zone.tz)
        .map_err(|_| Error::Unsupported(format!("the rules of the time zone \"{id}\"")))
}

/// Milliseconds of a jiff offset.
const fn millis(offset: Offset) -> i32 {
    offset.seconds() * 1000
}

/// Whether a zone observes daylight saving time at an instant, as ICU
/// sees it: ICU reads the IANA data of the "rearguard" form, whose daylight
/// saving time always adds to the standard time. jiff reads the main form,
/// where a few zones (Europe/Dublin, Africa/Casablanca) have a negative
/// one; there the period with the greater offset is the daylight saving
/// time. So an instant is in daylight saving time when its offset is
/// greater than the offset of the period before it (or after it, for the
/// first) whose daylight saving flag is the other one.
fn is_dst(tz: &JiffZone, at: Timestamp) -> bool {
    let info = tz.to_offset_info(at);
    let flag = info.dst().is_dst();
    let other = tz
        .preceding(at)
        .find(|t| t.dst().is_dst() != flag)
        .or_else(|| tz.following(at).find(|t| t.dst().is_dst() != flag));
    other.map_or(flag, |t| info.offset() > t.offset())
}

/// `IntlCalendar::inDaylightTime()`: whether a zone observes daylight
/// saving time at an instant (milliseconds since the epoch). As ICU's
/// Gregorian calendar, `false` for a zone that does not observe it in the
/// current year (`useDaylightTime()`), whatever it did then.
///
/// # Errors
///
/// `Error::Unsupported` for a zone the IANA database does not know.
pub fn in_daylight_time(id: &str, time: i64) -> Result<bool, Error> {
    let tz = rules_of(id)?;
    let at = Timestamp::from_millisecond(time)
        .map_err(|_| Error::Unsupported(format!("the instant {time}")))?;
    Ok(uses_dst_this_year(&tz) && is_dst(&tz, at))
}

/// Whether a zone observes daylight saving time in the current year
/// (UTC).
fn uses_dst_this_year(tz: &JiffZone) -> bool {
    let now = Timestamp::now();
    let year = JiffZone::UTC.to_datetime(now).year();
    let midnight = Time::midnight();
    let (Ok(start), Ok(limit)) = (
        JiffZone::UTC.to_timestamp(date(year, 1, 1).to_datetime(midnight)),
        JiffZone::UTC.to_timestamp(date(year + 1, 1, 1).to_datetime(midnight)),
    ) else {
        return false;
    };
    is_dst(tz, start)
        || tz
            .following(start)
            .map(|t| t.timestamp())
            .take_while(|&at| at < limit)
            .any(|at| is_dst(tz, at))
}

/// The zones whose standard name ICU does not write (it writes the GMT
/// format: their metazone ended in 2018) but ICU4X does.
const GMT_NAMED: &[&str] = &["Africa/Casablanca", "Africa/El_Aaiun"];

impl TimeZoneRules {
    /// The rules of a zone.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a zone the IANA database does not know
    /// (`Etc/Unknown`).
    pub fn of(zone: &IntlTimeZone) -> Result<Self, Error> {
        let id = zone.get_id().to_owned();
        let tz = rules_of(&id)?;
        let custom = !IntlTimeZone::create_enumeration().any(|known| known == id);
        Ok(Self { id, tz, custom })
    }

    /// The last instant up to now in standard time (now itself, or the
    /// start of the standard time before the daylight saving time now).
    fn standard_instant(&self) -> Timestamp {
        let now = Timestamp::now();
        if !is_dst(&self.tz, now) {
            return now;
        }
        self.tz
            .preceding(now)
            .map(|t| t.timestamp())
            .find(|&at| !is_dst(&self.tz, at))
            .unwrap_or(now)
    }

    /// `getRawOffset()`: the standard offset now, in milliseconds.
    #[must_use]
    pub fn get_raw_offset(&self) -> i32 {
        millis(self.tz.to_offset_info(self.standard_instant()).offset())
    }

    /// `useDaylightTime()`: whether the zone observes daylight saving
    /// time in the current year (UTC).
    #[must_use]
    pub fn use_daylight_time(&self) -> bool {
        uses_dst_this_year(&self.tz)
    }

    /// `getDSTSavings()`: what the daylight saving time adds to the
    /// standard offset, in milliseconds (the next or last daylight saving
    /// time's); 0 for one of ICU's zones that does not observe it, and an
    /// hour for a custom `GMT+hh:mm` zone (ICU's `SimpleTimeZone` default).
    #[must_use]
    pub fn get_dst_savings(&self) -> i32 {
        if self.custom {
            return 3_600_000;
        }
        if !self.use_daylight_time() {
            return 0;
        }
        let now = Timestamp::now();
        let dst = self
            .tz
            .following(now)
            .map(|t| t.timestamp())
            .find(|&at| is_dst(&self.tz, at))
            .or_else(|| {
                self.tz
                    .preceding(now)
                    .map(|t| t.timestamp())
                    .find(|&at| is_dst(&self.tz, at))
            });
        dst.map_or(3_600_000, |at| {
            millis(self.tz.to_offset_info(at).offset()) - self.get_raw_offset()
        })
    }

    /// `getDisplayName(false, IntlTimeZone::DISPLAY_LONG, $locale)`: the
    /// long name of the standard time (`zzzz`), as the date formatter
    /// writes it. `None` (or `""`) for the locale is
    /// `Locale::getDefault()`.
    ///
    /// # Errors
    ///
    /// The date formatter's errors; `Error::Unsupported` for
    /// `Africa/Casablanca` and `Africa/El_Aaiun`, whose name ICU writes in the
    /// GMT format.
    pub fn get_display_name(&self, locale: Option<&str>) -> Result<String, Error> {
        if GMT_NAMED.contains(&self.id.as_str()) {
            return Err(Error::Unsupported(format!(
                "IntlTimeZone::getDisplayName() of {}",
                self.id
            )));
        }
        let formatter = IntlDateFormatter::new(
            locale,
            IntlDateFormatter::NONE,
            IntlDateFormatter::NONE,
            Some(&self.id),
            None,
            Some("zzzz"),
        )?;
        #[expect(
            clippy::cast_precision_loss,
            reason = "seconds since the epoch are far below 2^52"
        )]
        let seconds = self.standard_instant().as_second() as f64;
        formatter.format_timestamp(seconds)
    }
}
