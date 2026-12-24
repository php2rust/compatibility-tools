//! `IntlCalendar`: `IntlCalendar::createInstance($timezone, $locale)`, its
//! type, its valid locale and its week settings, as `IntlDateFormatter`
//! takes one (`new IntlDateFormatter(..., $calendar)`, `setCalendar()`,
//! `getCalendarObject()`).
//!
//! Upstream: none (PHP's ext/intl)

use icu_calendar::AnyCalendarKind;
use icu_calendar::preferences::CalendarPreferences;
use icu_calendar::types::Weekday;
use icu_calendar::week::WeekInformation;
use icu_locale::LocaleExpander;
use icu_locale_core::LanguageIdentifier;

use crate::intl::IntlTimeZone;
use crate::intl_format::parse_calendar::Cutover;
use crate::intl_format::week::WeekRules;
use crate::intl_format::{Error, date_formatter, date_patterns, time_zone};
use crate::{date, intl};

/// `Locale::ACTUAL_LOCALE`.
pub const ACTUAL_LOCALE: i32 = 0;
/// `Locale::VALID_LOCALE`.
pub const VALID_LOCALE: i32 = 1;

/// `IntlCalendar`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntlCalendar {
    /// `getType()`: ICU's name of the calendar.
    kind: &'static str,
    /// `getLocale(Locale::VALID_LOCALE)`.
    valid: &'static str,
    /// `getFirstDayOfWeek()`: 1 for Sunday ... 7 for Saturday.
    first_day: i32,
    /// `getMinimalDaysInFirstWeek()`.
    min_days: i32,
    /// `getTimeZone()->getID()`.
    zone: String,
    /// Where the Julian calendar ends (`setGregorianChange()`).
    cutover: Cutover,
    /// `getTime()`: milliseconds since the epoch; the time it was made.
    time: i64,
}

/// ICU's names of the calendars ICU4X has, as `@calendar=` takes them.
const KINDS: &[(&str, AnyCalendarKind)] = &[
    ("buddhist", AnyCalendarKind::Buddhist),
    ("chinese", AnyCalendarKind::Chinese),
    ("coptic", AnyCalendarKind::Coptic),
    ("dangi", AnyCalendarKind::Dangi),
    ("ethiopic", AnyCalendarKind::Ethiopian),
    ("ethiopic-amete-alem", AnyCalendarKind::EthiopianAmeteAlem),
    ("gregorian", AnyCalendarKind::Gregorian),
    ("hebrew", AnyCalendarKind::Hebrew),
    ("indian", AnyCalendarKind::Indian),
    ("islamic", AnyCalendarKind::HijriSimulatedMecca),
    ("islamic-civil", AnyCalendarKind::HijriTabularTypeIIFriday),
    ("islamic-tbla", AnyCalendarKind::HijriTabularTypeIIThursday),
    ("islamic-umalqura", AnyCalendarKind::HijriUmmAlQura),
    ("iso8601", AnyCalendarKind::Iso),
    ("japanese", AnyCalendarKind::Japanese),
    ("persian", AnyCalendarKind::Persian),
    ("roc", AnyCalendarKind::Roc),
];

/// The day ICU numbers 1 (Sunday) ... 7 (Saturday).
const fn icu_day(day: Weekday) -> i32 {
    match day {
        Weekday::Sunday => 1,
        Weekday::Monday => 2,
        Weekday::Tuesday => 3,
        Weekday::Wednesday => 4,
        Weekday::Thursday => 5,
        Weekday::Friday => 6,
        Weekday::Saturday => 7,
    }
}

/// The locales ICU ships whose calendar's valid locale is their parent's
/// (recorded: `tests/data/getters.json`, `calendars`).
const VALID_PARENTS: &[(&str, &str)] = &[
    ("ff_Latn_BF", "ff_Latn"),
    ("ff_Latn_GH", "ff_Latn"),
    ("ff_Latn_GM", "ff_Latn"),
    ("ff_Latn_GW", "ff_Latn"),
    ("ff_Latn_LR", "ff_Latn"),
    ("ff_Latn_NE", "ff_Latn"),
    ("ff_Latn_NG", "ff_Latn"),
    ("ff_Latn_SL", "ff_Latn"),
    ("kk_Arab_CN", "kk_Arab"),
    ("kok_Deva_IN", "kok_Deva"),
    ("yue_Hant_MO", "yue_Hant"),
    ("zh_Hans_MY", "zh_Hans"),
];

/// A locale string's language, script, region and variants
/// (`locale_parse()`), and its `calendar` keyword.
struct Parts {
    language: String,
    script: Option<String>,
    region: Option<String>,
    variants: Vec<String>,
    calendar: Option<String>,
}

fn parts(locale: &str) -> Result<Parts, Error> {
    let (base, keywords) = locale.split_once('@').unwrap_or((locale, ""));
    let calendar = keywords.split(';').find_map(|keyword| {
        let (key, value) = keyword.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("calendar")
            .then(|| value.trim().to_ascii_lowercase())
    });
    let unsupported = || Error::Unsupported(format!("an IntlCalendar for the locale \"{locale}\""));
    let parsed = intl::locale_parse(base).ok_or_else(unsupported)?;
    let get = |name: &str| {
        parsed
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    Ok(Parts {
        language: get("language").ok_or_else(unsupported)?,
        script: get("script"),
        region: get("region"),
        variants: (0..).map_while(|n| get(&format!("variant{n}"))).collect(),
        calendar,
    })
}

impl IntlCalendar {
    pub const DOW_SUNDAY: i32 = 1;
    pub const DOW_MONDAY: i32 = 2;
    pub const DOW_TUESDAY: i32 = 3;
    pub const DOW_WEDNESDAY: i32 = 4;
    pub const DOW_THURSDAY: i32 = 5;
    pub const DOW_FRIDAY: i32 = 6;
    pub const DOW_SATURDAY: i32 = 7;
    pub const WALLTIME_FIRST: i32 = 1;
    pub const WALLTIME_LAST: i32 = 0;
    pub const WALLTIME_NEXT_VALID: i32 = 2;

    /// `IntlCalendar::createInstance($timezone, $locale)`: `None` (or
    /// `""`) for the locale is `Locale::getDefault()`, `None` for the zone
    /// `date_default_timezone_get()`. The calendar is the `@calendar=`
    /// keyword's, else the locale's; the week settings are those of the
    /// locale's region (its likely region when it names none).
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a locale whose language ICU has no data
    /// for (ICU then falls back to its default locale), an unknown
    /// `@calendar=` value or an unknown zone.
    pub fn create_instance(timezone: Option<&str>, locale: Option<&str>) -> Result<Self, Error> {
        let locale = match locale {
            Some(l) if !l.is_empty() => l.to_owned(),
            _ => intl::Locale::get_default(),
        };
        let zone = match timezone {
            Some(z) => z.to_owned(),
            None => date::date_default_timezone_get().get_name(),
        };
        date_formatter::check_zone(&zone)?;
        Self::of(&locale, None, zone)
    }

    /// `new IntlGregorianCalendar($timezone, $locale)`: as
    /// [`Self::create_instance`], always the Gregorian calendar.
    ///
    /// # Errors
    ///
    /// As [`Self::create_instance`].
    pub fn new_gregorian(timezone: Option<&str>, locale: Option<&str>) -> Result<Self, Error> {
        let locale = match locale {
            Some(l) if !l.is_empty() => l.to_owned(),
            _ => intl::Locale::get_default(),
        };
        let zone = match timezone {
            Some(z) => z.to_owned(),
            None => date::date_default_timezone_get().get_name(),
        };
        date_formatter::check_zone(&zone)?;
        Self::of(&locale, Some("gregorian"), zone)
    }

    /// The calendar of a locale string; `kind` overrides its type
    /// (`IntlDateFormatter::GREGORIAN`).
    pub(crate) fn of(
        locale: &str,
        kind: Option<&'static str>,
        zone: String,
    ) -> Result<Self, Error> {
        let p = parts(locale)?;
        let unsupported =
            || Error::Unsupported(format!("an IntlCalendar for the locale \"{locale}\""));
        let bcp47 = |region: Option<&str>| {
            let mut s = p.language.clone();
            for part in [p.script.as_deref(), region].into_iter().flatten() {
                s.push('-');
                s.push_str(part);
            }
            s
        };
        let id = LanguageIdentifier::try_from_str(&bcp47(p.region.as_deref()))
            .map_err(|_| unsupported())?;
        // The week data is the region's: a locale without a region, or with
        // a script its likely subtags imply anyway, is looked up as its
        // language and likely region.
        let expander = LocaleExpander::new_extended();
        let mut min = id.clone();
        expander.minimize(&mut min);
        let use_likely = p.region.is_none() || (p.script.is_some() && min.script.is_none());
        let (language, region) = if use_likely {
            let mut max = id;
            expander.maximize(&mut max);
            (max.language.to_string(), max.region.map(|r| r.to_string()))
        } else {
            (p.language.clone(), p.region.clone())
        };
        let mut use_locale = language.clone();
        if !use_likely && let Some(s) = &p.script {
            use_locale.push('_');
            use_locale.push_str(s);
        }
        if let Some(r) = &region {
            use_locale.push('_');
            use_locale.push_str(r);
        }
        if !use_likely {
            for v in &p.variants {
                use_locale.push('_');
                use_locale.push_str(v);
            }
        }
        let (valid, _) = date_patterns::locate(&use_locale, unsupported)?;
        let valid = VALID_PARENTS
            .iter()
            .find(|(id, _)| *id == valid)
            .map_or(valid, |(_, parent)| parent);
        let week_locale = icu_locale_core::Locale::try_from_str(&format!(
            "{language}{}",
            region.as_deref().map_or_default(|r| format!("-{r}"))
        ))
        .map_err(|_| unsupported())?;
        let kind = match (kind, p.calendar.as_deref()) {
            (Some(k), _) => k,
            (None, Some(name)) => KINDS
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(n, _)| *n)
                .ok_or_else(|| Error::Unsupported(format!("the calendar \"{name}\"")))?,
            (None, None) => {
                // The region's calendar (lrc, whose likely region is IR,
                // has the Persian one).
                let k = AnyCalendarKind::try_new(CalendarPreferences::from(&week_locale))
                    .unwrap_or(AnyCalendarKind::Gregorian);
                KINDS
                    .iter()
                    .find(|(_, kk)| *kk == k)
                    .map_or("gregorian", |(n, _)| *n)
            }
        };
        let first = WeekInformation::try_new((&week_locale).into())
            .map_or(Weekday::Monday, |w| w.first_weekday);
        Ok(Self {
            kind,
            valid,
            first_day: icu_day(first),
            min_days: WeekRules::min_days_of(region.as_deref()),
            zone,
            cutover: Cutover::DEFAULT,
            time: jiff::Timestamp::now().as_millisecond(),
        })
    }

    /// `getType()`.
    #[must_use]
    pub const fn get_type(&self) -> &'static str {
        self.kind
    }

    /// `getLocale($type)`: the valid locale (`Locale::VALID_LOCALE`).
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for the actual locale (the locale ICU found its
    /// month names in), not written.
    pub fn get_locale(&self, ty: i32) -> Result<&'static str, Error> {
        if ty == VALID_LOCALE {
            Ok(self.valid)
        } else {
            Err(Error::Unsupported(format!("IntlCalendar::getLocale({ty})")))
        }
    }

    /// `getFirstDayOfWeek()`: 1 for Sunday ... 7 for Saturday.
    #[must_use]
    pub const fn get_first_day_of_week(&self) -> i32 {
        self.first_day
    }

    /// `setFirstDayOfWeek($dayOfWeek)`.
    ///
    /// # Errors
    ///
    /// PHP's `ValueError` for a day not in 1 ... 7.
    pub fn set_first_day_of_week(&mut self, day: i32) -> Result<bool, Error> {
        if !(Self::DOW_SUNDAY..=Self::DOW_SATURDAY).contains(&day) {
            return Err(Error::ValueError(
                "IntlCalendar::setFirstDayOfWeek(): Argument #1 ($dayOfWeek) must be a valid day of the week".to_owned(),
            ));
        }
        self.first_day = day;
        Ok(true)
    }

    /// `getMinimalDaysInFirstWeek()`.
    #[must_use]
    pub const fn get_minimal_days_in_first_week(&self) -> i32 {
        self.min_days
    }

    /// `setMinimalDaysInFirstWeek($days)`.
    ///
    /// # Errors
    ///
    /// PHP's `ValueError` for a number not in 1 ... 7.
    pub fn set_minimal_days_in_first_week(&mut self, days: i32) -> Result<bool, Error> {
        if !(1..=7).contains(&days) {
            return Err(Error::ValueError(
                "IntlCalendar::setMinimalDaysInFirstWeek(): Argument #1 ($days) must be between 1 and 7".to_owned(),
            ));
        }
        self.min_days = days;
        Ok(true)
    }

    /// `getTimeZone()->getID()`.
    #[must_use]
    pub fn get_time_zone_id(&self) -> &str {
        &self.zone
    }

    /// `getTimeZone()`.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a zone ID `IntlTimeZone` does not read.
    pub fn get_time_zone(&self) -> Result<IntlTimeZone, Error> {
        IntlTimeZone::create_time_zone(&self.zone).map_err(|e| Error::Unsupported(e.to_string()))
    }

    /// `getTime()`: milliseconds since the epoch (PHP's float). A new
    /// calendar holds the time it was made.
    #[must_use]
    pub const fn get_time(&self) -> i64 {
        self.time
    }

    /// `inDaylightTime()`: whether the zone observes daylight saving time
    /// at the calendar's time.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a zone the IANA database does not know.
    pub fn in_daylight_time(&self) -> Result<bool, Error> {
        time_zone::in_daylight_time(&self.zone, self.time)
    }

    /// `isLenient()`: `true`, ICU's default (there is no `setLenient()`
    /// in this port).
    #[must_use]
    #[expect(
        clippy::unused_self,
        reason = "PHP's instance method; ICU's default, which this port has no setter for"
    )]
    pub const fn is_lenient(&self) -> bool {
        true
    }

    /// `getRepeatedWallTimeOption()`: `WALLTIME_LAST`, ICU's default.
    #[must_use]
    #[expect(
        clippy::unused_self,
        reason = "PHP's instance method; ICU's default, which this port has no setter for"
    )]
    pub const fn get_repeated_wall_time_option(&self) -> i32 {
        Self::WALLTIME_LAST
    }

    /// `getSkippedWallTimeOption()`: `WALLTIME_LAST`, ICU's default.
    #[must_use]
    #[expect(
        clippy::unused_self,
        reason = "PHP's instance method; ICU's default, which this port has no setter for"
    )]
    pub const fn get_skipped_wall_time_option(&self) -> i32 {
        Self::WALLTIME_LAST
    }

    pub(crate) fn set_time_zone_id(&mut self, zone: &str) {
        zone.clone_into(&mut self.zone);
    }

    /// `IntlGregorianCalendar::setGregorianChange($timestamp)`
    /// (milliseconds): ICU's default (1582-10-15) or a date before its
    /// first day (`-PHP_FLOAT_MAX`: every date is Gregorian).
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for another date, or for a calendar that is not
    /// the Gregorian one.
    pub fn set_gregorian_change(&mut self, timestamp: f64) -> Result<bool, Error> {
        if self.kind != "gregorian" {
            return Err(Error::Unsupported(
                "setGregorianChange() of a calendar other than the Gregorian one".to_owned(),
            ));
        }
        let days = (timestamp / 86_400_000.0).floor();
        if days <= f64::from(i32::MIN) {
            self.cutover = Cutover::PROLEPTIC;
        } else if days.total_cmp(&-141_427.0).is_eq() {
            self.cutover = Cutover::DEFAULT;
        } else {
            return Err(Error::Unsupported(format!(
                "setGregorianChange({timestamp}): a change other than ICU's default and none"
            )));
        }
        Ok(true)
    }

    /// Where the calendar's Julian dates end.
    pub(crate) const fn cutover(&self) -> Cutover {
        self.cutover
    }

    /// The week rules the week fields (`w`, `W`, `Y`, `e`, `c`) follow.
    pub(crate) fn week(&self) -> WeekRules {
        WeekRules::from_icu(self.first_day, self.min_days)
    }
}
