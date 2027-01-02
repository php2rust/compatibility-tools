//! PHP's intl extension, the parts more than one php2rust port uses:
//! `Locale::getDefault()`/`setDefault()`, `locale_parse()`,
//! `locale_compose()`, `Collator` (`compare()`, `asort()`), and
//! `idn_to_ascii()`/`idn_to_utf8()` ([`idn`], recorded on ICU 72.1).
//!
//! Written from PHP's manual and from what PHP 8.4.27 on ICU 78.3 answers
//! (`oracle/recorders/php_intl.php`, `tests/data/intl.json`); no PHP or
//! ICU source is used, except in [`zend_sort`](mod@zend_sort): PHP's sort algorithm,
//! ported from php-src under the Zend Engine License 2.00 (its module
//! docs, `src/LICENSE-Zend`). Collation comes from ICU4X 2.3, which ships
//! the same CLDR (48) as ICU 78.3.

mod collator;
pub mod idn;
mod iso3;
mod locale;
mod time_zone;
pub mod zend_sort;

pub use collator::{Collator, CollatorError, Unsupported};
pub use locale::{
    Locale, MAX_LOCALE_LEN, Subtag, UnsupportedLocale, ValueError, locale_canonicalize,
    locale_compose, locale_parse,
};
pub use time_zone::{IntlTimeZone, UNKNOWN_ZONE_ID, UnsupportedTimeZoneId};
pub use zend_sort::zend_sort;
