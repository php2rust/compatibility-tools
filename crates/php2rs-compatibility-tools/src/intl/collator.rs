//! PHP's `Collator`: `new Collator($locale)`, `compare()` and `asort()`
//! with `Collator::SORT_REGULAR`, on ICU4X's collation of CLDR 48 (the CLDR
//! of ICU 78.3).

use std::cmp::Ordering;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use icu_collator::options::CollatorOptions;
use icu_collator::{CollatorBorrowed, CollatorPreferences};
use icu_locale_core::Locale as IcuLocale;

use crate::intl::locale::{Locale, locale_parse};
use crate::intl::zend_sort::zend_sort;
use crate::value::numeric::{Number, numeric_value};

/// Why `new Collator()` failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollatorError {
    /// PHP's `IntlException("Constructor failed")`: ICU cannot read the
    /// locale.
    ConstructorFailed,
    /// A `_POSIX` locale (`en_US_POSIX`, ICU's default without `LANG`):
    /// ICU4X has no POSIX collation (ASCII in code point order), so it is
    /// refused rather than sorted differently. Not a PHP error.
    PosixUnsupported,
}

impl CollatorError {
    /// The message: PHP's for [`CollatorError::ConstructorFailed`].
    pub const fn message(self) -> &'static str {
        match self {
            Self::ConstructorFailed => "Constructor failed",
            Self::PosixUnsupported => "The POSIX collation (en_US_POSIX) is not supported",
        }
    }

    /// The PHP exception class, for [`CollatorError::ConstructorFailed`].
    pub const fn class(self) -> Option<&'static str> {
        match self {
            Self::ConstructorFailed => Some("IntlException"),
            Self::PosixUnsupported => None,
        }
    }
}

impl Display for CollatorError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl Error for CollatorError {}

/// A collator for one locale.
#[derive(Debug)]
pub struct Collator {
    inner: CollatorBorrowed<'static>,
}

/// A number as PHP compares an int with a float: as floats.
#[expect(
    clippy::cast_precision_loss,
    reason = "PHP compares int and float as floats"
)]
const fn as_float(n: Number) -> f64 {
    match n {
        Number::Int(i) => i as f64,
        Number::Float(f) => f,
    }
}

/// CLDR's `-u-co-` value for an ICU `@collation=` keyword.
fn collation_type(keyword: &str) -> Option<&'static str> {
    Some(match keyword.to_ascii_lowercase().as_str() {
        "phonebook" => "phonebk",
        "traditional" => "trad",
        "dictionary" => "dict",
        "gb2312han" | "gb2312" => "gb2312",
        "big5han" => "big5han",
        "pinyin" => "pinyin",
        "stroke" => "stroke",
        "zhuyin" => "zhuyin",
        "unihan" => "unihan",
        "searchjl" => "searchjl",
        "search" => "search",
        "standard" => "standard",
        "eor" => "eor",
        "emoji" => "emoji",
        "compat" => "compat",
        _ => return None,
    })
}

/// The ICU4X locale an ICU locale string selects.
fn icu_locale(locale: &str) -> Option<IcuLocale> {
    let parts = locale_parse(locale)?;
    let get = |key: &str| {
        parts
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    // ICU cannot read a language subtag longer than 11 bytes.
    let language = locale
        .split(['_', '-', '@', '.'])
        .next()
        .unwrap_or_default();
    if language.len() > 11 {
        return None;
    }
    let mut tag = String::from(get("language").unwrap_or("und"));
    for key in ["script", "region"] {
        if let Some(value) = get(key) {
            tag.push('-');
            tag.push_str(value);
        }
    }
    let mut extensions = Vec::new();
    if get("variant0").is_some_and(|v| v.eq_ignore_ascii_case("POSIX")) {
        extensions.push("va-posix".to_owned());
    }
    if let Some((_, keywords)) = locale.split_once('@') {
        for keyword in keywords.split(';') {
            if let Some((key, value)) = keyword.split_once('=')
                && key.trim().eq_ignore_ascii_case("collation")
                && let Some(co) = collation_type(value.trim())
            {
                extensions.push(format!("co-{co}"));
            }
        }
    }
    if !extensions.is_empty() {
        extensions.sort();
        tag.push_str("-u-");
        tag.push_str(&extensions.join("-"));
    }
    IcuLocale::try_from_str(&tag)
        .ok()
        .or_else(|| IcuLocale::try_from_str("und").ok())
}

impl Collator {
    /// `new Collator($locale)`: `""` is the default locale. A locale ICU
    /// cannot read throws `IntlException("Constructor failed")`
    /// ([`CollatorError::ConstructorFailed`]).
    pub fn new(locale: &str) -> Result<Self, CollatorError> {
        let locale = if locale.is_empty() {
            Locale::get_default()
        } else {
            locale.to_owned()
        };
        let icu = icu_locale(&locale).ok_or(CollatorError::ConstructorFailed)?;
        if icu
            .extensions
            .unicode
            .keywords
            .get(&icu_locale_core::extensions::unicode::key!("va"))
            .is_some()
        {
            return Err(CollatorError::PosixUnsupported);
        }
        let inner =
            CollatorBorrowed::try_new(CollatorPreferences::from(&icu), CollatorOptions::default())
                .map_err(|_| CollatorError::ConstructorFailed)?;
        Ok(Self { inner })
    }

    /// `Collator::compare($a, $b)`: the locale's order at ICU's default
    /// strength (tertiary).
    pub fn compare(&self, a: &str, b: &str) -> Ordering {
        self.inner.compare(a, b)
    }

    /// The comparison `Collator::SORT_REGULAR` sorts by: two numeric strings
    /// (`is_numeric()`) compare as numbers, anything else by
    /// [`Collator::compare`].
    pub fn compare_regular(&self, a: &str, b: &str) -> Ordering {
        if let (Some(x), Some(y)) = (numeric_value(a.as_bytes()), numeric_value(b.as_bytes())) {
            return match (x, y) {
                (Number::Int(x), Number::Int(y)) => x.cmp(&y),
                (x, y) => as_float(x)
                    .partial_cmp(&as_float(y))
                    .unwrap_or(Ordering::Equal),
            };
        }
        self.compare(a, b)
    }

    /// `Collator::asort($array)` with `Collator::SORT_REGULAR`: sorts the
    /// values, keeping each key with its value.
    ///
    /// PHP's sort is not stable: values the collator calls equal come back
    /// in the order PHP's `zend_sort()` leaves them, which
    /// [`zend_sort`](crate::intl::zend_sort) reproduces. A list that mixes
    /// numeric and other strings is refused: there ext/intl decides what is
    /// numeric with its own rules (not `is_numeric()`'s), which this port
    /// does not have.
    pub fn asort<K>(&self, entries: &mut [(K, String)]) -> Result<(), Unsupported> {
        let numeric = entries
            .iter()
            .filter(|(_, v)| numeric_value(v.as_bytes()).is_some())
            .count();
        if numeric != 0 && numeric != entries.len() {
            return Err(Unsupported);
        }
        zend_sort(entries, |(_, a), (_, b)| self.compare_regular(a, b));
        Ok(())
    }
}

/// A list `asort()` refuses: numeric strings mixed with other strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unsupported;

impl Display for Unsupported {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("Collator::asort() of numeric strings mixed with other strings is not supported: ext/intl's own numeric-string rules are not ported")
    }
}

impl Error for Unsupported {}
