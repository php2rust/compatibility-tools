//! PHP's intl extension, the parts more than one php2rust port uses:
//! `Locale::getDefault()`/`setDefault()`, `locale_parse()`,
//! `locale_compose()` and `Collator` (`compare()`, `asort()`).
//!
//! Written from PHP's manual and from what PHP 8.4.27 on ICU 78.3 answers
//! (`oracle/recorders/php_intl.php`, `tests/data/intl.json`); no PHP or
//! ICU source is used. Collation comes from ICU4X 2.3, which ships the
//! same CLDR (48) as ICU 78.3.

mod collator;
mod iso3;
mod locale;

pub use collator::{Collator, CollatorError, Unsupported};
pub use locale::{Locale, MAX_LOCALE_LEN, Subtag, ValueError, locale_compose, locale_parse};
