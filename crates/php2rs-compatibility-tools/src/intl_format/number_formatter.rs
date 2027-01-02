//! `NumberFormatter`: `new NumberFormatter($locale, $style)`, `format()`,
//! `formatCurrency()`, `parse()` (`number_parse.rs`), the getters and the
//! setters of the attributes, the text attributes and the symbols,
//! `getPattern()` and `setPattern()` (`number_pattern.rs`),
//! `getErrorCode()` and `getErrorMessage()`.
//!
//! The numbers are exact decimals (`fixed_decimal`): a float is its
//! shortest round-trip decimal, as ICU takes it, and rounds as ICU rounds
//! it (`ROUND_HALFEVEN` by default).

use std::cell::Cell;
use std::cmp::Ordering;
use std::iter;

use fixed_decimal::{RoundingIncrement, UnsignedDecimal, UnsignedRoundingMode};
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;

use crate::intl;
use crate::intl_format::number_data::{self, Locale, SYMBOLS};
use crate::intl_format::number_parse::{self, Setup, Value};
use crate::intl_format::number_pattern::{self, Pattern, PatternError, Properties, Token};
use crate::intl_format::{Error, date_patterns, message_pattern};

/// A number `format()` takes: PHP's `int|float`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    Int(i64),
    Float(f64),
}

/// `NumberFormatter`.
///
/// Its constants are in groups, and the same number can be in more than one
/// group:
///
/// - the style for [`new()`](Self::new): `PATTERN_DECIMAL` to `DEFAULT_STYLE`;
///
/// - the type for `format()` and `parse()`: `TYPE_*`;
///
/// - the attribute for [`get_attribute()`](Self::get_attribute):
///   `PARSE_INT_ONLY` to `LENIENT_PARSE`, with the values `ROUND_*` for
///   `ROUNDING_MODE` and `PAD_*` for `PADDING_POSITION`;
///
/// - the attribute for [`get_text_attribute()`](Self::get_text_attribute):
///   `POSITIVE_PREFIX` to `PUBLIC_RULESETS`;
///
/// - the symbol for [`get_symbol()`](Self::get_symbol): `*_SYMBOL`.
///
/// The [PHP manual](https://www.php.net/manual/en/class.numberformatter.php)
/// describes each one.
#[derive(Debug, Clone)]
#[expect(clippy::struct_excessive_bools, reason = "ICU's parse flags")]
pub struct NumberFormatter {
    locale: &'static str,
    style: i32,
    data: Locale,
    pattern: Pattern,
    /// The positive prefix and suffix, the negative prefix and suffix
    /// `setTextAttribute()` set: written as they are.
    affixes: [Option<String>; 4],
    /// The currency `setTextAttribute(CURRENCY_CODE)` set.
    currency: Option<String>,
    /// The symbols `setSymbol()` set.
    symbols: [Option<String>; SYMBOLS],
    /// `PARSE_INT_ONLY` and `LENIENT_PARSE`.
    parse_int_only: bool,
    lenient_parse: bool,
    /// How many numbers were formatted with these settings.
    calls: Cell<u32>,
    /// What the last `format()`, `formatCurrency()` or `parse()` call set
    /// (`getErrorCode()`).
    error: Cell<Status>,
}

/// A number scaled and rounded as a formatter shows it.
enum Rounded {
    NaN,
    Infinite {
        negative: bool,
    },
    Finite {
        negative: bool,
        value: UnsignedDecimal,
        /// The integer digits shown at least and at most (-1: no limit).
        min_int: i32,
        max_int: i32,
        /// The fraction digits shown at least.
        min_frac: i32,
        /// The power of ten written after the number.
        exponent: Option<i32>,
    },
}

/// How a number with an exponent is written.
#[derive(Debug, Clone, Copy)]
struct Scientific {
    /// The exponent is a multiple of this (`##0E0`), or this many integer
    /// digits are shown (`000E0`); -1 is one digit.
    interval: i32,
    /// Whether all the integer digits of the interval are shown.
    all_digits: bool,
}

impl Scientific {
    /// The power of ten to multiply a number of this magnitude by.
    const fn multiplier(self, magnitude: i32) -> i32 {
        let digits = if self.all_digits {
            self.interval
        } else if self.interval <= 1 {
            1
        } else {
            magnitude.rem_euclid(self.interval) + 1
        };
        digits - magnitude - 1
    }
}

/// What [`NumberFormatter::precision`] gives.
struct Shape {
    precision: Precision,
    min_int: i32,
    max_int: i32,
    /// The fraction digits `getAttribute()` reports.
    min_frac: i32,
    max_frac: i32,
    scientific: Option<Scientific>,
}

/// An ICU error code `getErrorCode()` reports, with its message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Status {
    Zero,
    /// `U_INVALID_FORMAT_ERROR`: a number out of the type's range.
    InvalidFormat,
    /// `U_PARSE_ERROR`: no number.
    Parse,
    /// `U_INVALID_CHAR_FOUND`: an offset inside a UTF-8 sequence.
    InvalidChar,
    /// `setPattern()` failed: the code and its name.
    Pattern(message_pattern::Status),
}

impl Status {
    const fn code(self) -> i32 {
        match self {
            Self::Zero => 0,
            Self::InvalidFormat => 3,
            Self::Parse => 9,
            Self::InvalidChar => 10,
            Self::Pattern(status) => status.code,
        }
    }

    fn message(self) -> String {
        match self {
            Self::Zero => "U_ZERO_ERROR",
            Self::InvalidFormat => "Number parsing failed: U_INVALID_FORMAT_ERROR",
            Self::Parse => "Number parsing failed: U_PARSE_ERROR",
            Self::InvalidChar => "Invalid UTF-8 offset: U_INVALID_CHAR_FOUND",
            Self::Pattern(status) => {
                return format!(
                    "Error setting pattern value at line 0, offset 0: {}",
                    status.name
                );
            }
        }
        .to_owned()
    }
}

/// The symbols' indexes (`NumberFormatter::*_SYMBOL`).
mod symbol {
    pub const DECIMAL_SEPARATOR: usize = 0;
    pub const CURRENCY: usize = 8;
    pub const INTL_CURRENCY: usize = 9;
    pub const GROUPING_SEPARATOR: usize = 1;
    pub const PERCENT: usize = 3;
    pub const ZERO_DIGIT: usize = 4;
    pub const MINUS_SIGN: usize = 6;
    pub const PLUS_SIGN: usize = 7;
    pub const MONETARY_SEPARATOR: usize = 10;
    pub const PERMILL: usize = 12;
    pub const INFINITY: usize = 14;
    pub const NAN: usize = 15;
    pub const EXPONENTIAL: usize = 11;
    pub const MONETARY_GROUPING_SEPARATOR: usize = 17;
}

/// ICU's largest number of digits (`kMaxIntFracSig`).
const MAX_DIGITS: i32 = 999;

/// The largest number of integer digits `getAttribute()` reports
/// (`NumberFormat`'s default maximum).
const DEFAULT_MAX_INTEGER_DIGITS: i64 = 2_000_000_000;

/// A prefix or suffix: from the pattern, or as `setTextAttribute()` set
/// it.
#[derive(Clone, Copy)]
enum Affix<'a> {
    Pattern(&'a [Token]),
    Literal(&'a str),
}

/// The currency a number is formatted in.
#[expect(clippy::struct_excessive_bools, reason = "independent facts")]
struct Currency<'a> {
    code: &'a str,
    symbol: &'a str,
    digits: i32,
    /// Whether the number is an amount of money: the pattern has a
    /// currency sign (prefixes and suffixes set as text do not change it),
    /// a currency was set as text (`NumberPropertyMapper`'s
    /// `useCurrency`), or `formatCurrency()` names it.
    is_amount: bool,
    /// ICU formats the first two numbers in another way than those after
    /// them ([`NumberFormatter::decorate`]).
    is_early: bool,
    /// Its own decimal and grouping separators in the locale, if any.
    separators: Option<(&'static str, &'static str)>,
}

/// How a number is rounded and how many digits it shows, from the
/// properties (ICU's `NumberPropertyMapper`).
#[derive(Debug, Clone, Copy)]
enum Precision {
    Fraction { min: i32, max: i32 },
    Significant { min: i32, max: i32 },
    Increment { increment: f64, min_frac: i32 },
}

/// ICU's numbering systems without ten digits (they are rule sets), and
/// the names that stand for one of the locale's systems.
const OTHER_NUMBERING: &[&str] = &[
    "",
    "armn",
    "armnlow",
    "cyrl",
    "default",
    "ethi",
    "finance",
    "geor",
    "grek",
    "greklow",
    "hanidays",
    "hans",
    "hansfin",
    "hant",
    "hantfin",
    "hebr",
    "jpan",
    "jpanfin",
    "jpanyear",
    "native",
    "roman",
    "romanlow",
    "taml",
    "traditional",
];

impl NumberFormatter {
    pub const PATTERN_DECIMAL: i32 = 0;
    pub const DECIMAL: i32 = 1;
    pub const CURRENCY: i32 = 2;
    pub const PERCENT: i32 = 3;
    pub const SCIENTIFIC: i32 = 4;
    pub const SPELLOUT: i32 = 5;
    pub const ORDINAL: i32 = 6;
    pub const DURATION: i32 = 7;
    pub const PATTERN_RULEBASED: i32 = 9;
    pub const CURRENCY_ACCOUNTING: i32 = 12;
    pub const DEFAULT_STYLE: i32 = 1;

    pub const TYPE_DEFAULT: i32 = 0;
    pub const TYPE_INT32: i32 = 1;
    pub const TYPE_INT64: i32 = 2;
    pub const TYPE_DOUBLE: i32 = 3;
    pub const TYPE_CURRENCY: i32 = 4;

    pub const PARSE_INT_ONLY: i32 = 0;
    pub const GROUPING_USED: i32 = 1;
    pub const DECIMAL_ALWAYS_SHOWN: i32 = 2;
    pub const MAX_INTEGER_DIGITS: i32 = 3;
    pub const MIN_INTEGER_DIGITS: i32 = 4;
    pub const INTEGER_DIGITS: i32 = 5;
    pub const MAX_FRACTION_DIGITS: i32 = 6;
    pub const MIN_FRACTION_DIGITS: i32 = 7;
    pub const FRACTION_DIGITS: i32 = 8;
    pub const MULTIPLIER: i32 = 9;
    pub const GROUPING_SIZE: i32 = 10;
    pub const ROUNDING_MODE: i32 = 11;
    pub const ROUNDING_INCREMENT: i32 = 12;
    pub const FORMAT_WIDTH: i32 = 13;
    pub const PADDING_POSITION: i32 = 14;
    pub const SECONDARY_GROUPING_SIZE: i32 = 15;
    pub const SIGNIFICANT_DIGITS_USED: i32 = 16;
    pub const MIN_SIGNIFICANT_DIGITS: i32 = 17;
    pub const MAX_SIGNIFICANT_DIGITS: i32 = 18;
    pub const LENIENT_PARSE: i32 = 19;

    pub const ROUND_CEILING: i32 = 0;
    pub const ROUND_FLOOR: i32 = 1;
    pub const ROUND_DOWN: i32 = 2;
    pub const ROUND_UP: i32 = 3;
    pub const ROUND_HALFEVEN: i32 = 4;
    pub const ROUND_HALFDOWN: i32 = 5;
    pub const ROUND_HALFUP: i32 = 6;

    pub const PAD_BEFORE_PREFIX: i32 = 0;
    pub const PAD_AFTER_PREFIX: i32 = 1;
    pub const PAD_BEFORE_SUFFIX: i32 = 2;
    pub const PAD_AFTER_SUFFIX: i32 = 3;

    pub const POSITIVE_PREFIX: i32 = 0;
    pub const POSITIVE_SUFFIX: i32 = 1;
    pub const NEGATIVE_PREFIX: i32 = 2;
    pub const NEGATIVE_SUFFIX: i32 = 3;
    pub const PADDING_CHARACTER: i32 = 4;
    pub const CURRENCY_CODE: i32 = 5;
    pub const DEFAULT_RULESET: i32 = 6;
    pub const PUBLIC_RULESETS: i32 = 7;

    pub const DECIMAL_SEPARATOR_SYMBOL: i32 = 0;
    pub const GROUPING_SEPARATOR_SYMBOL: i32 = 1;
    pub const PATTERN_SEPARATOR_SYMBOL: i32 = 2;
    pub const PERCENT_SYMBOL: i32 = 3;
    pub const ZERO_DIGIT_SYMBOL: i32 = 4;
    pub const DIGIT_SYMBOL: i32 = 5;
    pub const MINUS_SIGN_SYMBOL: i32 = 6;
    pub const PLUS_SIGN_SYMBOL: i32 = 7;
    pub const CURRENCY_SYMBOL: i32 = 8;
    pub const INTL_CURRENCY_SYMBOL: i32 = 9;
    pub const MONETARY_SEPARATOR_SYMBOL: i32 = 10;
    pub const EXPONENTIAL_SYMBOL: i32 = 11;
    pub const PERMILL_SYMBOL: i32 = 12;
    pub const PAD_ESCAPE_SYMBOL: i32 = 13;
    pub const INFINITY_SYMBOL: i32 = 14;
    pub const NAN_SYMBOL: i32 = 15;
    pub const SIGNIFICANT_DIGIT_SYMBOL: i32 = 16;
    pub const MONETARY_GROUPING_SEPARATOR_SYMBOL: i32 = 17;

    /// `new NumberFormatter($locale, $style)`: `None` or `""` is
    /// `Locale::getDefault()`. The `DECIMAL`, `PERCENT`, `CURRENCY` and
    /// `SCIENTIFIC` styles are written; the others ICU knows are refused.
    pub fn new(locale: Option<&str>, style: i32) -> Result<Self, Error> {
        let locale = match locale {
            Some(l) if !l.is_empty() => l.to_owned(),
            _ => intl::Locale::get_default(),
        };
        if locale.len() > intl::MAX_LOCALE_LEN {
            return Err(Error::IntlException(format!(
                "Locale string too long, should be no longer than {} characters: U_ILLEGAL_ARGUMENT_ERROR",
                intl::MAX_LOCALE_LEN
            )));
        }
        let index = match style {
            Self::DECIMAL => 0,
            Self::CURRENCY => 2,
            Self::PERCENT => 1,
            Self::SCIENTIFIC => 3,
            Self::SPELLOUT | Self::ORDINAL | Self::DURATION => {
                return Err(Error::Unsupported(
                    "the rule-based styles (SPELLOUT, ORDINAL, DURATION)".to_owned(),
                ));
            }
            0..=17 => return Err(Error::Unsupported(format!("the style {style}"))),
            _ => return Err(Error::IntlException("Constructor failed".to_owned())),
        };
        let invalid = || {
            Error::ValueError(format!(
                "NumberFormatter::__construct(): Argument #1 ($locale) \"{locale}\" is invalid"
            ))
        };
        let (id, keywords) = date_patterns::locate(&locale, invalid)?;
        let mut data = Locale::of(id).ok_or_else(invalid)?;
        match keywords.as_slice() {
            [] => {}
            [(key, system)] if key == "numbers" => {
                if OTHER_NUMBERING.contains(&system.as_str()) {
                    return Err(Error::Unsupported(format!(
                        "the numbering system \"{system}\""
                    )));
                }
                data = data
                    .with_numbering(id, system)
                    .ok_or_else(|| Error::IntlException("Constructor failed".to_owned()))?;
            }
            [(key, _), ..] => {
                return Err(Error::Unsupported(format!(
                    "the locale keyword \"{key}\" (ICU changes the symbols for it)"
                )));
            }
        }
        let pattern = number_pattern::parse_style(data.patterns[index])?;
        Ok(Self {
            locale: id,
            style,
            data,
            pattern,
            affixes: Default::default(),
            currency: None,
            symbols: Default::default(),
            parse_int_only: false,
            lenient_parse: false,
            calls: Cell::new(0),
            error: Cell::new(Status::Zero),
        })
    }

    /// `new NumberFormatter($locale, NumberFormatter::PATTERN_DECIMAL,
    /// $pattern)`.
    ///
    /// # Errors
    ///
    /// As [`Self::new`], and PHP's `IntlException` for a pattern ICU does
    /// not read.
    pub fn from_pattern(locale: Option<&str>, pattern: &str) -> Result<Self, Error> {
        Self::with_pattern(locale, number_pattern::parse_style(pattern)?)
    }

    /// A formatter with a parsed pattern.
    pub(crate) fn with_pattern(locale: Option<&str>, pattern: Pattern) -> Result<Self, Error> {
        let mut formatter = Self::new(locale, Self::DECIMAL)?;
        formatter.pattern = pattern;
        Ok(formatter)
    }

    /// `getLocale()`: the ICU locale.
    pub const fn locale(&self) -> &'static str {
        self.locale
    }

    /// The style the formatter was made with.
    pub const fn style(&self) -> i32 {
        self.style
    }

    /// `getPattern()`: a pattern for the settings, as ICU writes it.
    pub fn pattern(&self) -> String {
        let mut p = self.pattern.properties.clone();
        let mut rounds =
            p.rounding_increment != 0.0 && !ignore_increment(p.rounding_increment, p.max_frac);
        if self.uses_currency() {
            // The digits are those of the currency.
            let shape = self.shape(&self.own_currency());
            (p.min_frac, p.max_frac) = (shape.min_frac, shape.max_frac);
            rounds = false;
            if let Precision::Increment {
                increment,
                min_frac,
            } = shape.precision
            {
                (p.min_frac, p.max_frac) = (min_frac, min_frac);
                p.rounding_increment = increment;
                rounds = !ignore_increment(increment, min_frac);
            }
        }
        let pattern = &self.pattern;
        let own = |index: usize, text: &str| {
            let set = self.affixes[index].as_deref().map(number_pattern::quote);
            set.unwrap_or_else(|| text.to_owned())
        };
        let (negative_prefix, negative_suffix) = pattern.negative.as_ref().map_or_else(
            || {
                (
                    format!("-{}", pattern.positive_prefix.text),
                    pattern.positive_suffix.text.clone(),
                )
            },
            |(prefix, suffix)| (prefix.text.clone(), suffix.text.clone()),
        );
        let affixes = [
            own(0, &pattern.positive_prefix.text),
            own(1, &pattern.positive_suffix.text),
            own(2, &negative_prefix),
            own(3, &negative_suffix),
        ];
        number_pattern::write(&p, affixes.each_ref().map(String::as_str), rounds)
    }

    /// `setPattern($pattern)`: `false` (PHP's) for a pattern ICU does not
    /// read, with the error code. The texts `setTextAttribute()` set, the
    /// rounding mode and a multiplier that is not a power of ten stay.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a pattern ICU reads and this port does not.
    pub fn set_pattern(&mut self, pattern: &str) -> Result<bool, Error> {
        let mut pattern = match number_pattern::parse(pattern) {
            Ok(pattern) => pattern,
            Err(PatternError::Icu(status)) => {
                self.error.set(Status::Pattern(status));
                return Ok(false);
            }
            Err(error) => return Err(error.into()),
        };
        self.error.set(Status::Zero);
        self.calls.set(0);
        let old = &self.pattern.properties;
        pattern.properties.rounding_mode = old.rounding_mode;
        pattern.properties.multiplier = old.multiplier;
        self.pattern = pattern;
        Ok(true)
    }

    /// `setAttribute($attribute, $value)`: what ICU's `DecimalFormat` does
    /// with each attribute. `false` (PHP's) for an attribute ICU does not
    /// know.
    pub fn set_attribute(&mut self, attribute: i32, value: Number) -> Result<bool, Error> {
        let float = match value {
            #[expect(clippy::cast_precision_loss, reason = "PHP's (double) cast")]
            Number::Int(i) => i as f64,
            Number::Float(f) => f,
        };
        let int = int32(value)?;
        self.calls.set(0);
        let p = &mut self.pattern.properties;
        match attribute {
            Self::PARSE_INT_ONLY => {
                self.parse_int_only = int != 0;
                return Ok(true);
            }
            Self::LENIENT_PARSE => {
                self.lenient_parse = int != 0;
                return Ok(true);
            }
            Self::GROUPING_USED => p.grouping_used = int != 0,
            Self::DECIMAL_ALWAYS_SHOWN => p.decimal_always_shown = int != 0,
            Self::MAX_INTEGER_DIGITS => set_max(&mut p.min_int, &mut p.max_int, int),
            Self::MIN_INTEGER_DIGITS => set_min(&mut p.min_int, &mut p.max_int, int),
            Self::INTEGER_DIGITS => {
                set_min(&mut p.min_int, &mut p.max_int, int);
                set_max(&mut p.min_int, &mut p.max_int, int);
            }
            Self::MAX_FRACTION_DIGITS => {
                set_max(&mut p.min_frac, &mut p.max_frac, int.min(MAX_DIGITS));
            }
            Self::MIN_FRACTION_DIGITS => {
                set_min(&mut p.min_frac, &mut p.max_frac, int.min(MAX_DIGITS));
            }
            Self::FRACTION_DIGITS => {
                set_min(&mut p.min_frac, &mut p.max_frac, int.min(MAX_DIGITS));
                set_max(&mut p.min_frac, &mut p.max_frac, int.min(MAX_DIGITS));
            }
            Self::MULTIPLIER => set_multiplier(p, int),
            Self::GROUPING_SIZE => p.grouping_size = int,
            Self::SECONDARY_GROUPING_SIZE => p.secondary_grouping_size = int,
            Self::ROUNDING_MODE => {
                if !(Self::ROUND_CEILING..=Self::ROUND_HALFUP).contains(&int) {
                    return Err(Error::Unsupported(format!("the rounding mode {int}")));
                }
                p.rounding_mode = int;
            }
            Self::ROUNDING_INCREMENT => p.rounding_increment = float,
            Self::FORMAT_WIDTH => p.format_width = int,
            Self::PADDING_POSITION => {
                if !(Self::PAD_BEFORE_PREFIX..=Self::PAD_AFTER_SUFFIX).contains(&int) {
                    return Err(Error::Unsupported(format!("the padding position {int}")));
                }
                p.pad_position = Some(int);
            }
            Self::SIGNIFICANT_DIGITS_USED => {
                let used = p.min_sig != -1 || p.max_sig != -1;
                if (int != 0) != used {
                    (p.min_sig, p.max_sig) = if int != 0 { (1, 6) } else { (-1, -1) };
                }
            }
            Self::MIN_SIGNIFICANT_DIGITS => set_min(&mut p.min_sig, &mut p.max_sig, int),
            Self::MAX_SIGNIFICANT_DIGITS => set_max(&mut p.min_sig, &mut p.max_sig, int),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// `format($num, $type)`: `None` is PHP's `false`.
    pub fn format(&self, number: Number, ty: i32) -> Result<Option<String>, Error> {
        self.error.set(Status::Zero);
        let number = match (ty, number) {
            (Self::TYPE_INT32, n) => Number::Int(i64::from(int32(n)?)),
            (Self::TYPE_INT64, Number::Int(i)) => Number::Int(i),
            (Self::TYPE_INT64, Number::Float(f)) => Number::Int(int64(f)?),
            #[expect(clippy::cast_precision_loss, reason = "PHP's (double) cast")]
            (Self::TYPE_DOUBLE, Number::Int(i)) => Number::Float(i as f64),
            (Self::TYPE_DEFAULT | Self::TYPE_DOUBLE, n) => n,
            (Self::TYPE_CURRENCY, _) => {
                return Err(Error::ValueError(
                    "NumberFormatter::format(): Argument #2 ($type) cannot be NumberFormatter::TYPE_CURRENCY constant, use NumberFormatter::formatCurrency() method instead".to_owned(),
                ));
            }
            _ => {
                return Err(Error::ValueError(
                    "NumberFormatter::format(): Argument #2 ($type) must be a NumberFormatter::TYPE_* constant".to_owned(),
                ));
            }
        };
        let currency = self.own_currency();
        self.write(number, &currency).map(Some)
    }

    /// `formatCurrency($amount, $currency)`: `None` (PHP's `false`) for a
    /// code that is not three ASCII letters (ICU takes the first three,
    /// uppercased; `""` is `XXX`).
    pub fn format_currency(&self, amount: f64, currency: &str) -> Result<Option<String>, Error> {
        self.error.set(Status::Zero);
        let code = if currency.is_empty() {
            "XXX".to_owned()
        } else {
            let code: String = currency.chars().take(3).collect();
            if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_alphabetic()) {
                return Ok(None);
            }
            code.to_ascii_uppercase()
        };
        let mut currency = self.currency_of(&code);
        currency.is_amount = true;
        currency.is_early |= self.currency.as_ref() != Some(&code);
        self.write(Number::Float(amount), &currency).map(Some)
    }

    /// The formatter's currency: the one `setTextAttribute(CURRENCY_CODE)`
    /// set, else the locale's region's.
    fn currency_code(&self) -> &str {
        match &self.currency {
            Some(code) => code,
            None if self.style == Self::CURRENCY => self.data.currency,
            None => "XXX",
        }
    }

    /// The currency `format()` writes: a pattern with a currency sign takes
    /// that of the locale's region if none is set.
    fn own_currency(&self) -> Currency<'_> {
        self.currency_of(self.currency.as_deref().unwrap_or(self.data.currency))
    }

    /// A currency's symbol, code and digits, as the formatter writes it:
    /// the symbols `setSymbol()` set win for the formatter's own currency.
    fn currency_of<'a>(&'a self, code: &'a str) -> Currency<'a> {
        let own = code == self.currency.as_deref().unwrap_or(self.data.currency);
        let custom = |index: usize| {
            if own {
                self.symbols[index].as_deref()
            } else {
                None
            }
        };
        Currency {
            code: custom(symbol::INTL_CURRENCY).unwrap_or(code),
            symbol: custom(symbol::CURRENCY).unwrap_or_else(|| self.data.currency_symbol(code)),
            digits: i32::from(number_data::currency_digits(code)),
            is_amount: self.uses_currency(),
            is_early: self.calls.get() < EARLY_CALLS,
            separators: self.data.currency_separators(code),
        }
    }

    fn symbol(&self, index: usize) -> &str {
        self.symbols[index]
            .as_deref()
            .unwrap_or(self.data.symbols[index])
    }

    /// `getErrorCode()`: the ICU error code of the last `format()`,
    /// `formatCurrency()` or `parse()` call.
    pub const fn get_error_code(&self) -> i32 {
        self.error.get().code()
    }

    /// `getErrorMessage()`.
    pub fn get_error_message(&self) -> String {
        self.error.get().message()
    }

    /// `parse($string, $type, $offset)`: `None` is PHP's `false`. The
    /// offset is in bytes (PHP 8.4.26 and later): where parsing starts,
    /// then where it stopped. Only the `DECIMAL` style with the pattern's
    /// prefixes and suffixes is written.
    ///
    /// # Errors
    ///
    /// `Error::ValueError` for a type that is not `TYPE_INT32`,
    /// `TYPE_INT64` or `TYPE_DOUBLE`, `Error::Unsupported` for another
    /// style or a formatter whose prefixes, suffixes, multiplier, padding
    /// or digits were changed.
    pub fn parse(
        &self,
        text: &str,
        ty: i32,
        offset: Option<&mut i64>,
    ) -> Result<Option<Number>, Error> {
        match ty {
            Self::TYPE_INT32 | Self::TYPE_INT64 | Self::TYPE_DOUBLE => {}
            Self::TYPE_CURRENCY => {
                return Err(Error::ValueError(
                    "NumberFormatter::parse(): Argument #2 ($type) cannot be NumberFormatter::TYPE_CURRENCY constant, use NumberFormatter::parseCurrency() method instead".to_owned(),
                ));
            }
            _ => {
                return Err(Error::ValueError(
                    "NumberFormatter::parse(): Argument #2 ($type) must be a NumberFormatter::TYPE_* constant".to_owned(),
                ));
            }
        }
        let setup = self.parse_setup()?;
        self.error.set(Status::Zero);
        let mut zero_offset = 0;
        let offset = offset.unwrap_or(&mut zero_offset);
        let start = *offset;
        let Some(start_byte) = usize::try_from(start).ok().filter(|&s| s <= text.len()) else {
            // ICU does not parse from outside the text: zero.
            return Ok(Some(if ty == Self::TYPE_DOUBLE {
                Number::Float(0.0)
            } else {
                Number::Int(0)
            }));
        };
        if !text.is_char_boundary(start_byte) {
            self.error.set(Status::InvalidChar);
            return Ok(None);
        }
        let chars: Vec<char> = text.chars().collect();
        let start_char = text[..start_byte].chars().count();
        let bytes = |n: usize| -> i64 {
            let len: usize = chars[start_char..start_char + n]
                .iter()
                .map(|c| c.len_utf8())
                .sum();
            start + i64::try_from(len).unwrap_or(i64::MAX)
        };
        let (value, end) = match number_parse::parse(&setup, &chars, start_char) {
            Ok(found) => found,
            Err(end) => {
                *offset = bytes(end);
                self.error.set(Status::Parse);
                return Ok(None);
            }
        };
        *offset = bytes(end);
        let number = self.formattable(&value, ty);
        if number.is_none() {
            self.error.set(Status::InvalidFormat);
        }
        Ok(number)
    }

    /// What ICU's `Formattable` gives for a parsed value, as the type
    /// asks: `None` for a number out of the type's range.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "C's casts, as ICU makes them"
    )]
    #[expect(clippy::cast_precision_loss, reason = "C's casts, as ICU makes them")]
    fn formattable(&self, value: &Value, ty: i32) -> Option<Number> {
        let double = match value {
            Value::NaN => {
                return Some(match ty {
                    Self::TYPE_DOUBLE => Number::Float(f64::NAN),
                    Self::TYPE_INT32 => Number::Int(i64::from(i32::MIN)),
                    _ => Number::Int(i64::MIN),
                });
            }
            Value::Infinity { negative } => {
                let inf = if *negative {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                };
                return (ty == Self::TYPE_DOUBLE).then_some(Number::Float(inf));
            }
            Value::Number(q) if q.is_zero() && q.is_negative() && !self.parse_int_only => -0.0,
            Value::Number(q) => {
                if let Some(int) = q.to_i64(false) {
                    return match ty {
                        Self::TYPE_DOUBLE => Some(Number::Float(int as f64)),
                        Self::TYPE_INT32 => {
                            i32::try_from(int).ok().map(|i| Number::Int(i64::from(i)))
                        }
                        _ => Some(Number::Int(int)),
                    };
                }
                let d = q.to_f64();
                return match ty {
                    Self::TYPE_DOUBLE => Some(Number::Float(d)),
                    Self::TYPE_INT32 => (d <= f64::from(i32::MAX) && d >= f64::from(i32::MIN))
                        .then(|| Number::Int(i64::from(d as i32))),
                    _ => {
                        if d > i64::MAX as f64 || d < i64::MIN as f64 {
                            None
                        } else if d.abs() > 9_007_199_254_740_992.0 {
                            q.to_i64(true).map(Number::Int)
                        } else {
                            Some(Number::Int(d as i64))
                        }
                    }
                };
            }
        };
        Some(match ty {
            Self::TYPE_DOUBLE => Number::Float(double),
            _ => Number::Int(0),
        })
    }

    /// The symbols and settings `parse()` reads.
    pub(crate) fn parse_setup(&self) -> Result<Setup<'_>, Error> {
        let pattern = &self.pattern;
        let p = &pattern.properties;
        if self.style != Self::DECIMAL {
            return Err(Error::Unsupported(format!(
                "parse() with the style {}",
                self.style
            )));
        }
        if self.affixes.iter().any(Option::is_some)
            || !pattern.positive_prefix.tokens.is_empty()
            || !pattern.positive_suffix.tokens.is_empty()
            || p.min_exponent != -1
            || pattern.negative.is_some()
            || p.multiplier != 1
            || p.magnitude_multiplier != 0
            || p.format_width > 0
            || self.symbols[symbol::ZERO_DIGIT].is_some()
            || self.data.digits.is_some_and(|digits| {
                let zero = digits.chars().next().map_or(0, u32::from);
                !(zero..)
                    .zip(digits.chars())
                    .all(|(code, c)| code == u32::from(c))
            })
        {
            return Err(Error::Unsupported(
                "parse() with prefixes, suffixes, a multiplier, padding or digits of its own"
                    .to_owned(),
            ));
        }
        let (g1, g2) = (p.grouping_size, p.secondary_grouping_size);
        let g1 = if g1 > 0 {
            g1
        } else if g2 > 0 {
            g2
        } else {
            g1
        };
        let g2 = if g2 > 0 { g2 } else { g1 };
        Ok(Setup {
            decimal: self.symbol(symbol::DECIMAL_SEPARATOR),
            grouping: self.symbol(symbol::GROUPING_SEPARATOR),
            minus: self.symbol(symbol::MINUS_SIGN),
            plus: self.symbol(symbol::PLUS_SIGN),
            exponent: self.symbol(symbol::EXPONENTIAL),
            nan: self.symbol(symbol::NAN),
            infinity: self.symbol(symbol::INFINITY),
            group_sizes: (p.grouping_used && g1 > 0).then_some((g1, g2)),
            integer_only: self.parse_int_only,
            lenient: self.lenient_parse,
            negative_prefix: true,
        })
    }

    /// `getAttribute($attribute)`: `None` (PHP's `false`) for an attribute
    /// ICU does not know or does not have a value for (`-1`). The digit
    /// counts are the ones ICU formats with.
    #[must_use]
    pub fn get_attribute(&self, attribute: i32) -> Option<Number> {
        let p = &self.pattern.properties;
        let int = |v: i32| Some(Number::Int(i64::from(v)));
        let flag = |b: bool| Some(Number::Int(i64::from(b)));
        let currency = self.own_currency();
        let Shape {
            precision,
            min_int,
            max_int,
            min_frac,
            max_frac,
            ..
        } = self.shape(&currency);
        // An increment ICU rounds to shows no more fraction digits than
        // its minimum; one it ignores is reported as 0.
        let (min_frac, max_frac, increment) = match precision {
            Precision::Increment {
                increment,
                min_frac,
            } => (min_frac, min_frac, increment),
            _ => (min_frac, max_frac, 0.0),
        };
        // The digits ICU rounds to, or, with an increment, those set.
        let rounds_to = p.rounding_increment == 0.0 && (p.min_sig != -1 || p.max_sig != -1);
        let significant = |digits: i32, unset: i32, least: i32| {
            let digits = if rounds_to && digits == -1 {
                unset
            } else {
                digits
            };
            (digits != -1).then(|| Number::Int(i64::from(digits.max(least).min(MAX_DIGITS))))
        };
        let value = match attribute {
            Self::PARSE_INT_ONLY => flag(self.parse_int_only),
            Self::GROUPING_USED => flag(p.grouping_used),
            Self::DECIMAL_ALWAYS_SHOWN => flag(p.decimal_always_shown),
            Self::MAX_INTEGER_DIGITS => Some(Number::Int(if max_int < 0 {
                DEFAULT_MAX_INTEGER_DIGITS
            } else {
                i64::from(max_int)
            })),
            Self::MIN_INTEGER_DIGITS | Self::INTEGER_DIGITS => int(min_int),
            Self::MAX_FRACTION_DIGITS => int(max_frac.max(min_frac)),
            Self::MIN_FRACTION_DIGITS | Self::FRACTION_DIGITS => int(min_frac),
            Self::MULTIPLIER => {
                let magnitude = u32::try_from(p.magnitude_multiplier).unwrap_or(0);
                // A multiplier set before `setPattern('0%')` hides the
                // percent sign's.
                int(if p.multiplier == 1 {
                    10_i32.pow(magnitude)
                } else {
                    p.multiplier
                })
            }
            Self::GROUPING_SIZE => int(p.grouping_size.max(0)),
            Self::SECONDARY_GROUPING_SIZE => int(p.secondary_grouping_size.max(0)),
            Self::ROUNDING_MODE => int(p.rounding_mode),
            Self::ROUNDING_INCREMENT => Some(Number::Float(increment)),
            Self::FORMAT_WIDTH => int(p.format_width),
            Self::PADDING_POSITION => int(p.pad_position.unwrap_or(Self::PAD_BEFORE_PREFIX)),
            Self::SIGNIFICANT_DIGITS_USED => flag(p.min_sig != -1 || p.max_sig != -1),
            Self::MIN_SIGNIFICANT_DIGITS => significant(p.min_sig, 1, 1),
            Self::MAX_SIGNIFICANT_DIGITS => significant(p.max_sig, MAX_DIGITS, p.min_sig.max(1)),
            Self::LENIENT_PARSE => flag(self.lenient_parse),
            _ => None,
        };
        // PHP reports ICU's -1 as false.
        value.filter(|v| *v != Number::Int(-1))
    }

    /// `getTextAttribute($attribute)`: the prefixes and suffixes (with the
    /// symbols and the formatter's currency), the padding character, the
    /// currency code; `None` (PHP's `false`) for the rule sets and an
    /// attribute ICU does not know.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a pattern with plural currency names.
    pub fn get_text_attribute(&self, attribute: i32) -> Result<Option<String>, Error> {
        let index = match attribute {
            Self::POSITIVE_PREFIX..=Self::NEGATIVE_SUFFIX => {
                usize::try_from(attribute).unwrap_or(0)
            }
            Self::PADDING_CHARACTER => {
                return Ok(Some(self.pattern.properties.pad.to_string()));
            }
            Self::CURRENCY_CODE => return Ok(Some(self.currency_code().to_owned())),
            _ => return Ok(None),
        };
        let currency = self.own_currency();
        let mut out = String::new();
        let (affix, sign) = self.affix_of(index);
        if sign {
            out.push_str(self.symbol(symbol::MINUS_SIGN));
        }
        self.affix_text(affix, &currency, &mut out)?;
        Ok(Some(out))
    }

    /// `setTextAttribute($attribute, $value)`: `false` for the rule sets
    /// and an attribute ICU does not know.
    pub fn set_text_attribute(&mut self, attribute: i32, value: &str) -> bool {
        self.calls.set(0);
        match attribute {
            Self::POSITIVE_PREFIX..=Self::NEGATIVE_SUFFIX => {
                let index = usize::try_from(attribute).unwrap_or(0);
                self.affixes[index] = Some(value.to_owned());
            }
            Self::PADDING_CHARACTER => {
                if let Some(c) = value.chars().next() {
                    self.pattern.properties.pad = c;
                }
            }
            Self::CURRENCY_CODE => {
                // ICU takes three characters, uppercased; "" is no
                // currency (XXX).
                let code = match value.chars().count() {
                    0 => "XXX".to_owned(),
                    3 => value.to_ascii_uppercase(),
                    _ => return false,
                };
                self.currency = Some(code);
            }
            _ => return false,
        }
        true
    }

    /// `getSymbol($symbol)`.
    ///
    /// # Errors
    ///
    /// `Error::Unsupported` for a symbol after
    /// `MONETARY_GROUPING_SEPARATOR_SYMBOL` (ICU's digit symbols).
    pub fn get_symbol(&self, symbol: i32) -> Result<Option<String>, Error> {
        let index = symbol_index(symbol)?;
        let text = match (index, &self.currency) {
            (symbol::CURRENCY, Some(code)) if self.symbols[index].is_none() => {
                self.data.currency_symbol(code).to_owned()
            }
            (symbol::INTL_CURRENCY, Some(code)) if self.symbols[index].is_none() => code.clone(),
            _ => self.symbol(index).to_owned(),
        };
        Ok(Some(text))
    }

    /// `setSymbol($symbol, $value)`.
    ///
    /// # Errors
    ///
    /// As [`Self::get_symbol`].
    pub fn set_symbol(&mut self, symbol: i32, value: &str) -> Result<bool, Error> {
        let index = symbol_index(symbol)?;
        self.calls.set(0);
        self.symbols[index] = Some(value.to_owned());
        Ok(true)
    }

    /// A prefix or suffix (0 to 3: positive prefix, positive suffix,
    /// negative prefix, negative suffix) and whether the minus sign goes
    /// before it (a negative prefix the pattern does not have).
    fn affix_of(&self, index: usize) -> (Affix<'_>, bool) {
        if let Some(text) = &self.affixes[index] {
            return (Affix::Literal(text), false);
        }
        let pattern = &self.pattern;
        match (index, &pattern.negative) {
            (0, _) | (2, None) => (Affix::Pattern(&pattern.positive_prefix.tokens), index == 2),
            (_, None) | (1, Some(_)) => (Affix::Pattern(&pattern.positive_suffix.tokens), false),
            (2, Some((prefix, _))) => (Affix::Pattern(&prefix.tokens), false),
            (_, Some((_, suffix))) => (Affix::Pattern(&suffix.tokens), false),
        }
    }

    /// See [`Currency::is_amount`].
    fn uses_currency(&self) -> bool {
        self.pattern.has_currency() || self.currency.is_some()
    }

    /// The precision and integer width ICU formats with
    /// (`NumberPropertyMapper::oldToNew`), and the fraction digits it
    /// reports.
    fn shape(&self, currency: &Currency<'_>) -> Shape {
        let p = &self.pattern.properties;
        let use_currency = currency.is_amount;
        let (mut min_frac, mut max_frac) = (p.min_frac, p.max_frac);
        let explicit_frac = min_frac != -1 || max_frac != -1;
        let explicit_sig = p.min_sig != -1 || p.max_sig != -1;
        if use_currency && (min_frac == -1 || max_frac == -1) {
            let digits = currency.digits;
            if min_frac == -1 && max_frac == -1 {
                (min_frac, max_frac) = (digits, digits);
            } else if min_frac == -1 {
                min_frac = max_frac.min(digits);
            } else {
                max_frac = min_frac.max(digits);
            }
        }
        let fraction = (min_frac, max_frac);
        let (mut min_int, mut max_int) = (p.min_int, p.max_int);
        if min_int == 0 && max_frac != 0 {
            min_frac = if min_frac < 0 || (min_frac == 0 && max_int == 0) {
                1
            } else {
                min_frac
            };
            max_frac = if max_frac < 0 {
                -1
            } else {
                max_frac.max(min_frac)
            };
            min_int = 0;
            max_int = if (0..=MAX_DIGITS).contains(&max_int) {
                max_int
            } else {
                -1
            };
        } else {
            min_frac = min_frac.max(0);
            max_frac = if max_frac < 0 {
                -1
            } else {
                max_frac.max(min_frac)
            };
            min_int = if min_int <= 0 || min_int > MAX_DIGITS {
                1
            } else {
                min_int
            };
            max_int = if (0..=MAX_DIGITS).contains(&max_int) {
                max_int.max(min_int)
            } else {
                -1
            };
        }
        let precision = if p.rounding_increment != 0.0 {
            if ignore_increment(p.rounding_increment, max_frac) {
                Precision::Fraction {
                    min: min_frac,
                    max: max_frac,
                }
            } else {
                Precision::Increment {
                    increment: p.rounding_increment,
                    min_frac,
                }
            }
        } else if explicit_sig {
            let min = p.min_sig.clamp(1, MAX_DIGITS);
            let max = if p.max_sig < 0 {
                MAX_DIGITS
            } else {
                p.max_sig.clamp(min, MAX_DIGITS)
            };
            Precision::Significant { min, max }
        } else if explicit_frac {
            Precision::Fraction {
                min: min_frac,
                max: max_frac,
            }
        } else if use_currency {
            Precision::Fraction {
                min: currency.digits,
                max: currency.digits,
            }
        } else {
            Precision::Fraction {
                min: 0,
                max: DEFAULT_FRACTION_DIGITS,
            }
        };
        let mut shape = Shape {
            precision,
            min_int,
            max_int,
            min_frac,
            max_frac,
            scientific: None,
        };
        if p.min_exponent != -1 {
            shape.show_exponent(p, fraction);
        }
        shape
    }

    /// Formats a number: scale, round, digits, affixes, padding. An amount
    /// (`formatCurrency()`), and a formatter with a currency code set, has
    /// the monetary separators whatever the pattern.
    fn write(&self, number: Number, currency: &Currency<'_>) -> Result<String, Error> {
        self.calls.set(self.calls.get().saturating_add(1));
        let (negative, value, min_int_shown, max_int, min_frac_shown, exponent) = match self
            .rounded(number, currency)?
        {
            Rounded::NaN => {
                return self.decorate(false, self.symbol(symbol::NAN).to_owned(), currency);
            }
            // ICU's multiplier leaves an infinity's sign.
            Rounded::Infinite { negative } => {
                return self.decorate(negative, self.symbol(symbol::INFINITY).to_owned(), currency);
            }
            Rounded::Finite {
                negative,
                value,
                min_int,
                max_int,
                min_frac,
                exponent,
            } => (negative, value, min_int, max_int, min_frac, exponent),
        };
        let separators = currency.is_amount.then(|| {
            currency.separators.unwrap_or_else(|| {
                (
                    self.symbol(symbol::MONETARY_SEPARATOR),
                    self.symbol(symbol::MONETARY_GROUPING_SEPARATOR),
                )
            })
        });
        let separators = separators.map(|(decimal, grouping)| {
            if self.pattern.properties.currency_as_decimal {
                (currency.symbol, grouping)
            } else {
                (decimal, grouping)
            }
        });
        let mut text = self.digits(&value, min_int_shown, max_int, min_frac_shown, separators);
        if let Some(exponent) = exponent {
            text.push_str(&self.exponent(exponent));
        }
        self.decorate(negative, text, currency)
    }

    /// The exponent with its symbol and its sign.
    fn exponent(&self, exponent: i32) -> String {
        let p = &self.pattern.properties;
        let mut out = self.symbol(symbol::EXPONENTIAL).to_owned();
        if exponent < 0 {
            out.push_str(self.symbol(symbol::MINUS_SIGN));
        } else if p.exponent_plus {
            out.push_str(self.symbol(symbol::PLUS_SIGN));
        }
        let digits = exponent.unsigned_abs().to_string();
        let width = usize::try_from(p.min_exponent).unwrap_or(0);
        for digit in format!("{digits:0>width$}").bytes() {
            self.push_digit(&mut out, digit - b'0');
        }
        out
    }

    /// The number that selects a plural form, as this formatter shows it: scaled
    /// and rounded, with the fraction digits it shows (ICU's
    /// `DecimalFormat::formatToDecimalQuantity()`, which `MessageFormat`
    /// selects plural forms with). `None` for NaN and the infinities,
    /// which are always `other`.
    pub(crate) fn plural_number(&self, number: Number) -> Result<Option<UnsignedDecimal>, Error> {
        if self.pattern.properties.min_exponent != -1 {
            return Err(Error::Unsupported(
                "the plural form of a number with an exponent".to_owned(),
            ));
        }
        let currency = self.own_currency();
        Ok(match self.rounded(number, &currency)? {
            Rounded::NaN | Rounded::Infinite { .. } => None,
            Rounded::Finite {
                mut value,
                min_frac,
                ..
            } => {
                value.trim_end();
                value.pad_end(position(-min_frac));
                Some(value)
            }
        })
    }

    /// The number scaled and rounded, with the integer and fraction
    /// digits to show.
    fn rounded(&self, number: Number, currency: &Currency<'_>) -> Result<Rounded, Error> {
        let p = &self.pattern.properties;
        let (negative, digits) = match number {
            Number::Float(f) if f.is_nan() => return Ok(Rounded::NaN),
            Number::Float(f) if f.is_infinite() => {
                return Ok(Rounded::Infinite { negative: f < 0.0 });
            }
            Number::Float(f) => {
                let digits = format!("{}", f.abs());
                let decimal = digits
                    .parse::<UnsignedDecimal>()
                    .map_err(|_| Error::Unsupported(format!("the number {f}")))?;
                (f.is_sign_negative(), decimal)
            }
            Number::Int(i) => (i < 0, UnsignedDecimal::from(i.unsigned_abs())),
        };
        let (negative, mut value) = scale(negative, digits, p)?;
        let shape = self.shape(currency);
        let Some(scientific) = shape.scientific else {
            let min_frac = round(&mut value, negative, &shape, p.rounding_mode)?;
            return Ok(shape.finite(negative, value, min_frac, None));
        };
        if value.is_zero() {
            let rounded = round(&mut value, negative, &shape, p.rounding_mode)?;
            let min_frac = match shape.precision {
                Precision::Significant { min, .. } if scientific.all_digits => {
                    (min - scientific.interval).max(0)
                }
                _ => rounded,
            };
            return Ok(shape.finite(negative, value, min_frac, Some(0)));
        }
        // A number that rounds up to the next power of ten (999.9) can have
        // another exponent.
        let magnitude = i32::from(value.nonzero_magnitude_start());
        let mut multiplier = scientific.multiplier(magnitude);
        value.multiply_pow10(position(multiplier));
        let mut min_frac = round(&mut value, negative, &shape, p.rounding_mode)?;
        if !value.is_zero() && i32::from(value.nonzero_magnitude_start()) != magnitude + multiplier
        {
            let next = scientific.multiplier(magnitude + 1);
            if next != multiplier {
                value.multiply_pow10(position(next - multiplier));
                min_frac = round(&mut value, negative, &shape, p.rounding_mode)?;
                multiplier = next;
            }
        }
        Ok(shape.finite(negative, value, min_frac, Some(-multiplier)))
    }

    /// Writes a digit. A zero digit set to a digit zero brings the nine
    /// digits after it; any other text replaces the zero only.
    fn push_digit(&self, out: &mut String, digit: u8) {
        if digit == 0 {
            out.push_str(self.symbol(symbol::ZERO_DIGIT));
            return;
        }
        let own_zero = self.symbols[symbol::ZERO_DIGIT]
            .as_deref()
            .and_then(digit_zero);
        let zero = own_zero
            .or_else(|| self.data.symbols[symbol::ZERO_DIGIT].chars().next())
            .map_or_else(|| u32::from('0'), u32::from);
        // The digits of a numbering system need not follow each other
        // (hanidec).
        let system = self.data.digits.filter(|_| own_zero.is_none());
        out.push(
            system
                .and_then(|digits| digits.chars().nth(usize::from(digit)))
                .or_else(|| char::from_u32(zero + u32::from(digit)))
                .unwrap_or('0'),
        );
    }

    /// The digits of a rounded number, grouped, with the decimal
    /// separator.
    fn digits(
        &self,
        value: &UnsignedDecimal,
        min_int: i32,
        max_int: i32,
        min_frac: i32,
        separators: Option<(&str, &str)>,
    ) -> String {
        let p = &self.pattern.properties;
        let (high, low) = if value.is_zero() {
            (-1, 0)
        } else {
            (
                i32::from(value.nonzero_magnitude_start()),
                i32::from(value.nonzero_magnitude_end()),
            )
        };
        let mut high = if max_int >= 0 {
            high.min(max_int - 1)
        } else {
            high
        };
        while high >= 0 && value.digit_at(position(high)) == 0 {
            high -= 1;
        }
        let high = high.max(min_int - 1);
        let low = low.min(0).min(-min_frac);
        let mut out = String::new();
        let digit = |out: &mut String, magnitude: i32| {
            self.push_digit(out, value.digit_at(position(magnitude)));
        };
        let (decimal, grouping) = separators.unwrap_or_else(|| {
            (
                self.symbol(symbol::DECIMAL_SEPARATOR),
                self.symbol(symbol::GROUPING_SEPARATOR),
            )
        });
        let (grouping1, grouping2) = {
            let (g1, g2) = (p.grouping_size, p.secondary_grouping_size);
            let g1 = if g1 > 0 {
                g1
            } else if g2 > 0 {
                g2
            } else {
                g1
            };
            (g1, if g2 > 0 { g2 } else { g1 })
        };
        for magnitude in (0..=high).rev() {
            digit(&mut out, magnitude);
            // ICU's Grouper::groupAtPosition: a separator before the
            // digit at this position, written from the right.
            if p.grouping_used && grouping1 > 0 && magnitude > 0 {
                let place = magnitude - grouping1;
                if place >= 0 && place % grouping2 == 0 {
                    out.push_str(grouping);
                }
            }
        }
        if low < 0 || p.decimal_always_shown {
            out.push_str(decimal);
        }
        for magnitude in (low..0).rev() {
            digit(&mut out, magnitude);
        }
        if out.is_empty() {
            self.push_digit(&mut out, 0);
        }
        out
    }

    /// The number with its prefix and suffix, the currency spacing and
    /// the padding. A formatter's first two numbers are padded as if there
    /// were no currency spacing, so that the padding can be inside the
    /// suffix; for the numbers after them, ICU looks one place too far to
    /// the left for the space before the suffix when it wrote one after
    /// the prefix.
    fn decorate(
        &self,
        negative: bool,
        number: String,
        currency: &Currency<'_>,
    ) -> Result<String, Error> {
        let (prefix, sign) = self.affix_of(if negative { 2 } else { 0 });
        let (suffix, _) = self.affix_of(if negative { 3 } else { 1 });
        let mut prefix_text = String::new();
        if sign {
            prefix_text.push_str(self.symbol(symbol::MINUS_SIGN));
        }
        let prefix_currency = self.affix_text(prefix, currency, &mut prefix_text)?;
        let mut suffix_text = String::new();
        let suffix_currency = self.affix_text(suffix, currency, &mut suffix_text)?;
        let prefix_ends_in_currency = matches!(
            prefix,
            Affix::Pattern(tokens) if matches!(tokens.last(), Some(Token::Currency(_)))
        );
        let suffix_starts_with_currency = matches!(
            suffix,
            Affix::Pattern(tokens) if matches!(tokens.first(), Some(Token::Currency(_)))
        );
        let p = &self.pattern.properties;
        let count = |s: &str| i32::try_from(s.chars().count()).unwrap_or(i32::MAX);
        let padding = if p.format_width > 0 {
            p.format_width - count(&prefix_text) - count(&suffix_text) - count(&number)
        } else {
            0
        };
        let prefix_length = prefix_text.chars().count();
        let pad =
            |n: i32| iter::repeat_n(p.pad, usize::try_from(n).unwrap_or(0)).collect::<String>();
        let position = p.pad_position.unwrap_or(Self::PAD_BEFORE_PREFIX);
        let mut number = number;
        if padding > 0 && position == Self::PAD_AFTER_PREFIX {
            number.insert_str(0, &pad(padding));
        } else if padding > 0 && position == Self::PAD_BEFORE_SUFFIX {
            number.push_str(&pad(padding));
        }
        if prefix_ends_in_currency
            && let Some(symbol) = prefix_currency
            && spacing(symbol.chars().last(), number.chars().next())
        {
            prefix_text.push('\u{a0}');
        }
        let mut spaces = usize::from(prefix_text.chars().count() > prefix_length);
        let mut before_suffix = number.chars().rev();
        if spaces > 0 && !currency.is_early {
            before_suffix.next();
        }
        if suffix_starts_with_currency
            && let Some(symbol) = suffix_currency
            && spacing(symbol.chars().next(), before_suffix.next())
        {
            suffix_text.insert(0, '\u{a0}');
            spaces += 1;
        }
        let mut out = String::new();
        if padding > 0 && position == Self::PAD_BEFORE_PREFIX {
            out.push_str(&pad(padding));
        }
        out.push_str(&prefix_text);
        out.push_str(&number);
        out.push_str(&suffix_text);
        if padding > 0 && position == Self::PAD_AFTER_SUFFIX {
            let spaces = if currency.is_early { spaces } else { 0 };
            let at: usize = out.chars().rev().take(spaces).map(char::len_utf8).sum();
            out.insert_str(out.len() - at, &pad(padding));
        }
        Ok(out)
    }

    /// Writes an affix; returns the text of its last currency sign.
    fn affix_text<'a>(
        &self,
        affix: Affix<'_>,
        currency: &Currency<'a>,
        out: &mut String,
    ) -> Result<Option<&'a str>, Error> {
        let tokens = match affix {
            // ICU quotes the signs of a prefix or suffix set as text, but
            // not `~` (`AffixUtils::escape()`): it is the approximately
            // sign.
            Affix::Literal(text) => {
                for c in text.chars() {
                    if c == '~' {
                        out.push_str(self.data.approximately);
                    } else {
                        out.push(c);
                    }
                }
                return Ok(None);
            }
            Affix::Pattern(tokens) => tokens,
        };
        let mut last = None;
        for token in tokens {
            match token {
                Token::Literal(c) => out.push(*c),
                Token::Percent => out.push_str(self.symbol(symbol::PERCENT)),
                Token::Permill => out.push_str(self.symbol(symbol::PERMILL)),
                Token::Minus => out.push_str(self.symbol(symbol::MINUS_SIGN)),
                Token::Plus => out.push_str(self.symbol(symbol::PLUS_SIGN)),
                Token::Approximately => out.push_str(self.data.approximately),
                Token::Currency(1) => {
                    out.push_str(currency.symbol);
                    last = Some(currency.symbol);
                }
                Token::Currency(2) => {
                    out.push_str(currency.code);
                    last = Some(currency.code);
                }
                Token::Currency(n) => {
                    return Err(Error::Unsupported(format!(
                        "{n} currency signs in a pattern (plural currency names)"
                    )));
                }
            }
        }
        Ok(last)
    }
}

/// Rounds a number to the precision; returns the fraction digits to show
/// at least.
fn round(
    value: &mut UnsignedDecimal,
    negative: bool,
    shape: &Shape,
    mode: i32,
) -> Result<i32, Error> {
    let mode = rounding_mode(mode, negative);
    Ok(match shape.precision {
        Precision::Fraction { min, max } => {
            if max >= 0 {
                value.round_with_mode_and_increment(
                    position(-max),
                    mode,
                    RoundingIncrement::MultiplesOf1,
                );
            }
            min
        }
        Precision::Significant { min, max } => {
            let magnitude = |value: &UnsignedDecimal| {
                if value.is_zero() {
                    0
                } else {
                    i32::from(value.nonzero_magnitude_start())
                }
            };
            if !value.is_zero() {
                value.round_with_mode_and_increment(
                    position(magnitude(value) - max + 1),
                    mode,
                    RoundingIncrement::MultiplesOf1,
                );
            }
            (min - magnitude(value) - 1).max(0)
        }
        Precision::Increment {
            increment,
            min_frac,
        } => {
            let (step, low) = increment_parts(increment)?;
            *value = round_to_step(value, step, low, mode)
                .ok_or_else(|| Error::Unsupported(format!("the number {value}")))?;
            min_frac
        }
    })
}

impl Shape {
    /// A rounded number with the digits to show.
    fn finite(
        &self,
        negative: bool,
        value: UnsignedDecimal,
        min_frac: i32,
        exponent: Option<i32>,
    ) -> Rounded {
        // Zero with significant digits has an integer digit.
        let is_shown_zero = value.is_zero()
            && matches!(self.precision, Precision::Significant { .. })
            && !self.scientific.is_some_and(|s| s.all_digits);
        Rounded::Finite {
            negative,
            value,
            min_int: self.min_int.max(i32::from(is_shown_zero)),
            max_int: self.max_int,
            min_frac,
            exponent,
        }
    }

    /// The integer digits and the precision of a number with an exponent.
    const fn show_exponent(&mut self, p: &Properties, (min_frac, max_frac): (i32, i32)) {
        if self.max_int > MAX_SCIENTIFIC_INT {
            self.max_int = self.min_int;
        } else if self.max_int > self.min_int && self.min_int > 1 {
            self.min_int = 1;
        }
        self.scientific = Some(Scientific {
            interval: self.max_int,
            all_digits: self.max_int == self.min_int,
        });
        if min_frac == -1 || !matches!(self.precision, Precision::Fraction { .. }) {
            return;
        }
        // The fraction digits of the pattern count significant digits.
        let min_int = if p.max_int > p.min_int && p.min_int > 1 {
            1
        } else {
            p.min_int
        };
        self.precision = if p.min_int == 0 && max_frac == 0 {
            // `#E0`: all the digits.
            Precision::Fraction { min: 0, max: -1 }
        } else if p.min_int == 0 && min_frac == 0 {
            // `#.##E0`
            Precision::Significant {
                min: 1,
                max: max_frac + 1,
            }
        } else {
            Precision::Significant {
                min: min_int + min_frac,
                max: p.min_int + max_frac,
            }
        };
    }
}

/// See [`Currency::is_early`].
const EARLY_CALLS: u32 = 2;

/// The most fraction digits of an empty pattern.
const DEFAULT_FRACTION_DIGITS: i32 = 6;

/// The most integer digits a number with an exponent has.
const MAX_SCIENTIFIC_INT: i32 = 8;

/// The index of a `*_SYMBOL` constant.
fn symbol_index(symbol: i32) -> Result<usize, Error> {
    usize::try_from(symbol)
        .ok()
        .filter(|&i| i < SYMBOLS)
        .ok_or_else(|| Error::Unsupported(format!("the symbol {symbol}")))
}

/// ICU's currency spacing (CLDR's `currencySpacing`, the same in every
/// locale): a no-break space between a currency symbol whose letter next
/// to the number is not a symbol or a space, and a digit.
fn spacing(symbol_side: Option<char>, number_side: Option<char>) -> bool {
    let category = CodePointMapData::<GeneralCategory>::new();
    let symbol_ok = symbol_side.is_some_and(|c| {
        !matches!(
            category.get(c),
            GeneralCategory::MathSymbol
                | GeneralCategory::CurrencySymbol
                | GeneralCategory::ModifierSymbol
                | GeneralCategory::OtherSymbol
                | GeneralCategory::SpaceSeparator
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        )
    });
    symbol_ok && number_side.is_some_and(|c| category.get(c) == GeneralCategory::DecimalNumber)
}

/// `setMinimum*Digits()`: a minimum above the maximum raises it.
const fn set_min(min: &mut i32, max: &mut i32, value: i32) {
    if *max >= 0 && *max < value {
        *max = value;
    }
    *min = value;
}

/// `setMaximum*Digits()`: a maximum below the minimum lowers it.
const fn set_max(min: &mut i32, max: &mut i32, value: i32) {
    if *min >= 0 && *min > value {
        *min = value;
    }
    *max = value;
}

/// `setMultiplier()`: a power of ten replaces the pattern's (`%`), 0 is 1.
const fn set_multiplier(p: &mut Properties, multiplier: i32) {
    let multiplier = if multiplier == 0 { 1 } else { multiplier };
    let mut power = 0;
    let mut value = multiplier;
    while value != 1 {
        if value % 10 != 0 {
            power = -1;
            break;
        }
        power += 1;
        value /= 10;
    }
    if power >= 0 {
        p.magnitude_multiplier = power;
        p.multiplier = 1;
    } else {
        p.magnitude_multiplier = 0;
        p.multiplier = multiplier;
    }
}

/// The text of a zero digit symbol if it is one character, a digit
/// whose value is 0 (Unicode's decimal digits come in runs of ten from
/// a zero).
fn digit_zero(text: &str) -> Option<char> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    let category = CodePointMapData::<GeneralCategory>::new();
    let is_digit = |u: u32| {
        char::from_u32(u).is_some_and(|c| category.get(c) == GeneralCategory::DecimalNumber)
    };
    let code = u32::from(c);
    if !is_digit(code) {
        return None;
    }
    let mut start = code;
    while start > 0 && is_digit(start - 1) {
        start -= 1;
    }
    ((code - start) % 10 == 0).then_some(c)
}

/// The digits of a number down to a magnitude.
fn digits_from(value: &UnsignedDecimal, low: i16) -> Vec<u8> {
    (low..=value.nonzero_magnitude_start())
        .rev()
        .map(|magnitude| value.digit_at(magnitude))
        .collect()
}

/// The number whose last digit is at a magnitude.
fn decimal(digits: &[u8], low: i16) -> Option<UnsignedDecimal> {
    let digits: Vec<u8> = digits.iter().map(|digit| digit + b'0').collect();
    let mut value = UnsignedDecimal::try_from_utf8(&digits).ok()?;
    value.multiply_pow10(low);
    Some(value)
}

fn multiply(digits: &[u8], factor: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut carry = 0_u128;
    let mut digits = digits.iter().rev();
    loop {
        match digits.next() {
            Some(&digit) => carry += u128::from(digit) * u128::from(factor),
            None if carry == 0 => break,
            None => {}
        }
        out.push(u8::try_from(carry % 10).unwrap_or(0));
        carry /= 10;
    }
    if out.is_empty() {
        out.push(0);
    }
    out.reverse();
    out
}

/// Rounds a number to a multiple of `step` times a power of ten.
fn round_to_step(
    value: &UnsignedDecimal,
    step: u64,
    low: i16,
    mode: UnsignedRoundingMode,
) -> Option<UnsignedDecimal> {
    // The quotient, and what is left of the number.
    let mut quotient = Vec::new();
    let mut rest = 0_u128;
    for digit in digits_from(value, low) {
        rest = rest * 10 + u128::from(digit);
        quotient.push(u8::try_from(rest / u128::from(step)).unwrap_or(0));
        rest %= u128::from(step);
    }
    let end = value.nonzero_magnitude_end();
    let has_more = !value.is_zero() && end < low;
    let half = match i128::from(step) - 2 * i128::try_from(rest).ok()? {
        // The digits after `low` decide.
        0 if has_more => Ordering::Greater,
        1 if has_more => value.digit_at(low - 1).cmp(&5).then((low - 1).cmp(&end)),
        missing => 0.cmp(&missing),
    };
    let is_odd = quotient.last().is_some_and(|digit| digit % 2 == 1);
    let rounds_up = match mode {
        UnsignedRoundingMode::Expand => rest > 0 || has_more,
        UnsignedRoundingMode::HalfExpand => half.is_ge(),
        UnsignedRoundingMode::HalfTrunc => half.is_gt(),
        UnsignedRoundingMode::HalfEven => half.is_gt() || half.is_eq() && is_odd,
        _ => false,
    };
    let mut digits = multiply(&quotient, step);
    if rounds_up {
        // One step more.
        let mut carry = u128::from(step);
        let missing = step.to_string().len().saturating_sub(digits.len()) + 1;
        digits.splice(0..0, iter::repeat_n(0, missing));
        for digit in digits.iter_mut().rev() {
            carry += u128::from(*digit);
            *digit = u8::try_from(carry % 10).unwrap_or(0);
            carry /= 10;
        }
    }
    decimal(&digits, low)
}

/// Multiplies by the multipliers (`%` is 100); zero keeps its sign.
fn scale(
    negative: bool,
    mut value: UnsignedDecimal,
    p: &Properties,
) -> Result<(bool, UnsignedDecimal), Error> {
    if value.is_zero() {
        return Ok((negative, value));
    }
    value.multiply_pow10(position(p.magnitude_multiplier));
    if p.multiplier == 1 {
        return Ok((negative, value));
    }
    let negative = negative != (p.multiplier < 0);
    let low = value.nonzero_magnitude_end();
    let digits = multiply(
        &digits_from(&value, low),
        u64::from(p.multiplier.unsigned_abs()),
    );
    let value = decimal(&digits, low)
        .ok_or_else(|| Error::Unsupported(format!("the multiplier {}", p.multiplier)))?;
    Ok((negative, value))
}

/// ICU's rounding mode for the magnitude of a number of this sign.
const fn rounding_mode(mode: i32, negative: bool) -> UnsignedRoundingMode {
    match (mode, negative) {
        (NumberFormatter::ROUND_CEILING, false)
        | (NumberFormatter::ROUND_FLOOR, true)
        | (NumberFormatter::ROUND_UP, _) => UnsignedRoundingMode::Expand,
        (
            NumberFormatter::ROUND_CEILING
            | NumberFormatter::ROUND_FLOOR
            | NumberFormatter::ROUND_DOWN,
            _,
        ) => UnsignedRoundingMode::Trunc,
        (NumberFormatter::ROUND_HALFDOWN, _) => UnsignedRoundingMode::HalfTrunc,
        (NumberFormatter::ROUND_HALFUP, _) => UnsignedRoundingMode::HalfExpand,
        _ => UnsignedRoundingMode::HalfEven,
    }
}

/// ICU ignores an increment below half of the last fraction digit
/// (`PatternStringUtils::ignoreRoundingIncrement`).
fn ignore_increment(increment: f64, max_frac: i32) -> bool {
    if max_frac < 0 {
        return false;
    }
    let mut increment = increment * 2.0;
    let mut frac = 0;
    while frac <= max_frac && increment <= 1.0 {
        frac += 1;
        increment *= 10.0;
    }
    frac > max_frac
}

/// An increment as a step and the magnitude of its last digit.
fn increment_parts(increment: f64) -> Result<(u64, i16), Error> {
    let unsupported = || Error::Unsupported(format!("the rounding increment {increment}"));
    if increment <= 0.0 || !increment.is_finite() {
        return Err(unsupported());
    }
    let decimal = format!("{increment}")
        .parse::<UnsignedDecimal>()
        .map_err(|_| unsupported())?;
    let low = decimal.nonzero_magnitude_end();
    let step = digits_from(&decimal, low)
        .into_iter()
        .fold(0, |step, digit| step * 10 + u64::from(digit));
    Ok((step, low))
}

/// A magnitude as `fixed_decimal`'s position (magnitudes stay far inside
/// `i16`: floats have at most 309 integer and 1074 fraction digits).
fn position(magnitude: i32) -> i16 {
    i16::try_from(magnitude.clamp(i32::from(i16::MIN), i32::from(i16::MAX))).unwrap_or(0)
}

/// PHP's conversion to an `int32_t` (`(int32_t)` of the long): wraps.
fn int32(value: Number) -> Result<i32, Error> {
    let long = match value {
        Number::Int(i) => i,
        Number::Float(f) => int64(f)?,
    };
    #[expect(clippy::cast_possible_truncation, reason = "C's (int32_t) cast wraps")]
    Ok(long as i32)
}

/// PHP's conversion of a float to an int, for the floats that fit; the
/// others are refused.
fn int64(f: f64) -> Result<i64, Error> {
    #[expect(clippy::cast_precision_loss, reason = "the bounds of i64 as floats")]
    let fits = f.is_finite() && f >= i64::MIN as f64 && f < i64::MAX as f64;
    if !fits {
        return Err(Error::Unsupported(format!(
            "the float {f} as an integer (out of range)"
        )));
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "in range: truncates as PHP does"
    )]
    Ok(f as i64)
}
