//! PHP's conversions between strings and numbers. The rules:
//!
//! - A numeric string is optional whitespace (` \t\n\r\v\f`), an optional
//!   sign, digits with an optional fraction (or a fraction alone), an
//!   optional exponent, and optional whitespace. `is_numeric()` wants the
//!   whole string to be one; `(int)` and `(float)` read its longest
//!   numeric prefix and ignore the rest (`"12abc"` is 12).
//! - `(int)` of an integer prefix saturates at the int limits; of a float
//!   prefix, it truncates and saturates, except that an infinite value
//!   gives 0.
//! - `(string)` of a float keeps 14 significant digits (`precision`);
//!   `var_export()` and `json_encode()` keep the shortest digits that read
//!   back (`serialize_precision = -1`). All three switch to exponent form
//!   below 1e-4 and from 10^precision (14, or 17 for the shortest form).
//! - `hexdec()` / `octdec()` skip characters that are not digits of their
//!   base and continue in float once the int overflows.

// Sources: the recorded behaviour of PHP 8.4
// (`oracle/recorders/php_value.php`, `tests/value/data/php.json`).

use std::{cmp, iter, str};

/// An `int|float` result.
use crate::value;
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    Int(i64),
    Float(f64),
}

impl Number {
    #[expect(
        clippy::cast_precision_loss,
        reason = "PHP's int and float conversions and comparisons"
    )]
    pub const fn as_f64(self) -> f64 {
        match self {
            Self::Int(i) => i as f64,
            Self::Float(f) => f,
        }
    }
}

const fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

/// The longest numeric prefix after leading whitespace: `(start, end,
/// is_integer)` byte offsets of the number itself.
fn numeric_prefix(s: &[u8]) -> Option<(usize, usize, bool)> {
    let start = s.iter().take_while(|&&b| is_space(b)).count();
    let mut i = start;
    if matches!(s.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let int_digits = s[i..].iter().take_while(|b| b.is_ascii_digit()).count();
    i += int_digits;
    let mut integer = true;
    let mut frac_digits = 0;
    if s.get(i) == Some(&b'.') {
        frac_digits = s[i + 1..].iter().take_while(|b| b.is_ascii_digit()).count();
        if int_digits > 0 || frac_digits > 0 {
            i += 1 + frac_digits;
            integer = false;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return None;
    }
    if matches!(s.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(s.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let exp_digits = s[j..].iter().take_while(|b| b.is_ascii_digit()).count();
        if exp_digits > 0 {
            i = j + exp_digits;
            integer = false;
        }
    }
    Some((start, i, integer))
}

/// `RoundingMode`: what `round()` does with a number between two results.
/// `PHP_ROUND_HALF_UP`, `_DOWN`, `_EVEN` and `_ODD` are the first four.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RoundingMode {
    /// 2.5 is 3, and -2.5 is -3.
    #[default]
    HalfAwayFromZero,
    /// 2.5 is 2, and -2.5 is -2.
    HalfTowardsZero,
    /// 2.5 is 2, and 3.5 is 4.
    HalfEven,
    /// 2.5 is 3, and 3.5 is 3.
    HalfOdd,
    /// 2.9 is 2, and -2.9 is -2.
    TowardsZero,
    /// 2.1 is 3, and -2.1 is -3.
    AwayFromZero,
    /// 2.9 is 2, and -2.1 is -3, as `floor()`.
    NegativeInfinity,
    /// 2.1 is 3, and -2.9 is -2, as `ceil()`.
    PositiveInfinity,
}

/// `round($num, $precision)` of a float: half away from zero.
///
/// As [`round_with_mode`].
pub fn round(num: f64, precision: i64) -> f64 {
    round_with_mode(num, precision, RoundingMode::HalfAwayFromZero)
}

/// `round($num, $precision, $mode)` of a float.
///
/// PHP 8.4 scales the number, takes the integer below it and compares the
/// number with the halfway point (or that integer) scaled back.
/// So `1.005` with two digits is `1.01`, although the float is a little less
/// than that. All of it is float arithmetic, which shows for numbers with 15
/// or more digits: `round(659770957603897.0, 1)` is `659770957603897.1`.
#[expect(
    clippy::float_cmp,
    reason = "PHP compares the scaled floats exactly, too"
)]
pub fn round_with_mode(num: f64, precision: i64, mode: RoundingMode) -> f64 {
    /// From here on a scaled number is taken as whole already.
    const PRECISE: f64 = 1e16;
    /// The largest power of ten that a float holds exactly.
    const MAX_EXACT_POWER: u64 = 22;

    if num == 0.0 || !num.is_finite() || (precision == 0 && num.fract() == 0.0) {
        return num;
    }
    let digits = precision.unsigned_abs();
    let power = power_of_ten(digits);
    let scale = |num: f64, up: bool| if up { num * power } else { num / power };
    let magnitude = num.abs();
    let scaled = scale(magnitude, precision > 0);
    if scaled >= PRECISE {
        return num;
    }
    if power.is_infinite() {
        // No digit of a float is before that place.
        return 0.0;
    }
    let mut whole = scaled.floor();
    if magnitude >= scale(whole + 1.0, precision < 0) {
        whole += 1.0;
    }
    let half = scale(whole + 0.5, precision < 0);
    let is_exact = magnitude <= scale(whole, precision < 0);
    let is_away = match mode {
        RoundingMode::HalfAwayFromZero => magnitude >= half,
        RoundingMode::HalfEven if magnitude == half => whole % 2.0 != 0.0,
        RoundingMode::HalfOdd if magnitude == half => whole % 2.0 == 0.0,
        RoundingMode::HalfTowardsZero | RoundingMode::HalfEven | RoundingMode::HalfOdd => {
            magnitude > half
        }
        RoundingMode::TowardsZero => false,
        RoundingMode::AwayFromZero => !is_exact,
        RoundingMode::NegativeInfinity => !is_exact && num < 0.0,
        RoundingMode::PositiveInfinity => !is_exact && num > 0.0,
    };
    if is_away {
        whole += 1.0;
    }
    let rounded = if digits <= MAX_EXACT_POWER {
        scale(whole, precision < 0)
    } else if whole == 0.0 {
        // Without the sign.
        return 0.0;
    } else {
        parse_float(format!("{whole}e{}", precision.saturating_neg()).as_bytes())
    };
    if rounded.is_finite() {
        rounded.copysign(num)
    } else {
        num
    }
}

/// `pow(10.0, $exponent)` as PHP's C library has it: the nearest float,
/// except for two exponents (of 0 to 308, all recorded).
fn power_of_ten(exponent: u64) -> f64 {
    let nearest = parse_float(format!("1e{exponent}").as_bytes());
    if matches!(exponent, 23 | 210) {
        nearest.next_up()
    } else {
        nearest
    }
}

/// `is_numeric($string)`.
pub fn is_numeric(s: &[u8]) -> bool {
    match numeric_prefix(s) {
        Some((_, end, _)) => s[end..].iter().all(|&b| is_space(b)),
        None => false,
    }
}

/// The number a numeric string (`is_numeric()`) holds: an int when it is
/// written as one and fits, else a float; `None` for any other string.
pub fn numeric_value(s: &[u8]) -> Option<Number> {
    let (start, end, integer) = numeric_prefix(s)?;
    if !s[end..].iter().all(|&b| is_space(b)) {
        return None;
    }
    let number = &s[start..end];
    if integer && let Some(int) = checked_int(number) {
        return Some(Number::Int(int));
    }
    Some(Number::Float(parse_float(number)))
}

/// An optionally signed run of digits as an int, `None` when it overflows.
fn checked_int(number: &[u8]) -> Option<i64> {
    let (negative, digits) = match number.first() {
        Some(b'-') => (true, &number[1..]),
        Some(b'+') => (false, &number[1..]),
        _ => (false, number),
    };
    digits.iter().try_fold(0i64, |value, &d| {
        let d = i64::from(d - b'0');
        let value = value.checked_mul(10)?;
        if negative {
            value.checked_sub(d)
        } else {
            value.checked_add(d)
        }
    })
}

fn parse_float(digits: &[u8]) -> f64 {
    // The prefix is ASCII digits, sign, point and exponent, which Rust
    // parses as the same decimal number.
    str::from_utf8(digits)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0)
}

/// `(float) $string`.
pub fn string_to_float(s: &[u8]) -> f64 {
    match numeric_prefix(s) {
        Some((start, end, _)) => parse_float(&s[start..end]),
        None => 0.0,
    }
}

/// The number a string stands for in arithmetic (`$string / 16`): a
/// numeric string's value, or the longest numeric prefix of a
/// leading-numeric one (`"10x"` is 10, with a warning PHP prints and this
/// does not); `None` when there is no prefix, where PHP throws
/// `TypeError: Unsupported operand types`.
pub fn leading_numeric_value(s: &[u8]) -> Option<Number> {
    let (start, end, integer) = numeric_prefix(s)?;
    let number = &s[start..end];
    if integer && let Some(int) = checked_int(number) {
        return Some(Number::Int(int));
    }
    Some(Number::Float(parse_float(number)))
}

/// `$string <=> $int` under PHP 8's rules: a numeric string compares as
/// a number; any other string compares bytewise with the int's decimal
/// form (`"8x" > 32`, since `"8x"` sorts after `"32"`).
#[expect(
    clippy::cast_precision_loss,
    reason = "PHP's int and float conversions and comparisons"
)]
pub fn compare_string_with_int(s: &[u8], int: i64) -> cmp::Ordering {
    match numeric_value(s) {
        Some(Number::Int(value)) => value.cmp(&int),
        Some(Number::Float(value)) => value
            .partial_cmp(&(int as f64))
            .unwrap_or(cmp::Ordering::Greater),
        None => s.cmp(int.to_string().as_bytes()),
    }
}

/// A string passed to an `int` parameter: a numeric string's value, a
/// float one truncated toward zero (PHP 8.1+ deprecates a fraction but
/// still truncates); `None` for any other string, a leading-numeric one
/// included, where PHP throws `TypeError: ... must be of type int, string
/// given`, and for a float outside the int range.
#[expect(
    clippy::cast_possible_truncation,
    reason = "PHP's int and float conversions and comparisons"
)]
pub fn int_argument(s: &[u8]) -> Option<i64> {
    const LIMIT: f64 = 9_223_372_036_854_775_808.0; // 2^63
    match numeric_value(s)? {
        Number::Int(value) => Some(value),
        Number::Float(value) if value.is_finite() && (-LIMIT..LIMIT).contains(&value) => {
            Some(value.trunc() as i64)
        }
        Number::Float(_) => None,
    }
}

/// `(int) $string`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "PHP's int and float conversions and comparisons"
)]
pub fn string_to_int(s: &[u8]) -> i64 {
    let Some((start, end, integer)) = numeric_prefix(s) else {
        return 0;
    };
    let number = &s[start..end];
    if integer {
        let (negative, digits) = match number.first() {
            Some(b'-') => (true, &number[1..]),
            Some(b'+') => (false, &number[1..]),
            _ => (false, number),
        };
        let mut value: i64 = 0;
        for &d in digits {
            let d = i64::from(d - b'0');
            let next = value.checked_mul(10).and_then(|v| {
                if negative {
                    v.checked_sub(d)
                } else {
                    v.checked_add(d)
                }
            });
            match next {
                Some(v) => value = v,
                None => return if negative { i64::MIN } else { i64::MAX },
            }
        }
        return value;
    }
    let float = parse_float(number);
    if float.is_infinite() || float.is_nan() {
        return 0;
    }
    // `as` truncates and saturates.
    float as i64
}

/// The decimal digits (no leading or trailing zeros) and the exponent of
/// the first digit, for a finite non-zero `value`; `significant` digits,
/// or the shortest that read back when `None`.
fn decimal_digits(value: f64, significant: Option<usize>) -> (String, i32) {
    let text = match significant {
        Some(n) => format!("{:.*e}", n.saturating_sub(1), value.abs()),
        None => format!("{:e}", value.abs()),
    };
    let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let mut digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    (digits, exponent)
}

/// The layout shared by PHP's float formatting: plain unless the exponent
/// is below -4 or at least `precision`, else `d.dddE+X` with at least one
/// fraction digit.
#[expect(
    clippy::cast_sign_loss,
    reason = "each branch makes the exponent non-negative first"
)]
fn layout(value: f64, digits: &str, exponent: i32, precision: i32, e: char) -> String {
    let mut out = String::new();
    if value.is_sign_negative() {
        out.push('-');
    }
    if exponent < -4 || exponent >= precision {
        let (first, rest) = digits.split_at(1);
        out.push_str(first);
        out.push('.');
        out.push_str(if rest.is_empty() { "0" } else { rest });
        out.push(e);
        out.push(if exponent < 0 { '-' } else { '+' });
        out.push_str(&exponent.unsigned_abs().to_string());
    } else if exponent < 0 {
        out.push_str("0.");
        out.extend(iter::repeat_n('0', (-exponent - 1) as usize));
        out.push_str(digits);
    } else {
        let int_len = exponent as usize + 1;
        if digits.len() <= int_len {
            out.push_str(digits);
            out.extend(iter::repeat_n('0', int_len - digits.len()));
        } else {
            out.push_str(&digits[..int_len]);
            out.push('.');
            out.push_str(&digits[int_len..]);
        }
    }
    out
}

fn special(value: f64) -> Option<&'static str> {
    if value.is_nan() {
        Some("NAN")
    } else if value.is_infinite() {
        Some(if value > 0.0 { "INF" } else { "-INF" })
    } else {
        None
    }
}

/// `(string) $float`, with the default `precision = 14`.
pub fn float_to_string(value: f64) -> String {
    if let Some(s) = special(value) {
        return s.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let (digits, exponent) = decimal_digits(value, Some(14));
    layout(value, &digits, exponent, 14, 'E')
}

/// `sprintf()`'s `%g` (or `%G`, `upper`) conversion of `value`, without
/// flags or width: `precision` significant digits (6 when `None`, 1 for
/// 0, at most 53), plain unless the exponent is below -4 or at least the
/// precision, else `d.de+X`. NAN is `NaN`.
pub fn format_g(value: f64, precision: Option<usize>, upper: bool) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if let Some(s) = special(value) {
        return s.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let precision = match precision {
        None => 6,
        Some(0) => 1,
        Some(p) => p.min(53),
    };
    let (digits, exponent) = decimal_digits(value, Some(precision));
    let threshold = i32::try_from(precision).unwrap_or(i32::MAX);
    layout(
        value,
        &digits,
        exponent,
        threshold,
        if upper { 'E' } else { 'e' },
    )
}

/// `var_export($float, true)`, with `serialize_precision = -1`.
pub fn var_export_float(value: f64) -> String {
    if let Some(s) = special(value) {
        return s.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let (digits, exponent) = decimal_digits(value, None);
    let mut out = layout(value, &digits, exponent, 17, 'E');
    if !out.contains(['.', 'E']) {
        out.push_str(".0");
    }
    out
}

/// A float in `var_dump()` (`serialize_precision = -1`): the shortest
/// digits, exponent form (`1.0E+20`, `1.5E-5`) as in `var_export()`, but
/// no `.0` added to a whole number (`float(1)`, `float(-0)`).
pub fn var_dump_float(value: f64) -> String {
    if let Some(s) = special(value) {
        return s.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let (digits, exponent) = decimal_digits(value, None);
    layout(value, &digits, exponent, 17, 'E')
}

/// `json_encode($float)` for a finite float (INF and NaN fail in PHP).
pub fn json_float(value: f64) -> Option<String> {
    if special(value).is_some() {
        return None;
    }
    if value == 0.0 {
        return Some(if value.is_sign_negative() { "-0" } else { "0" }.to_owned());
    }
    let (digits, exponent) = decimal_digits(value, None);
    Some(layout(value, &digits, exponent, 17, 'e'))
}

#[expect(
    clippy::cast_precision_loss,
    reason = "PHP's int and float conversions and comparisons"
)]
fn radix(s: &[u8], base: u32) -> Number {
    let mut value = Number::Int(0);
    for &b in s {
        let Some(d) = char::from(b).to_digit(base) else {
            continue;
        };
        value = match value {
            Number::Int(v) => match v
                .checked_mul(i64::from(base))
                .and_then(|v| v.checked_add(i64::from(d)))
            {
                Some(next) => Number::Int(next),
                // Exact until here; continue in float from the exact value.
                None => Number::Float(v as f64 * f64::from(base) + f64::from(d)),
            },
            Number::Float(f) => Number::Float(f * f64::from(base) + f64::from(d)),
        };
    }
    value
}

/// A float in `serialize()`: the shortest digits, exponent form from
/// 10^17 and below 1e-4 with `E`, no `.0` added; `INF`, `-INF`, `NAN`.
pub fn serialize_float(value: f64) -> String {
    if let Some(s) = special(value) {
        return s.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let (digits, exponent) = decimal_digits(value, None);
    layout(value, &digits, exponent, 17, 'E')
}

/// The int key of a float array key: truncated toward zero; NAN and
/// infinities give 0.
#[expect(
    clippy::cast_possible_truncation,
    reason = "PHP's int and float conversions and comparisons"
)]
pub const fn float_key(value: f64) -> i64 {
    if value.is_finite() { value as i64 } else { 0 }
}

/// `hexdec($string)`.
pub fn hexdec(s: &[u8]) -> Number {
    radix(s, 16)
}

/// `octdec($string)`.
pub fn octdec(s: &[u8]) -> Number {
    radix(s, 8)
}

/// `(int) $float`: truncated toward zero; NAN and infinities give 0; a
/// value outside the int range wraps modulo 2^64, as PHP 8 does on 64-bit
/// systems (`(int) 1e19` is -8446744073709551616).
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "PHP's int and float conversions and comparisons"
)]
pub fn float_to_int(value: f64) -> i64 {
    if !value.is_finite() {
        return 0;
    }
    let truncated = value.trunc();
    if truncated >= i64::MIN as f64 && truncated < i64::MAX as f64 {
        return truncated as i64;
    }
    let two_64 = 18_446_744_073_709_551_616.0_f64;
    let mut wrapped = truncated % two_64;
    if wrapped >= 9_223_372_036_854_775_808.0 {
        wrapped -= two_64;
    } else if wrapped < -9_223_372_036_854_775_808.0 {
        wrapped += two_64;
    }
    wrapped as i64
}

/// `(int) $value`. An object is 1 (PHP also warns); a resource is its
/// id.
pub fn int_cast(value: &value::Value) -> i64 {
    use crate::value::Value;
    match value {
        Value::Resource(r) => r.id(),
        Value::Null | Value::Bool(false) => 0,
        Value::Bool(true) | Value::Object(_) => 1,
        Value::Int(i) => *i,
        Value::Float(f) => float_to_int(*f),
        Value::String(s) => string_to_int(s.as_bytes()),
        Value::Array(a) => i64::from(!a.is_empty()),
    }
}

/// `(float) $value`. An object is 1.0 (PHP also warns).
#[expect(
    clippy::cast_precision_loss,
    reason = "PHP's int and float conversions and comparisons"
)]
pub fn float_cast(value: &value::Value) -> f64 {
    use crate::value::Value;
    match value {
        Value::Float(f) => *f,
        Value::Int(i) => *i as f64,
        Value::String(s) => string_to_float(s.as_bytes()),
        other => int_cast(other) as f64,
    }
}
