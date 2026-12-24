//! PHP's array, string and math functions on a [`Value`] whose type is not
//! known: what a PHP file without `strict_types` gets, with PHP's
//! `TypeError`s. `null` for a string or a number is converted, after the
//! deprecation has gone to the error handler ([`error_handler`]).
//!
//! With a [`PhpArray`] or a float at hand, use its own methods and
//! [`numeric::round`]; these are the same functions without the type check.
//!
//! Upstream: none

use crate::value::error_handler::{self, ErrorLevel};
use crate::value::{KeyCase, Number, PhpArray, PhpString, Thrown, Value, numeric, string};

/// `array_slice($array, $offset, $length, $preserve_keys)`.
pub fn array_slice(
    array: &Value,
    offset: i64,
    length: Option<i64>,
    preserve_keys: bool,
) -> Result<PhpArray, Thrown> {
    Ok(array_argument("array_slice", array)?.slice(offset, length, preserve_keys))
}

/// `array_merge(...$arrays)`.
pub fn array_merge(arrays: &[Value]) -> Result<PhpArray, Thrown> {
    let arrays = arrays
        .iter()
        .enumerate()
        .map(|(index, array)| {
            array.as_array().ok_or_else(|| {
                type_error("array_merge", &format!("#{}", index + 1), "array", array)
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(PhpArray::merge(&arrays))
}

/// `array_pop($array)`: null for an empty array.
pub fn array_pop(array: &mut Value) -> Result<Value, Thrown> {
    match array {
        Value::Array(array) => Ok(array.pop().unwrap_or_default()),
        other => Err(type_error("array_pop", "#1 ($array)", "array", other)),
    }
}

/// `array_change_key_case($array, $case)`.
pub fn array_change_key_case(array: &Value, case: KeyCase) -> Result<PhpArray, Thrown> {
    Ok(array_argument("array_change_key_case", array)?.change_key_case(case))
}

/// `strtoupper($string)`.
pub fn strtoupper(string: &Value) -> Result<PhpString, Thrown> {
    let string = string_argument("strtoupper", string)?;
    Ok(PhpString::from(string.as_bytes().to_ascii_uppercase()))
}

/// `strtolower($string)`.
pub fn strtolower(string: &Value) -> Result<PhpString, Thrown> {
    let string = string_argument("strtolower", string)?;
    Ok(PhpString::from(string.as_bytes().to_ascii_lowercase()))
}

/// `ucfirst($string)`.
pub fn ucfirst(string: &Value) -> Result<PhpString, Thrown> {
    let string = string_argument("ucfirst", string)?;
    Ok(PhpString::from(string::ucfirst(string.as_bytes())))
}

/// `lcfirst($string)`.
pub fn lcfirst(string: &Value) -> Result<PhpString, Thrown> {
    let string = string_argument("lcfirst", string)?;
    Ok(PhpString::from(string::lcfirst(string.as_bytes())))
}

/// `ucwords($string)`, with the default separators.
pub fn ucwords(string: &Value) -> Result<PhpString, Thrown> {
    let string = string_argument("ucwords", string)?;
    let words = string::ucwords(string.as_bytes(), string::WORD_SEPARATORS);
    Ok(PhpString::from(words))
}

/// `round($num, $precision)`: always a float.
#[expect(
    clippy::cast_precision_loss,
    reason = "PHP rounds an int as a float too"
)]
pub fn round(num: &Value, precision: i64) -> Result<f64, Thrown> {
    let number = match num {
        Value::Int(i) => Some(Number::Int(*i)),
        Value::Float(f) => Some(Number::Float(*f)),
        Value::Bool(b) => Some(Number::Int(i64::from(*b))),
        Value::Null => {
            null_deprecation("round", "#1 ($num)", "int|float")?;
            Some(Number::Int(0))
        }
        Value::String(s) => numeric::numeric_value(s.as_bytes()),
        _ => None,
    };
    let number = match number {
        Some(Number::Int(i)) => i as f64,
        Some(Number::Float(f)) => f,
        None => return Err(type_error("round", "#1 ($num)", "int|float", num)),
    };
    Ok(numeric::round(number, precision))
}

fn array_argument<'a>(function: &str, value: &'a Value) -> Result<&'a PhpArray, Thrown> {
    value
        .as_array()
        .ok_or_else(|| type_error(function, "#1 ($array)", "array", value))
}

fn string_argument(function: &str, value: &Value) -> Result<PhpString, Thrown> {
    if value.is_null() {
        null_deprecation(function, "#1 ($string)", "string")?;
    }
    value
        .to_php_string_or_stringable()
        .ok_or_else(|| type_error(function, "#1 ($string)", "string", value))
}

fn null_deprecation(function: &str, parameter: &str, types: &str) -> Result<(), Thrown> {
    error_handler::trigger(
        ErrorLevel::Deprecated,
        format!(
            "{function}(): Passing null to parameter {parameter} of type {types} is deprecated"
        ),
    )
}

fn type_error(function: &str, argument: &str, types: &str, given: &Value) -> Thrown {
    Thrown::new(
        "TypeError",
        format!(
            "{function}(): Argument {argument} must be of type {types}, {} given",
            given.value_name()
        ),
        0,
    )
}
