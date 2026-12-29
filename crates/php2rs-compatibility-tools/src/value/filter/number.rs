//! `FILTER_VALIDATE_INT`, `FILTER_VALIDATE_FLOAT` and
//! `FILTER_VALIDATE_BOOL`, learned from PHP 8.4.27's answers
//! (`oracle/recorders/filter_var.php`, `filter_var_more.php`), no PHP
//! source.
//!
//! A number with `FILTER_FLAG_ALLOW_THOUSAND` has one to three digits and
//! then groups of three, each after one of the bytes of the option
//! `thousand` (`',.`), and only before the option `decimal` (`.`). A number
//! that is too large for a float fails, and so does a zero with an
//! exponent that is not zero (`0e5`, `1e-400`).
//!
//! Upstream: none

use super::{
    FILTER_FLAG_ALLOW_HEX, FILTER_FLAG_ALLOW_OCTAL, FILTER_FLAG_ALLOW_THOUSAND, Options, trim,
};
use crate::value::error_handler::ErrorLevel;
use crate::value::numeric::Number;
use crate::value::value::{Thrown, Value};
use crate::value::{error_handler, numeric, ops};

pub(super) fn validate_bool(bytes: &[u8]) -> Option<bool> {
    match trim(bytes).to_ascii_lowercase().as_slice() {
        b"1" | b"true" | b"on" | b"yes" => Some(true),
        b"" | b"0" | b"false" | b"off" | b"no" => Some(false),
        _ => None,
    }
}

/// `(int)` or `(float)` of an option or of the flags: an object warns.
pub(super) fn converted<T>(
    value: &Value,
    kind: &str,
    convert: impl Fn(&Value) -> T,
) -> Result<T, Thrown> {
    if let Value::Object(object) = value {
        error_handler::warning(format!(
            "Object of class {} could not be converted to {kind}",
            object.class()
        ))?;
    }
    Ok(convert(value))
}

/// The flags as an argument of the type `array|int` of a caller without
/// `strict_types`: `None` where PHP throws a `TypeError`.
pub(super) fn flags_argument(value: &Value) -> Result<Option<i64>, Thrown> {
    let (float, kind, text) = match value {
        Value::Bool(flag) => return Ok(Some(i64::from(*flag))),
        Value::Int(flags) => return Ok(Some(*flags)),
        Value::Float(float) => (*float, "float", numeric::float_to_string(*float)),
        Value::String(text) => match numeric::numeric_value(text.as_bytes()) {
            Some(Number::Int(flags)) => return Ok(Some(flags)),
            Some(Number::Float(float)) => {
                let text = format!("\"{}\"", text.to_string_lossy());
                (float, "float-string", text)
            }
            None => return Ok(None),
        },
        _ => return Ok(None),
    };
    let int = numeric::int_argument(numeric::float_to_string(float.trunc()).as_bytes());
    if int.is_some() && float.fract() != 0.0 {
        error_handler::trigger(
            ErrorLevel::Deprecated,
            format!("Implicit conversion from {kind} {text} to int loses precision"),
        )?;
    }
    Ok(int)
}

/// The options `min_range` and `max_range`.
fn range<T>(
    options: &Options,
    kind: &str,
    convert: fn(&Value) -> T,
) -> Result<[Option<T>; 2], Thrown> {
    let read = |name| {
        options
            .option(name)
            .map(|value| converted(value, kind, convert))
            .transpose()
    };
    Ok([read("min_range")?, read("max_range")?])
}

fn is_within<T: PartialOrd>(value: &T, [min, max]: &[Option<T>; 2]) -> bool {
    min.as_ref().is_none_or(|min| value >= min) && max.as_ref().is_none_or(|max| value <= max)
}

pub(super) fn validate_int(bytes: &[u8], options: &Options) -> Result<Option<i64>, Thrown> {
    let range = range(options, "int", ops::to_int)?;
    Ok(int(trim(bytes), options.flags).filter(|value| is_within(value, &range)))
}

fn int(bytes: &[u8], flags: i64) -> Option<i64> {
    if flags & FILTER_FLAG_ALLOW_HEX != 0
        && let [b'0', b'x' | b'X', digits @ ..] = bytes
        && !digits.is_empty()
    {
        return unsigned(digits, 16);
    }
    match bytes {
        [b'0', digits @ ..] if flags & FILTER_FLAG_ALLOW_OCTAL != 0 && !digits.is_empty() => {
            unsigned(
                digits
                    .strip_prefix(b"o")
                    .or_else(|| digits.strip_prefix(b"O"))
                    .unwrap_or(digits),
                8,
            )
        }
        _ => decimal(bytes),
    }
}

/// Digits of `radix` with no sign, read as an unsigned 64-bit number and
/// taken as an int (so `0xffffffffffffffff` is `-1`, as recorded).
fn unsigned(digits: &[u8], radix: u32) -> Option<i64> {
    if digits.is_empty() {
        return None;
    }
    let mut value: u64 = 0;
    for &b in digits {
        let digit = char::from(b).to_digit(radix)?;
        value = value
            .checked_mul(u64::from(radix))?
            .checked_add(u64::from(digit))?;
    }
    Some(value.cast_signed())
}

/// The sign (whether it is `-`) and the rest.
const fn signed(bytes: &[u8]) -> (bool, &[u8]) {
    match bytes {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, bytes),
    }
}

/// An optional sign, then `0` or digits without a leading zero.
fn decimal(bytes: &[u8]) -> Option<i64> {
    let (negative, digits) = signed(bytes);
    if digits.is_empty()
        || !digits.iter().all(u8::is_ascii_digit)
        || (digits[0] == b'0' && digits.len() > 1)
    {
        return None;
    }
    digits.iter().try_fold(0_i64, |value, b| {
        let digit = i64::from(b - b'0');
        let value = value.checked_mul(10)?;
        if negative {
            value.checked_sub(digit)
        } else {
            value.checked_add(digit)
        }
    })
}

pub(super) fn validate_float(bytes: &[u8], options: &Options) -> Result<Option<f64>, Thrown> {
    let bytes = trim(bytes);
    if bytes.is_empty() {
        return Ok(None);
    }
    let point = match options.text("decimal") {
        None => b'.',
        Some(&[point]) => point,
        Some(_) => return Err(options.value_error("decimal", "must be one character long")),
    };
    let separators = options.text("thousand").unwrap_or(b"',.");
    if separators.is_empty() {
        return Err(options.value_error("thousand", "must not be empty"));
    }
    let separators = if options.flags & FILTER_FLAG_ALLOW_THOUSAND == 0 {
        b""
    } else {
        separators
    };
    let range = range(options, "float", ops::to_float)?;
    Ok(float(bytes, point, separators).filter(|value| is_within(value, &range)))
}

/// The digits at the start of `bytes`, which go to `text`: how many, and
/// the rest.
fn take_digits<'a>(bytes: &'a [u8], text: &mut String) -> (usize, &'a [u8]) {
    let count = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    let (digits, rest) = bytes.split_at(count);
    text.extend(digits.iter().copied().map(char::from));
    (count, rest)
}

fn float(bytes: &[u8], point: u8, separators: &[u8]) -> Option<f64> {
    let (negative, bytes) = signed(bytes);
    let mut text = String::from(if negative { "-" } else { "" });
    let (mut whole, mut rest) = take_digits(bytes, &mut text);
    let mut is_group = 1..=3;
    while let [byte, after @ ..] = rest
        && *byte != point
        && separators.contains(byte)
    {
        if !is_group.contains(&whole) {
            return None;
        }
        is_group = 3..=3;
        (whole, rest) = take_digits(after, &mut text);
    }
    if is_group == (3..=3) && whole != 3 {
        return None;
    }
    let is_int = rest.is_empty();
    let mut digits = whole;
    if let [byte, after @ ..] = rest
        && *byte == point
    {
        text.push('.');
        let fraction;
        (fraction, rest) = take_digits(after, &mut text);
        digits += fraction;
    }
    if digits == 0 {
        return None;
    }
    let has_digit = |text: &str| text.bytes().any(|b| matches!(b, b'1'..=b'9'));
    let is_zero = !has_digit(&text);
    let has_exponent = if let [b'e' | b'E', after @ ..] = rest {
        let (is_negative, after) = signed(after);
        text.push_str(if is_negative { "e-" } else { "e" });
        let start = text.len();
        let exponent;
        (exponent, rest) = take_digits(after, &mut text);
        if exponent == 0 {
            return None;
        }
        has_digit(&text[start..])
    } else {
        false
    };
    if !rest.is_empty() {
        return None;
    }
    let value: f64 = text.parse().ok()?;
    if !value.is_finite() || (value == 0.0 && has_exponent) {
        return None;
    }
    // `-0` is an int, which has no negative zero.
    Some(if is_int && is_zero { 0.0 } else { value })
}
