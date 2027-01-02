//! `DateTimeZone::listIdentifiers()` on PHP 8.4.27's own timezone index
//! (`data/timezonedb.tsv`, written from the oracle's answers by
//! `scripts/record.sh date-list-identifiers`), the group constants and
//! `getLocation()`.

use std::error::Error;
use std::fmt::{self, Display};
use std::str::Split;
use std::sync::LazyLock;

use crate::date::DateError;
use crate::date::zone::DateTimeZone;

/// One identifier of the index.
struct Entry {
    id: &'static str,
    /// Listed by `listIdentifiers(ALL)` (not a backward-compatible alias).
    canonical: bool,
    /// The country `PER_COUNTRY` lists it under, if any.
    country: Option<&'static str>,
    /// What `getLocation()` answers (`None` for `false`).
    location: Option<Location>,
}

/// What `DateTimeZone::getLocation()` answers for a zone of the index.
#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    /// `country_code`: `??` for a zone of no country (`UTC`).
    pub country_code: &'static str,
    /// Degrees north of the equator; negative in the south.
    pub latitude: f64,
    /// Degrees east of Greenwich; negative in the west.
    pub longitude: f64,
    /// The part of the country, such as `Eastern (most areas)`, or an empty
    /// text.
    pub comments: &'static str,
}

fn location(mut fields: Split<'static, char>) -> Option<Location> {
    let country_code = fields.next().filter(|c| !c.is_empty())?;
    Some(Location {
        country_code,
        latitude: fields.next()?.parse().ok()?,
        longitude: fields.next()?.parse().ok()?,
        comments: fields.next().unwrap_or(""),
    })
}

static INDEX: LazyLock<Vec<Entry>> = LazyLock::new(|| {
    include_str!("../../data/date/timezonedb.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .filter_map(|line| {
            let mut fields = line.split('\t');
            let id = fields.next()?;
            let canonical = fields.next()? == "1";
            let country = fields.next().filter(|c| !c.is_empty());
            Some(Entry {
                id,
                canonical,
                country,
                location: location(fields),
            })
        })
        .collect()
});

/// PHP's `\ValueError`, as `listIdentifiers()` throws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError(pub String);

impl ValueError {
    /// The PHP class name.
    #[expect(clippy::unused_self, reason = "same shape as DateError::class()")]
    pub const fn class(&self) -> &'static str {
        "ValueError"
    }

    /// `$e->getMessage()`.
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for ValueError {}

/// The group bit of a canonical identifier, from its area.
fn group_of(id: &str) -> i64 {
    let area = id.split_once('/').map_or(id, |(area, _)| area);
    match area {
        "Africa" => DateTimeZone::AFRICA,
        "America" => DateTimeZone::AMERICA,
        "Antarctica" => DateTimeZone::ANTARCTICA,
        "Arctic" => DateTimeZone::ARCTIC,
        "Asia" => DateTimeZone::ASIA,
        "Atlantic" => DateTimeZone::ATLANTIC,
        "Australia" => DateTimeZone::AUSTRALIA,
        "Europe" => DateTimeZone::EUROPE,
        "Indian" => DateTimeZone::INDIAN,
        "Pacific" => DateTimeZone::PACIFIC,
        "UTC" => DateTimeZone::UTC,
        _ => 0,
    }
}

impl DateTimeZone {
    /// `DateTimeZone::AFRICA`.
    pub const AFRICA: i64 = 1;
    /// `DateTimeZone::AMERICA`.
    pub const AMERICA: i64 = 2;
    /// `DateTimeZone::ANTARCTICA`.
    pub const ANTARCTICA: i64 = 4;
    /// `DateTimeZone::ARCTIC`.
    pub const ARCTIC: i64 = 8;
    /// `DateTimeZone::ASIA`.
    pub const ASIA: i64 = 16;
    /// `DateTimeZone::ATLANTIC`.
    pub const ATLANTIC: i64 = 32;
    /// `DateTimeZone::AUSTRALIA`.
    pub const AUSTRALIA: i64 = 64;
    /// `DateTimeZone::EUROPE`.
    pub const EUROPE: i64 = 128;
    /// `DateTimeZone::INDIAN`.
    pub const INDIAN: i64 = 256;
    /// `DateTimeZone::PACIFIC`.
    pub const PACIFIC: i64 = 512;
    /// `DateTimeZone::UTC`.
    pub const UTC: i64 = 1024;
    /// `DateTimeZone::ALL`.
    pub const ALL: i64 = 2047;
    /// `DateTimeZone::ALL_WITH_BC`.
    pub const ALL_WITH_BC: i64 = 4095;
    /// `DateTimeZone::PER_COUNTRY`.
    pub const PER_COUNTRY: i64 = 4096;

    /// `DateTimeZone::listIdentifiers($timezoneGroup, $countryCode)`:
    /// `ALL_WITH_BC` lists the whole index, `PER_COUNTRY` the zones of
    /// a two-byte country code (case-sensitive; the `ValueError` for any
    /// other length or none), any other value the canonical zones whose
    /// group bit it has. The country code is read only with
    /// `PER_COUNTRY`.
    pub fn list_identifiers(
        timezone_group: i64,
        country_code: Option<&[u8]>,
    ) -> Result<Vec<String>, ValueError> {
        if timezone_group == Self::ALL_WITH_BC {
            return Ok(INDEX.iter().map(|entry| entry.id.to_owned()).collect());
        }
        if timezone_group == Self::PER_COUNTRY {
            let Some(code) = country_code.filter(|code| code.len() == 2) else {
                return Err(ValueError(
                    "DateTimeZone::listIdentifiers(): Argument #2 ($countryCode) must be a two-letter ISO 3166-1 compatible country code when argument #1 ($timezoneGroup) is DateTimeZone::PER_COUNTRY".to_owned(),
                ));
            };
            return Ok(INDEX
                .iter()
                .filter(|entry| entry.country.map(str::as_bytes) == Some(code))
                .map(|entry| entry.id.to_owned())
                .collect());
        }
        Ok(INDEX
            .iter()
            .filter(|entry| entry.canonical && group_of(entry.id) & timezone_group != 0)
            .map(|entry| entry.id.to_owned())
            .collect())
    }

    /// `getLocation()`: `None` (PHP's `false`) for an offset or an
    /// abbreviation, or for an identifier PHP's index has no location
    /// for (`CET`, `EST`...). An identifier outside PHP's index is
    /// refused.
    pub fn get_location(&self) -> Result<Option<Location>, DateError> {
        if !self.is_identifier() {
            return Ok(None);
        }
        let name = self.get_name();
        INDEX
            .iter()
            .find(|entry| entry.id == name)
            .map(|entry| entry.location.clone())
            .ok_or_else(|| {
                DateError::unsupported("getLocation() of a zone outside PHP's index", &name)
            })
    }
}
