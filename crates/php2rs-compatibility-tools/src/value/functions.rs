//! PHP's array, string and math functions on a [`Value`] whose type is not
//! known: what a PHP file without `strict_types` gets, with PHP's
//! `TypeError`s. `null` for a string or a number is converted, after the
//! deprecation has gone to the error handler ([`error_handler`]).
//!
//! With a [`PhpArray`] or a float at hand, use its own methods and
//! [`numeric::round`]; these are the same functions without the type check.
//!
//! Upstream: none

use std::iter;

use crate::value::error_handler::{self, ErrorLevel};
use crate::value::{KeyCase, Number, PhpArray, PhpString, Thrown, Value, numeric, ops, string};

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

/// `trim($string, $characters)`; `None` is PHP's default list.
pub fn trim(string: &Value, characters: Option<&Value>) -> Result<PhpString, Thrown> {
    trimmed("trim", string, characters)
}

/// `ltrim($string, $characters)`.
pub fn ltrim(string: &Value, characters: Option<&Value>) -> Result<PhpString, Thrown> {
    trimmed("ltrim", string, characters)
}

/// `rtrim($string, $characters)`.
pub fn rtrim(string: &Value, characters: Option<&Value>) -> Result<PhpString, Thrown> {
    trimmed("rtrim", string, characters)
}

fn trimmed(
    function: &str,
    string: &Value,
    characters: Option<&Value>,
) -> Result<PhpString, Thrown> {
    let string = string_argument(function, string)?;
    let characters = characters
        .map(|characters| argument(function, "#2 ($characters)", "string", characters))
        .transpose()?;
    let list = characters
        .as_ref()
        .map_or(b" \n\r\t\x0b\0".as_slice(), PhpString::as_bytes);
    let removed = character_list(function, list)?;
    let mut kept = string.as_bytes();
    if function != "rtrim" {
        while let [first, rest @ ..] = kept
            && removed[usize::from(*first)]
        {
            kept = rest;
        }
    }
    if function != "ltrim" {
        while let [rest @ .., last] = kept
            && removed[usize::from(*last)]
        {
            kept = rest;
        }
    }
    Ok(PhpString::from(kept))
}

/// The bytes of a list with ranges (`"a..z"`). A `..` that is no range is a
/// warning, and its second dot is looked at again.
fn character_list(function: &str, list: &[u8]) -> Result<[bool; 256], Thrown> {
    let mut mask = [false; 256];
    let mut i = 0;
    while let Some(&byte) = list.get(i) {
        if let [b'.', b'.', end, ..] = list[i + 1..]
            && end >= byte
        {
            mask[usize::from(byte)..=usize::from(end)].fill(true);
            i += 4;
            continue;
        }
        i += 1;
        if byte != b'.' || list.get(i) != Some(&b'.') {
            mask[usize::from(byte)] = true;
            continue;
        }
        let left = i.checked_sub(2).map(|left| list[left]);
        let reason = match (left, list.get(i + 1)) {
            (None, _) => ", no character to the left of '..'",
            (_, None) => ", no character to the right of '..'",
            (Some(left), Some(right)) if left > *right => ", '..'-range needs to be incrementing",
            _ => "",
        };
        error_handler::warning(format!("{function}(): Invalid '..'-range{reason}"))?;
    }
    Ok(mask)
}

/// `str_replace($search, $replace, $subject, $count)`: the result, an array
/// for an array, and the count.
pub fn str_replace(
    search: &Value,
    replace: &Value,
    subject: &Value,
) -> Result<(Value, i64), Thrown> {
    let array_or_string = |parameter, value: &Value| match value {
        Value::Array(_) => Ok(value.clone()),
        _ => argument("str_replace", parameter, "array|string", value).map(Value::String),
    };
    let search = array_or_string("#1 ($search)", search)?;
    let replace = array_or_string("#2 ($replace)", replace)?;
    let subject = array_or_string("#3 ($subject)", subject)?;
    if replace.as_array().is_some() && search.as_array().is_none() {
        return Err(Thrown::new(
            "TypeError",
            "str_replace(): Argument #2 ($replace) must be of type string when argument #1 \
             ($search) is a string",
            0,
        ));
    }
    let mut count = 0;
    let Value::Array(subjects) = &subject else {
        let replaced = replaced_in(&search, &replace, &subject, &mut count)?;
        return Ok((Value::String(replaced), count));
    };
    let mut all = PhpArray::new();
    for (key, subject) in subjects.iter() {
        let replaced = replaced_in(&search, &replace, subject, &mut count)?;
        all.insert(key.clone(), Value::String(replaced));
    }
    Ok((Value::Array(all), count))
}

/// One subject of [`str_replace`]. The entries of the arrays are converted
/// for each subject again, until it is empty, as PHP's warnings show.
fn replaced_in(
    search: &Value,
    replace: &Value,
    subject: &Value,
    count: &mut i64,
) -> Result<PhpString, Thrown> {
    let empty = Value::from("");
    let pairs: Vec<(&Value, &Value)> = match (search, replace) {
        (Value::Array(searches), Value::Array(replacements)) => {
            let replacements = replacements.values().chain(iter::repeat(&empty));
            searches.values().zip(replacements).collect()
        }
        (Value::Array(searches), replace) => {
            searches.values().map(|search| (search, replace)).collect()
        }
        pair => vec![pair],
    };
    let mut subject = ops::to_string(subject)?;
    for (search, replace) in pairs {
        if subject.as_bytes().is_empty() {
            break;
        }
        let search = ops::to_string(search)?;
        let replace = ops::to_string(replace)?;
        let (replaced, found) =
            string::str_replace(search.as_bytes(), replace.as_bytes(), subject.as_bytes());
        subject = PhpString::from(replaced);
        *count += found;
    }
    Ok(subject)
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
    argument(function, "#1 ($string)", "string", value)
}

/// An argument that PHP converts to a string.
fn argument(
    function: &str,
    parameter: &str,
    types: &str,
    value: &Value,
) -> Result<PhpString, Thrown> {
    if value.is_null() {
        null_deprecation(function, parameter, types)?;
    }
    value
        .to_php_string_or_stringable()
        .ok_or_else(|| type_error(function, parameter, types, value))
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
