//! `filter_var()` with every filter, flag and option of PHP: the numbers
//! (`number`), the addresses (`address`), `FILTER_VALIDATE_REGEXP` (with the
//! feature `regex`), the `FILTER_SANITIZE_*` filters (`sanitize`) and
//! `FILTER_CALLBACK`.
//!
//! The rules:
//!
//! - A scalar is filtered as its string form (`null` and `false` as `''`,
//!   floats as PHP prints them); a `\Stringable` object as its
//!   `__toString()`; any other object fails.
//! - An array fails unless `FILTER_REQUIRE_ARRAY` or `FILTER_FORCE_ARRAY`
//!   is set (and `FILTER_REQUIRE_SCALAR` is not); then every element is
//!   filtered, at any depth, keys kept. `FILTER_CALLBACK` without a
//!   `flags` entry also walks arrays. A scalar fails under
//!   `FILTER_REQUIRE_ARRAY`, and is wrapped in a list under
//!   `FILTER_FORCE_ARRAY`.
//! - A failed value (the whole input, or one element) is the `default`
//!   option when one is given, else `null` under `FILTER_NULL_ON_FAILURE`,
//!   else `false`. A wrong shape (an array where a scalar is required, or
//!   the reverse) ignores `default`.
//! - `FILTER_VALIDATE_INT` and `FILTER_VALIDATE_BOOL` ignore spaces, tabs,
//!   `\n`, `\r` and `\v` around the value (not `\f` or NUL).
//!
//! - A flag or option that the filter does not know has no effect. An
//!   unknown filter warns and gives `false`.
//!
//! The [PHP manual](https://www.php.net/manual/en/filter.constants.php)
//! describes each constant.
//!
//! A callback that is the name of a function, and a pattern that
//! `crate::regex` does not translate, are refused with [`Unsupported`],
//! never approximated.

// Sources: the PHP manual and the answers of PHP 8.4.27
// (`oracle/recorders/filter_var.php`, `filter_var_address.php` and
// `filter_var_more.php`); no PHP source is used.

mod address;
mod letters;
mod number;
mod sanitize;

use std::{error, fmt};

use crate::value::array::{Key, PhpArray};
use crate::value::string::PhpString;
use crate::value::value::{Thrown, Value};
use crate::value::{error_handler, ops};

// The constants' values, as PHP 8.4 defines them (checked against the
// recording).
pub const FILTER_FLAG_NONE: i64 = 0;
pub const FILTER_REQUIRE_SCALAR: i64 = 33_554_432;
pub const FILTER_REQUIRE_ARRAY: i64 = 16_777_216;
pub const FILTER_FORCE_ARRAY: i64 = 67_108_864;
pub const FILTER_NULL_ON_FAILURE: i64 = 134_217_728;
pub const FILTER_VALIDATE_INT: i64 = 257;
pub const FILTER_VALIDATE_BOOLEAN: i64 = 258;
pub const FILTER_VALIDATE_BOOL: i64 = 258;
pub const FILTER_VALIDATE_FLOAT: i64 = 259;
pub const FILTER_VALIDATE_REGEXP: i64 = 272;
pub const FILTER_VALIDATE_DOMAIN: i64 = 277;
pub const FILTER_VALIDATE_URL: i64 = 273;
pub const FILTER_VALIDATE_EMAIL: i64 = 274;
pub const FILTER_VALIDATE_IP: i64 = 275;
pub const FILTER_VALIDATE_MAC: i64 = 276;
/// The same as `FILTER_UNSAFE_RAW`: changes nothing without a flag.
pub const FILTER_DEFAULT: i64 = 516;
pub const FILTER_UNSAFE_RAW: i64 = 516;
/// Deprecated in PHP 8.1. Removes the tags and encodes the quotes.
pub const FILTER_SANITIZE_STRING: i64 = 513;
pub const FILTER_SANITIZE_STRIPPED: i64 = 513;
pub const FILTER_SANITIZE_ENCODED: i64 = 514;
pub const FILTER_SANITIZE_SPECIAL_CHARS: i64 = 515;
pub const FILTER_SANITIZE_FULL_SPECIAL_CHARS: i64 = 522;
pub const FILTER_SANITIZE_EMAIL: i64 = 517;
pub const FILTER_SANITIZE_URL: i64 = 518;
pub const FILTER_SANITIZE_NUMBER_INT: i64 = 519;
pub const FILTER_SANITIZE_NUMBER_FLOAT: i64 = 520;
pub const FILTER_SANITIZE_ADD_SLASHES: i64 = 523;
pub const FILTER_CALLBACK: i64 = 1024;
pub const FILTER_FLAG_ALLOW_OCTAL: i64 = 1;
pub const FILTER_FLAG_ALLOW_HEX: i64 = 2;
pub const FILTER_FLAG_STRIP_LOW: i64 = 4;
pub const FILTER_FLAG_STRIP_HIGH: i64 = 8;
pub const FILTER_FLAG_STRIP_BACKTICK: i64 = 512;
pub const FILTER_FLAG_ENCODE_LOW: i64 = 16;
pub const FILTER_FLAG_ENCODE_HIGH: i64 = 32;
pub const FILTER_FLAG_ENCODE_AMP: i64 = 64;
pub const FILTER_FLAG_NO_ENCODE_QUOTES: i64 = 128;
pub const FILTER_FLAG_EMPTY_STRING_NULL: i64 = 256;
pub const FILTER_FLAG_ALLOW_FRACTION: i64 = 4096;
pub const FILTER_FLAG_ALLOW_THOUSAND: i64 = 8192;
pub const FILTER_FLAG_ALLOW_SCIENTIFIC: i64 = 16384;
pub const FILTER_FLAG_PATH_REQUIRED: i64 = 262_144;
pub const FILTER_FLAG_QUERY_REQUIRED: i64 = 524_288;
pub const FILTER_FLAG_IPV4: i64 = 1_048_576;
pub const FILTER_FLAG_IPV6: i64 = 2_097_152;
/// For `FILTER_VALIDATE_IP`: refuses reserved addresses, such as `127.0.0.1`.
pub const FILTER_FLAG_NO_RES_RANGE: i64 = 4_194_304;
/// For `FILTER_VALIDATE_IP`: refuses private addresses, such as
/// `192.168.0.1`.
pub const FILTER_FLAG_NO_PRIV_RANGE: i64 = 8_388_608;
/// For `FILTER_VALIDATE_IP`: accepts only addresses that are reachable from
/// everywhere.
pub const FILTER_FLAG_GLOBAL_RANGE: i64 = 268_435_456;
/// For `FILTER_VALIDATE_DOMAIN`. The number is also that of
/// `FILTER_FLAG_IPV4` and `FILTER_FLAG_EMAIL_UNICODE`: the filter decides
/// which one it is.
pub const FILTER_FLAG_HOSTNAME: i64 = 1_048_576;
/// For `FILTER_VALIDATE_EMAIL`: permits Unicode characters before the `@`.
pub const FILTER_FLAG_EMAIL_UNICODE: i64 = 1_048_576;

/// Every filter constant with its name, as `get_defined_constants()`
/// lists the extension's (without the `INPUT_*` ones).
pub const CONSTANTS: &[(&str, i64)] = &[
    ("FILTER_FLAG_NONE", FILTER_FLAG_NONE),
    ("FILTER_REQUIRE_SCALAR", FILTER_REQUIRE_SCALAR),
    ("FILTER_REQUIRE_ARRAY", FILTER_REQUIRE_ARRAY),
    ("FILTER_FORCE_ARRAY", FILTER_FORCE_ARRAY),
    ("FILTER_NULL_ON_FAILURE", FILTER_NULL_ON_FAILURE),
    ("FILTER_VALIDATE_INT", FILTER_VALIDATE_INT),
    ("FILTER_VALIDATE_BOOLEAN", FILTER_VALIDATE_BOOLEAN),
    ("FILTER_VALIDATE_BOOL", FILTER_VALIDATE_BOOL),
    ("FILTER_VALIDATE_FLOAT", FILTER_VALIDATE_FLOAT),
    ("FILTER_VALIDATE_REGEXP", FILTER_VALIDATE_REGEXP),
    ("FILTER_VALIDATE_DOMAIN", FILTER_VALIDATE_DOMAIN),
    ("FILTER_VALIDATE_URL", FILTER_VALIDATE_URL),
    ("FILTER_VALIDATE_EMAIL", FILTER_VALIDATE_EMAIL),
    ("FILTER_VALIDATE_IP", FILTER_VALIDATE_IP),
    ("FILTER_VALIDATE_MAC", FILTER_VALIDATE_MAC),
    ("FILTER_DEFAULT", FILTER_DEFAULT),
    ("FILTER_UNSAFE_RAW", FILTER_UNSAFE_RAW),
    ("FILTER_SANITIZE_STRING", FILTER_SANITIZE_STRING),
    ("FILTER_SANITIZE_STRIPPED", FILTER_SANITIZE_STRIPPED),
    ("FILTER_SANITIZE_ENCODED", FILTER_SANITIZE_ENCODED),
    (
        "FILTER_SANITIZE_SPECIAL_CHARS",
        FILTER_SANITIZE_SPECIAL_CHARS,
    ),
    (
        "FILTER_SANITIZE_FULL_SPECIAL_CHARS",
        FILTER_SANITIZE_FULL_SPECIAL_CHARS,
    ),
    ("FILTER_SANITIZE_EMAIL", FILTER_SANITIZE_EMAIL),
    ("FILTER_SANITIZE_URL", FILTER_SANITIZE_URL),
    ("FILTER_SANITIZE_NUMBER_INT", FILTER_SANITIZE_NUMBER_INT),
    ("FILTER_SANITIZE_NUMBER_FLOAT", FILTER_SANITIZE_NUMBER_FLOAT),
    ("FILTER_SANITIZE_ADD_SLASHES", FILTER_SANITIZE_ADD_SLASHES),
    ("FILTER_CALLBACK", FILTER_CALLBACK),
    ("FILTER_FLAG_ALLOW_OCTAL", FILTER_FLAG_ALLOW_OCTAL),
    ("FILTER_FLAG_ALLOW_HEX", FILTER_FLAG_ALLOW_HEX),
    ("FILTER_FLAG_STRIP_LOW", FILTER_FLAG_STRIP_LOW),
    ("FILTER_FLAG_STRIP_HIGH", FILTER_FLAG_STRIP_HIGH),
    ("FILTER_FLAG_STRIP_BACKTICK", FILTER_FLAG_STRIP_BACKTICK),
    ("FILTER_FLAG_ENCODE_LOW", FILTER_FLAG_ENCODE_LOW),
    ("FILTER_FLAG_ENCODE_HIGH", FILTER_FLAG_ENCODE_HIGH),
    ("FILTER_FLAG_ENCODE_AMP", FILTER_FLAG_ENCODE_AMP),
    ("FILTER_FLAG_NO_ENCODE_QUOTES", FILTER_FLAG_NO_ENCODE_QUOTES),
    (
        "FILTER_FLAG_EMPTY_STRING_NULL",
        FILTER_FLAG_EMPTY_STRING_NULL,
    ),
    ("FILTER_FLAG_ALLOW_FRACTION", FILTER_FLAG_ALLOW_FRACTION),
    ("FILTER_FLAG_ALLOW_THOUSAND", FILTER_FLAG_ALLOW_THOUSAND),
    ("FILTER_FLAG_ALLOW_SCIENTIFIC", FILTER_FLAG_ALLOW_SCIENTIFIC),
    ("FILTER_FLAG_PATH_REQUIRED", FILTER_FLAG_PATH_REQUIRED),
    ("FILTER_FLAG_QUERY_REQUIRED", FILTER_FLAG_QUERY_REQUIRED),
    ("FILTER_FLAG_IPV4", FILTER_FLAG_IPV4),
    ("FILTER_FLAG_IPV6", FILTER_FLAG_IPV6),
    ("FILTER_FLAG_NO_RES_RANGE", FILTER_FLAG_NO_RES_RANGE),
    ("FILTER_FLAG_NO_PRIV_RANGE", FILTER_FLAG_NO_PRIV_RANGE),
    ("FILTER_FLAG_GLOBAL_RANGE", FILTER_FLAG_GLOBAL_RANGE),
    ("FILTER_FLAG_HOSTNAME", FILTER_FLAG_HOSTNAME),
    ("FILTER_FLAG_EMAIL_UNICODE", FILTER_FLAG_EMAIL_UNICODE),
];

/// A callback or pattern that this port does not reproduce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsupported(pub String);

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "filter_var() is not ported for {}", self.0)
    }
}

impl error::Error for Unsupported {}

/// Why [`filter_var()`] gave no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterError {
    /// This port does not reproduce the call.
    Unsupported(Unsupported),
    /// What the closure of `FILTER_CALLBACK` threw.
    Thrown(Thrown),
}

impl fmt::Display for FilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(unsupported) => unsupported.fmt(f),
            Self::Thrown(thrown) => thrown.fmt(f),
        }
    }
}

impl error::Error for FilterError {}

impl From<Unsupported> for FilterError {
    fn from(unsupported: Unsupported) -> Self {
        Self::Unsupported(unsupported)
    }
}

impl From<Thrown> for FilterError {
    fn from(thrown: Thrown) -> Self {
        Self::Thrown(thrown)
    }
}

/// `filter_var()`'s options.
struct Options {
    filter: i64,
    flags: i64,
    /// The options array had a `flags` entry (or the options were flags).
    has_flags: bool,
    /// The entry `options`: an array, or the callback.
    entry: Option<Value>,
}

impl Options {
    fn read(filter: i64, options: &Value) -> Result<Self, Thrown> {
        let (flags, entry) = match options {
            Value::Null => (None, None),
            Value::Array(array) => (
                array
                    .get(&Key::from("flags"))
                    .map(|flags| number::converted(flags, "int", ops::to_int))
                    .transpose()?,
                array.get(&Key::from("options")).cloned(),
            ),
            other => {
                let flags = number::flags_argument(other)?.ok_or_else(|| {
                    Thrown::new(
                        "TypeError",
                        format!(
                            "filter_var(): Argument #3 ($options) must be of type array|int, {} given",
                            other.debug_type()
                        ),
                        0,
                    )
                })?;
                (Some(flags), None)
            }
        };
        Ok(Self {
            filter,
            flags: flags.unwrap_or(0),
            has_flags: flags.is_some(),
            entry,
        })
    }

    const fn has(&self, flag: i64) -> bool {
        self.flags & flag != 0
    }

    fn option(&self, name: &str) -> Option<&Value> {
        match &self.entry {
            Some(Value::Array(options)) => options.get(&Key::from(name)),
            _ => None,
        }
    }

    /// An option that counts only when it is a string.
    fn text(&self, name: &str) -> Option<&[u8]> {
        match self.option(name) {
            Some(Value::String(text)) => Some(text.as_bytes()),
            _ => None,
        }
    }

    #[expect(
        clippy::unused_self,
        reason = "the message is about one of these options"
    )]
    fn value_error(&self, option: &str, problem: &str) -> Thrown {
        Thrown::new(
            "ValueError",
            format!("filter_var(): \"{option}\" option {problem}"),
            0,
        )
    }

    /// A value of the wrong shape.
    const fn wrong_shape(&self) -> Value {
        if self.has(FILTER_NULL_ON_FAILURE) {
            Value::Null
        } else {
            Value::Bool(false)
        }
    }

    /// A value the filter rejected.
    fn failed(&self) -> Value {
        self.option("default")
            .cloned()
            .filter(|_| self.filter != FILTER_CALLBACK)
            .unwrap_or_else(|| self.wrong_shape())
    }

    /// What the callback of `FILTER_CALLBACK` gives for `text`.
    fn call(&self, text: PhpString) -> Result<Value, FilterError> {
        let arguments = [Value::String(text)];
        let answer = match &self.entry {
            Some(Value::Object(object)) => object.call_method("__invoke", &arguments),
            Some(Value::Array(pair)) => {
                let [Some(object), Some(method)] = [0, 1].map(|index| pair.get(&Key::from(index)))
                else {
                    return Err(not_callable().into());
                };
                match (object, method) {
                    (Value::Object(object), Value::String(method)) if pair.len() == 2 => {
                        object.call_method(&method.to_string_lossy(), &arguments)
                    }
                    (Value::String(_), Value::String(_)) => {
                        return Err(Unsupported("the name of a static method".to_owned()).into());
                    }
                    _ => None,
                }
            }
            Some(Value::String(_)) => {
                return Err(Unsupported("the name of a function".to_owned()).into());
            }
            _ => None,
        };
        Ok(answer.ok_or_else(not_callable)??)
    }
}

fn not_callable() -> Thrown {
    Thrown::new(
        "TypeError",
        "filter_var(): Option must be a valid callback",
        0,
    )
}

/// Whether PHP takes this number as one of a filter: in these ranges, a
/// number with no filter is `FILTER_UNSAFE_RAW`.
const fn is_filter(filter: i64) -> bool {
    matches!(filter, 256..=277 | 512..=523 | FILTER_CALLBACK)
}

/// `filter_var($value, $filter, $options)`. `options` is PHP's argument:
/// an int of flags, or an array with `flags` and `options` entries; null is
/// none. An exception of a callback ends the call, also within an array.
pub fn filter_var(value: &Value, filter: i64, options: &Value) -> Result<Value, FilterError> {
    let options = Options::read(filter, options)?;
    if !is_filter(filter) {
        error_handler::warning(format!("filter_var(): Unknown filter with ID {filter}"))?;
        return Ok(Value::Bool(false));
    }
    Ok(match value {
        Value::Array(array) => {
            let walk = !options.has(FILTER_REQUIRE_SCALAR)
                && (options.has(FILTER_REQUIRE_ARRAY | FILTER_FORCE_ARRAY)
                    || (filter == FILTER_CALLBACK && !options.has_flags));
            if walk {
                Value::Array(walk_array(array, &options)?)
            } else {
                options.wrong_shape()
            }
        }
        _ if options.has(FILTER_REQUIRE_ARRAY) => options.wrong_shape(),
        scalar => {
            let filtered = filter_scalar(scalar, &options)?;
            if options.has(FILTER_FORCE_ARRAY) {
                Value::Array(PhpArray::list([filtered]))
            } else {
                filtered
            }
        }
    })
}

fn walk_array(array: &PhpArray, options: &Options) -> Result<PhpArray, FilterError> {
    let mut out = PhpArray::new();
    for (key, item) in array.iter() {
        let filtered = match item {
            Value::Array(inner) => Value::Array(walk_array(inner, options)?),
            scalar => filter_scalar(scalar, options)?,
        };
        out.insert(key.clone(), filtered);
    }
    Ok(out)
}

/// One value that is not an array.
fn filter_scalar(value: &Value, options: &Options) -> Result<Value, FilterError> {
    let Some(text) = value.to_php_string_or_stringable() else {
        return Ok(options.failed());
    };
    let bytes = text.as_bytes();
    let flags = options.flags;
    let sanitized = |bytes| Ok(Value::String(PhpString::from(bytes)));
    let or_null = |bytes: Option<Vec<u8>>| {
        Ok(bytes.map_or(Value::Null, |bytes| Value::String(PhpString::from(bytes))))
    };
    let is_valid = match options.filter {
        FILTER_VALIDATE_INT => {
            let int = number::validate_int(bytes, options)?;
            return Ok(int.map_or_else(|| options.failed(), Value::Int));
        }
        FILTER_VALIDATE_FLOAT => {
            let float = number::validate_float(bytes, options)?;
            return Ok(float.map_or_else(|| options.failed(), Value::Float));
        }
        // Without FILTER_NULL_ON_FAILURE, `false` is also the failure
        // value, so a valid false gives the default (recorded).
        FILTER_VALIDATE_BOOL => {
            return Ok(number::validate_bool(bytes)
                .filter(|&b| {
                    b || options.option("default").is_none() || options.has(FILTER_NULL_ON_FAILURE)
                })
                .map_or_else(|| options.failed(), Value::Bool));
        }
        FILTER_CALLBACK => return options.call(text),
        FILTER_SANITIZE_STRING => return or_null(sanitize::string(bytes, flags)),
        FILTER_SANITIZE_ENCODED => return sanitized(sanitize::percent_encoded(bytes, flags)),
        FILTER_SANITIZE_SPECIAL_CHARS => return sanitized(sanitize::special_chars(bytes, flags)),
        FILTER_SANITIZE_FULL_SPECIAL_CHARS => {
            return sanitized(sanitize::full_special_chars(bytes, flags));
        }
        FILTER_SANITIZE_EMAIL => return sanitized(sanitize::email(bytes)),
        FILTER_SANITIZE_URL => return sanitized(sanitize::url(bytes)),
        FILTER_SANITIZE_NUMBER_INT => return sanitized(sanitize::number_int(bytes)),
        FILTER_SANITIZE_NUMBER_FLOAT => return sanitized(sanitize::number_float(bytes, flags)),
        FILTER_SANITIZE_ADD_SLASHES => return sanitized(sanitize::add_slashes(bytes)),
        FILTER_VALIDATE_EMAIL => address::validate_email(bytes, flags),
        FILTER_VALIDATE_URL => address::validate_url(bytes, flags),
        FILTER_VALIDATE_IP => address::validate_ip(bytes, flags),
        FILTER_VALIDATE_DOMAIN => address::validate_domain(bytes, flags),
        FILTER_VALIDATE_MAC => address::validate_mac(bytes, options)?,
        FILTER_VALIDATE_REGEXP => validate_regexp(bytes, options)?,
        // FILTER_UNSAFE_RAW, and the numbers with no filter of their own.
        _ => return or_null(sanitize::unsafe_raw(bytes, flags)),
    };
    Ok(if is_valid {
        Value::String(text)
    } else {
        options.failed()
    })
}

/// `FILTER_VALIDATE_REGEXP`: whether the option `regexp` matches.
fn validate_regexp(bytes: &[u8], options: &Options) -> Result<bool, FilterError> {
    let pattern = options
        .text("regexp")
        .ok_or_else(|| options.value_error("regexp", "is missing"))?;
    is_match(pattern, bytes)
}

#[cfg(feature = "regex")]
fn is_match(pattern: &[u8], subject: &[u8]) -> Result<bool, FilterError> {
    use crate::regex::{Pcre, PcreError};

    match Pcre::new(pattern) {
        // A failure while matching is no match, with no warning.
        Ok(pattern) => Ok(pattern.is_match(subject).unwrap_or(false)),
        Err(PcreError::Compile(message)) => {
            error_handler::warning(format!("filter_var(): {message}"))?;
            Ok(false)
        }
        Err(PcreError::Unsupported(what)) => {
            Err(Unsupported(format!("the pattern: {what}")).into())
        }
    }
}

#[cfg(not(feature = "regex"))]
fn is_match(_: &[u8], _: &[u8]) -> Result<bool, FilterError> {
    Err(Unsupported("FILTER_VALIDATE_REGEXP without the feature `regex`".to_owned()).into())
}

/// The bytes without the whitespace that the validating filters ignore
/// around a number or boolean.
fn trim(bytes: &[u8]) -> &[u8] {
    let is_space = |byte: &u8| matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b'\x0B');
    let start = bytes
        .iter()
        .position(|byte| !is_space(byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !is_space(byte))
        .map_or(start, |last| last + 1);
    &bytes[start..end]
}
