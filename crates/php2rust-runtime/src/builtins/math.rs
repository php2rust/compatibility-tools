use std::cmp::Ordering;
use std::f64::consts::PI;

use super::{array_arg, float_arg, int_arg, number_arg};
use crate::context::Context;
use crate::error::{PhpError, PhpResult};
use crate::format::split_scientific;
use crate::numeric::Number;
use crate::{Value, rt};

/// PHP's `round()`: pre-rounds to 15 significant digits so that values like
/// 1.005 (stored as 1.00499999...) round the way a person expects, then
/// rounds half away from zero.
pub(crate) fn php_round(value: f64, places: i64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        return value;
    }
    let places = i32::try_from(places.clamp(-400, 400)).unwrap_or_default();
    let sci = format!("{:.14e}", value.abs());
    let (mantissa, exponent) = split_scientific(&sci);
    let digits: Vec<u64> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| u64::from(b - b'0'))
        .collect();
    let Ok(keep) = usize::try_from(exponent + 1 + places) else {
        return 0.0_f64.copysign(value);
    };
    if keep >= digits.len() {
        return value;
    }
    let kept = digits[..keep].iter().fold(0u64, |acc, d| acc * 10 + d);
    let rounded = kept + u64::from(digits[keep] >= 5);
    // `keep` digits from exponent + 1 down leave the last one at 10^-places.
    let scale = -places;
    let result: f64 = format!("{rounded}e{scale}")
        .parse()
        .unwrap_or_else(|_| value.abs());
    result.copysign(value)
}

fn number_value(n: Number) -> Value {
    Value::from(n)
}

/// PHP's [`abs()`](https://www.php.net/manual/en/function.abs.php).
pub fn abs(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    Ok(match number_arg("abs", args, 0, "num", ctx)? {
        Number::Int(i) => i
            .checked_abs()
            // Only i64::MIN overflows: abs(PHP_INT_MIN) is the float 2^63.
            .map_or(Value::Float(2.0_f64.powi(63)), Value::Int),
        Number::Float(f) => Value::Float(f.abs()),
    })
}

fn extremum(func: &str, args: &[Value], want: Ordering) -> PhpResult<Value> {
    let values: Vec<&Value> = if args.len() == 1 {
        let a = array_arg(func, args, 0, "value")?;
        if a.is_empty() {
            return Err(PhpError::value_error(format!(
                "{func}(): Argument #1 ($value) must contain at least one element"
            )));
        }
        a.values().collect()
    } else {
        args.iter().collect()
    };
    let mut best = values[0];
    for v in &values[1..] {
        if rt::compare(v, best) == want {
            best = v;
        }
    }
    Ok(best.clone())
}

/// PHP's [`max()`](https://www.php.net/manual/en/function.max.php).
pub fn max(args: &[Value], _ctx: &mut Context) -> PhpResult<Value> {
    extremum("max", args, Ordering::Greater)
}

/// PHP's [`min()`](https://www.php.net/manual/en/function.min.php).
pub fn min(args: &[Value], _ctx: &mut Context) -> PhpResult<Value> {
    extremum("min", args, Ordering::Less)
}

/// PHP's [`floor()`](https://www.php.net/manual/en/function.floor.php).
pub fn floor(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    Ok(Value::Float(
        number_arg("floor", args, 0, "num", ctx)?.as_f64().floor(),
    ))
}

/// PHP's [`ceil()`](https://www.php.net/manual/en/function.ceil.php).
pub fn ceil(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    Ok(Value::Float(
        number_arg("ceil", args, 0, "num", ctx)?.as_f64().ceil(),
    ))
}

/// PHP's [`round()`](https://www.php.net/manual/en/function.round.php).
pub fn round(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    let num = number_arg("round", args, 0, "num", ctx)?;
    let places = if args.len() > 1 {
        int_arg("round", args, 1, "precision", ctx)?
    } else {
        0
    };
    Ok(Value::Float(php_round(num.as_f64(), places)))
}

/// PHP's [`intdiv()`](https://www.php.net/manual/en/function.intdiv.php).
pub fn intdiv(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    let a = int_arg("intdiv", args, 0, "num1", ctx)?;
    let b = int_arg("intdiv", args, 1, "num2", ctx)?;
    if b == 0 {
        return Err(PhpError::division_by_zero("Division by zero"));
    }
    a.checked_div(b).map(Value::Int).ok_or_else(|| {
        PhpError::arithmetic_error("Division of PHP_INT_MIN by -1 is not an integer")
    })
}

/// PHP's [`fmod()`](https://www.php.net/manual/en/function.fmod.php).
pub fn fmod(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    let x = float_arg("fmod", args, 0, "num1", ctx)?;
    let y = float_arg("fmod", args, 1, "num2", ctx)?;
    Ok(Value::Float(x % y))
}

/// PHP's [`sqrt()`](https://www.php.net/manual/en/function.sqrt.php).
pub fn sqrt(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    Ok(Value::Float(float_arg("sqrt", args, 0, "num", ctx)?.sqrt()))
}

/// PHP's [`pow()`](https://www.php.net/manual/en/function.pow.php).
pub fn pow(args: &[Value], ctx: &mut Context) -> PhpResult<Value> {
    let base = number_value(number_arg("pow", args, 0, "num", ctx)?);
    let exp = number_value(number_arg("pow", args, 1, "exponent", ctx)?);
    rt::pow(&base, &exp, ctx)
}

/// PHP's [`pi()`](https://www.php.net/manual/en/function.pi.php).
pub const fn pi(_args: &[Value], _ctx: &mut Context) -> PhpResult<Value> {
    Ok(Value::Float(PI))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::php_round;

    #[rstest]
    #[case::two_places(1.23456, 2, 1.23)]
    #[case::half_up(2.5, 0, 3.0)]
    #[case::half_away_from_zero(-2.5, 0, -3.0)]
    #[case::pre_rounding(1.005, 2, 1.01)]
    #[case::half(0.5, 0, 1.0)]
    #[case::below_half(0.4, 0, 0.0)]
    #[case::carry(9.99, 1, 10.0)]
    #[case::negative_places(1234.0, -2, 1200.0)]
    #[case::large(1_234_567.891, 2, 1_234_567.89)]
    fn rounds_like_php(#[case] value: f64, #[case] places: i64, #[case] expected: f64) {
        assert_eq!(php_round(value, places), expected);
    }
}
