//! `NumberFormatter`: `new NumberFormatter($locale, $style)`, `format()`,
//! `formatCurrency()`, `parse()` (`number_parse.rs`), the getters and the
//! setters of the attributes, the text attributes and the symbols,
//! `getErrorCode()` and `getErrorMessage()`.
//!
//! The numbers are exact decimals (`fixed_decimal`): a float is its
//! shortest round-trip decimal, as ICU takes it, and rounds as ICU rounds
//! it (`ROUND_HALFEVEN` by default).
//!
//! Upstream: none (PHP's ext/intl)

use std::cell::Cell;
use std::iter;

use fixed_decimal::{RoundingIncrement, UnsignedDecimal, UnsignedRoundingMode};
use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;

use crate::intl;
use crate::intl_format::number_data::{self, Locale, SYMBOLS};
use crate::intl_format::number_parse::{self, Setup, Value};
use crate::intl_format::number_pattern::{self, Pattern, Properties, Token};
use crate::intl_format::{Error, date_patterns};

/// A number `format()` takes: PHP's `int|float`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    Int(i64),
    Float(f64),
}

/// `NumberFormatter`.
#[derive(Debug, Clone)]
#[expect(clippy::struct_excessive_bools, reason = "ICU's parse flags")]
pub struct NumberFormatter {
    locale: &'static str,
    style: i32,
    data: Locale,
    pattern: Pattern,
    /// The style's pattern, while no attribute changed it.
    pattern_text: Option<&'static str>,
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
    },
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
}

impl Status {
    const fn code(self) -> i32 {
        match self {
            Self::Zero => 0,
            Self::InvalidFormat => 3,
            Self::Parse => 9,
            Self::InvalidChar => 10,
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::Zero => "U_ZERO_ERROR",
            Self::InvalidFormat => "Number parsing failed: U_INVALID_FORMAT_ERROR",
            Self::Parse => "Number parsing failed: U_PARSE_ERROR",
            Self::InvalidChar => "Invalid UTF-8 offset: U_INVALID_CHAR_FOUND",
        }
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
struct Currency<'a> {
    code: &'a str,
    symbol: &'a str,
    digits: i32,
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
    /// `Locale::getDefault()`. The `DECIMAL`, `PERCENT` and `CURRENCY`
    /// styles are written; the others ICU knows are refused.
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
            Self::SCIENTIFIC => {
                return Err(Error::Unsupported("the SCIENTIFIC style".to_owned()));
            }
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
        let pattern_text = data.patterns[index];
        let pattern = number_pattern::parse(pattern_text)?;
        Ok(Self {
            locale: id,
            style,
            data,
            pattern,
            pattern_text: Some(pattern_text),
            affixes: Default::default(),
            currency: None,
            symbols: Default::default(),
            parse_int_only: false,
            lenient_parse: false,
            error: Cell::new(Status::Zero),
        })
    }

    /// A `DECIMAL` formatter whose pattern is `pattern` (ICU's
    /// `DecimalFormat::applyPattern()`: the locale's symbols stay), as
    /// `MessageFormatter` makes for `{0,number,#,##0.00}`.
    pub(crate) fn with_pattern(locale: Option<&str>, pattern: &str) -> Result<Self, Error> {
        let mut formatter = Self::new(locale, Self::DECIMAL)?;
        formatter.pattern = number_pattern::parse(pattern)?;
        formatter.pattern_text = None;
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

    /// `getPattern()`: the style's pattern. After `setAttribute()` ICU
    /// writes a new pattern, which this port does not.
    pub fn pattern(&self) -> Result<&'static str, Error> {
        self.pattern_text
            .ok_or_else(|| Error::Unsupported("getPattern() after setAttribute()".to_owned()))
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
        self.pattern_text = None;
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
        let currency = self.currency_of(self.currency_code());
        self.write(number, &currency, false).map(Some)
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
        let currency = self.currency_of(&code);
        self.write(Number::Float(amount), &currency, true).map(Some)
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

    /// A currency's symbol, code and digits, as the formatter writes it:
    /// the symbols `setSymbol()` set win for the formatter's own currency.
    fn currency_of<'a>(&'a self, code: &'a str) -> Currency<'a> {
        let own = code == self.currency_code();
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
    pub const fn get_error_message(&self) -> &'static str {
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
            || !pattern.positive_prefix.is_empty()
            || !pattern.positive_suffix.is_empty()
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
        let currency = self.currency_of(self.currency_code());
        let (precision, min_int, max_int, min_frac, max_frac) = self.precision(&currency);
        // An increment ICU rounds to shows no more fraction digits than
        // its minimum; one it ignores is reported as 0.
        let (min_frac, max_frac, increment) = match precision {
            Precision::Increment {
                increment,
                min_frac,
            } => (min_frac, min_frac, increment),
            _ => (min_frac, max_frac, 0.0),
        };
        let significant = (p.min_sig != -1 || p.max_sig != -1).then(|| {
            let min = p.min_sig.clamp(1, MAX_DIGITS);
            let max = if p.max_sig < 0 {
                MAX_DIGITS
            } else {
                p.max_sig.clamp(min, MAX_DIGITS)
            };
            (min, max)
        });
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
            Self::MAX_FRACTION_DIGITS => int(max_frac),
            Self::MIN_FRACTION_DIGITS | Self::FRACTION_DIGITS => int(min_frac),
            Self::MULTIPLIER => {
                let mut m = i64::from(p.multiplier);
                for _ in 0..p.magnitude_multiplier {
                    m *= 10;
                }
                Some(Number::Int(m))
            }
            Self::GROUPING_SIZE => int(p.grouping_size.max(0)),
            Self::SECONDARY_GROUPING_SIZE => int(p.secondary_grouping_size.max(0)),
            Self::ROUNDING_MODE => int(p.rounding_mode),
            Self::ROUNDING_INCREMENT => Some(Number::Float(increment)),
            Self::FORMAT_WIDTH => int(p.format_width),
            Self::PADDING_POSITION => int(p.pad_position.unwrap_or(Self::PAD_BEFORE_PREFIX)),
            Self::SIGNIFICANT_DIGITS_USED => flag(p.min_sig != -1 || p.max_sig != -1),
            Self::MIN_SIGNIFICANT_DIGITS => significant.and_then(|(min, _)| int(min)),
            Self::MAX_SIGNIFICANT_DIGITS => significant.and_then(|(_, max)| int(max)),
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
        let currency = self.currency_of(self.currency_code());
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
        self.pattern_text = None;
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
            (0, _) | (2, None) => (Affix::Pattern(&pattern.positive_prefix), index == 2),
            (_, None) | (1, Some(_)) => (Affix::Pattern(&pattern.positive_suffix), false),
            (2, Some((prefix, _))) => (Affix::Pattern(prefix), false),
            (_, Some((_, suffix))) => (Affix::Pattern(suffix), false),
        }
    }

    /// Whether the number is an amount of money: the pattern has a
    /// currency sign (prefixes and suffixes set as text do not change it).
    fn has_currency(&self) -> bool {
        let pattern = &self.pattern;
        let currency = |tokens: &[Token]| tokens.iter().any(|t| matches!(t, Token::Currency(_)));
        currency(&pattern.positive_prefix)
            || currency(&pattern.positive_suffix)
            || pattern
                .negative
                .as_ref()
                .is_some_and(|(p, s)| currency(p) || currency(s))
    }

    /// The precision and integer width ICU formats with
    /// (`NumberPropertyMapper::oldToNew`), and the fraction digits it
    /// reports.
    fn precision(&self, currency: &Currency<'_>) -> (Precision, i32, i32, i32, i32) {
        let p = &self.pattern.properties;
        // A currency set as text makes it an amount of money too
        // (`NumberPropertyMapper`'s `useCurrency`).
        let use_currency = self.has_currency() || self.currency.is_some();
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
        } else if explicit_frac || !use_currency {
            Precision::Fraction {
                min: min_frac,
                max: max_frac,
            }
        } else {
            Precision::Fraction {
                min: currency.digits,
                max: currency.digits,
            }
        };
        (precision, min_int, max_int, min_frac, max_frac)
    }

    /// Formats a number: scale, round, digits, affixes, padding. An amount
    /// (`formatCurrency()`), and a formatter with a currency code set, has
    /// the monetary separators whatever the pattern.
    fn write(
        &self,
        number: Number,
        currency: &Currency<'_>,
        amount: bool,
    ) -> Result<String, Error> {
        let (negative, value, min_int_shown, max_int, min_frac_shown) = match self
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
            } => (negative, value, min_int, max_int, min_frac),
        };
        // A currency set as text makes it an amount of money too
        // (`NumberPropertyMapper`'s `useCurrency`).
        let use_currency = self.has_currency() || self.currency.is_some();
        let separators = (use_currency || amount).then(|| {
            currency.separators.unwrap_or_else(|| {
                (
                    self.symbol(symbol::MONETARY_SEPARATOR),
                    self.symbol(symbol::MONETARY_GROUPING_SEPARATOR),
                )
            })
        });
        let text = self.digits(&value, min_int_shown, max_int, min_frac_shown, separators);
        self.decorate(negative, text, currency)
    }

    /// The number that selects a plural form, as this formatter shows it: scaled
    /// and rounded, with the fraction digits it shows (ICU's
    /// `DecimalFormat::formatToDecimalQuantity()`, which `MessageFormat`
    /// selects plural forms with). `None` for NaN and the infinities,
    /// which are always `other`.
    pub(crate) fn plural_number(&self, number: Number) -> Result<Option<UnsignedDecimal>, Error> {
        let currency = self.currency_of(self.currency_code());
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
        let (precision, min_int, max_int, _, _) = self.precision(currency);
        let mode = |negative: bool| rounding_mode(p.rounding_mode, negative);
        let min_frac_shown;
        let mut min_int_shown = min_int;
        match precision {
            Precision::Fraction { min, max } => {
                if max >= 0 {
                    value.round_with_mode_and_increment(
                        position(-max),
                        mode(negative),
                        RoundingIncrement::MultiplesOf1,
                    );
                }
                min_frac_shown = min;
            }
            Precision::Significant { min, max } => {
                if !value.is_zero() {
                    let magnitude = i32::from(value.nonzero_magnitude_start());
                    value.round_with_mode_and_increment(
                        position(magnitude - max + 1),
                        mode(negative),
                        RoundingIncrement::MultiplesOf1,
                    );
                }
                let magnitude = if value.is_zero() {
                    0
                } else {
                    i32::from(value.nonzero_magnitude_start())
                };
                min_frac_shown = (min - magnitude - 1).max(0);
                if value.is_zero() {
                    min_int_shown = min_int_shown.max(1);
                }
            }
            Precision::Increment {
                increment,
                min_frac,
            } => {
                let (magnitude, step) = increment_parts(increment)?;
                value.round_with_mode_and_increment(position(magnitude), mode(negative), step);
                min_frac_shown = min_frac;
            }
        }
        Ok(Rounded::Finite {
            negative,
            value,
            min_int: min_int_shown,
            max_int,
            min_frac: min_frac_shown,
        })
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
        // A zero digit set to a digit zero brings the nine digits after
        // it; any other text replaces the zero only.
        let zero_text = self.symbol(symbol::ZERO_DIGIT);
        let own_zero = self.symbols[symbol::ZERO_DIGIT]
            .as_deref()
            .and_then(digit_zero);
        let zero = own_zero
            .or_else(|| self.data.symbols[symbol::ZERO_DIGIT].chars().next())
            .map_or_else(|| u32::from('0'), u32::from);
        // The digits of a numbering system need not follow each other
        // (hanidec).
        let system = self.data.digits.filter(|_| own_zero.is_none());
        let mut out = String::new();
        let digit = |out: &mut String, magnitude: i32| match value.digit_at(position(magnitude)) {
            0 => out.push_str(zero_text),
            d => out.push(
                system
                    .and_then(|digits| digits.chars().nth(usize::from(d)))
                    .or_else(|| char::from_u32(zero + u32::from(d)))
                    .unwrap_or('0'),
            ),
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
            digit(&mut out, 0);
        }
        out
    }

    /// The number with its prefix and suffix, the currency spacing and
    /// the padding.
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
        if suffix_starts_with_currency
            && let Some(symbol) = suffix_currency
            && spacing(symbol.chars().next(), number.chars().last())
        {
            suffix_text.insert(0, '\u{a0}');
        }
        let mut out = String::new();
        if padding > 0 && position == Self::PAD_BEFORE_PREFIX {
            out.push_str(&pad(padding));
        }
        out.push_str(&prefix_text);
        out.push_str(&number);
        out.push_str(&suffix_text);
        if padding > 0 && position == Self::PAD_AFTER_SUFFIX {
            out.push_str(&pad(padding));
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
    let text = value.to_string();
    let (int, frac) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u32> = int
        .chars()
        .chain(frac.chars())
        .filter_map(|c| c.to_digit(10))
        .collect();
    let factor = p.multiplier.unsigned_abs();
    let mut carry: u64 = 0;
    for d in digits.iter_mut().rev() {
        let product = u64::from(*d) * u64::from(factor) + carry;
        *d = u32::try_from(product % 10).unwrap_or(0);
        carry = product / 10;
    }
    let mut head = Vec::new();
    while carry > 0 {
        head.push(u32::try_from(carry % 10).unwrap_or(0));
        carry /= 10;
    }
    head.reverse();
    head.extend(digits);
    let split = head.len() - frac.len();
    let mut out: String = head[..split]
        .iter()
        .filter_map(|d| char::from_digit(*d, 10))
        .collect();
    if !frac.is_empty() {
        out.push('.');
        out.extend(
            head[split..]
                .iter()
                .filter_map(|d| char::from_digit(*d, 10)),
        );
    }
    let value = out
        .parse::<UnsignedDecimal>()
        .map_err(|_| Error::Unsupported(format!("the multiplier {}", p.multiplier)))?;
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

/// An increment as a magnitude and a step: 1, 2, 5 or 25 times a power
/// of ten. Others are refused.
fn increment_parts(increment: f64) -> Result<(i32, RoundingIncrement), Error> {
    let unsupported = || Error::Unsupported(format!("the rounding increment {increment}"));
    if increment <= 0.0 || !increment.is_finite() {
        return Err(unsupported());
    }
    let decimal = format!("{increment}")
        .parse::<UnsignedDecimal>()
        .map_err(|_| unsupported())?;
    let high = decimal.nonzero_magnitude_start();
    let low = decimal.nonzero_magnitude_end();
    let digits: String = (low..=high)
        .rev()
        .map(|m| char::from(b'0' + decimal.digit_at(m)))
        .collect();
    let step = match digits.as_str() {
        "1" => RoundingIncrement::MultiplesOf1,
        "2" => RoundingIncrement::MultiplesOf2,
        "5" => RoundingIncrement::MultiplesOf5,
        "25" => RoundingIncrement::MultiplesOf25,
        _ => return Err(unsupported()),
    };
    Ok((i32::from(low), step))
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
