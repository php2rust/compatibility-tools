//! PHP's intl extension's `IntlDateFormatter`, `NumberFormatter`, `IntlCalendar` and
//! `MessageFormatter`, on ICU4X
//! 2.3 (CLDR 48, the
//! CLDR of ICU 78.3, which the recorded answers come from).
//!
//! The style patterns (`IntlDateFormatter::FULL` ... `SHORT`) are ICU's,
//! recorded per locale (`data/date_patterns.tsv`); the fields of a pattern
//! are formatted with ICU4X's names (months, weekdays, eras, AM/PM, time
//! zones) and digits, and with ICU's names ICU4X has none for (flexible
//! day periods, quarters: `data/date_names.tsv`).
//!
//! `NumberFormatter` formats with ICU's patterns, symbols and currency
//! data, recorded per locale (`data/number_*.tsv`), on exact decimals
//! (`fixed_decimal`). See README.md for the contracts and the differences.
//!
//! Upstream: none (PHP's ext/intl)

mod calendar;
mod date_formatter;
mod date_parse;
mod date_pattern;
mod date_patterns;
mod error;
mod message_formatter;
mod message_pattern;
mod number_data;
mod number_formatter;
mod number_parse;
mod number_pattern;
mod parse_calendar;
mod plural_rules;
mod time_zone;
mod week;
mod zone_parse;

pub use calendar::{ACTUAL_LOCALE, IntlCalendar, VALID_LOCALE};
pub use date_formatter::{Calendar, IntlDateFormatter};
pub use error::Error;
pub use message_formatter::{MessageError, MessageFormatter};
pub use number_formatter::{Number, NumberFormatter};
pub use time_zone::{TimeZoneRules, in_daylight_time};
