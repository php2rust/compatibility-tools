//! The methods of the date classes, and of `DateInterval`, as calls with PHP
//! values: what templates and other callers of [`PhpObject::call_method`]
//! use. The recorded cases are in `tests/date/data/methods.json`
//! (`scripts/record.sh date-methods`).
//!
//! [`PhpObject::call_method`]: crate::value::PhpObject::call_method
//!
//! Upstream: none

use super::object::{date_of, thrown, zone_of};
use super::period::PeriodInterval;
use super::{DateError, DateTimeImmutable};
use crate::value::date_interval::DateInterval;
use crate::value::numeric::is_numeric;
use crate::value::{PhpString, Thrown, Value, ops};

/// The names of the methods that both date classes have here.
pub const METHODS: [&str; 15] = [
    "format",
    "getTimestamp",
    "getMicrosecond",
    "getOffset",
    "getTimezone",
    "diff",
    "setTimezone",
    "modify",
    "setTimestamp",
    "setDate",
    "setISODate",
    "setTime",
    "setMicrosecond",
    "add",
    "sub",
];

/// What a method of a date gives.
pub enum Answer {
    /// A value that is not a date of the same class.
    Value(Value),
    /// The changed date: `DateTime` takes it and gives itself,
    /// `DateTimeImmutable` gives a new object.
    Changed(DateTimeImmutable),
}

/// The arguments of a call.
struct Call<'a> {
    class: &'a str,
    method: &'static str,
    arguments: &'a [Value],
}

impl Call<'_> {
    fn error(&self, position: usize, name: &str, expected: &str) -> Thrown {
        let given = self.arguments.get(position - 1).unwrap_or(&Value::Null);
        let message = format!(
            "{}::{}(): Argument #{position} (${name}) must be of type {expected}, {} given",
            self.class,
            self.method,
            given.debug_type()
        );
        Thrown::new("TypeError", message, 0)
    }

    /// Refuses a call with a wrong number of arguments.
    fn check(&self, least: usize, most: usize) -> Result<(), Thrown> {
        let given = self.arguments.len();
        let (limit, expected) = if given < least {
            (if least == most { "exactly" } else { "at least" }, least)
        } else if given > most {
            (if least == most { "exactly" } else { "at most" }, most)
        } else {
            return Ok(());
        };
        let noun = if expected == 1 {
            "argument"
        } else {
            "arguments"
        };
        let message = format!(
            "{}::{}() expects {limit} {expected} {noun}, {given} given",
            self.class, self.method
        );
        Err(Thrown::new("ArgumentCountError", message, 0))
    }

    fn string(&self, position: usize, name: &str) -> Result<String, Thrown> {
        match self.arguments.get(position - 1) {
            // PHP reads null as "" with a deprecation, which this crate does
            // not raise: refused.
            None | Some(Value::Null) => Err(Thrown::new(
                "Unsupported",
                format!(
                    "{}::{}(): a null argument is not supported by this port",
                    self.class, self.method
                ),
                0,
            )),
            Some(value @ (Value::String(_) | Value::Int(_) | Value::Float(_) | Value::Bool(_))) => {
                value
                    .to_php_string()
                    .map(|text| text.to_string_lossy().into_owned())
                    .ok_or_else(|| self.error(position, name, "string"))
            }
            Some(_) => Err(self.error(position, name, "string")),
        }
    }

    fn int(&self, position: usize, name: &str, default: i64) -> Result<i64, Thrown> {
        match self.arguments.get(position - 1) {
            None => Ok(default),
            Some(value @ (Value::Int(_) | Value::Bool(_))) => Ok(ops::to_int(value)),
            Some(value @ Value::Float(number)) if number.fract() == 0.0 => Ok(ops::to_int(value)),
            Some(value @ Value::String(text)) if is_numeric(text.as_bytes()) => {
                Ok(ops::to_int(value))
            }
            Some(_) => Err(self.error(position, name, "int")),
        }
    }

    fn interval(&self) -> Result<PeriodInterval, Thrown> {
        self.check(1, 1)?;
        PeriodInterval::of(&self.arguments[0])
            .ok_or_else(|| self.error(1, "interval", "DateInterval"))
    }

    /// The date of a change, or its error with the name of the class.
    fn changed(&self, date: Result<DateTimeImmutable, DateError>) -> Result<Answer, Thrown> {
        date.map(Answer::Changed).map_err(|error| {
            let thrown = thrown(&error);
            let message = thrown.message.to_string_lossy();
            match message.strip_prefix("DateTimeImmutable::") {
                Some(rest) => {
                    Thrown::new(thrown.class.clone(), format!("{}::{rest}", self.class), 0)
                }
                None => thrown,
            }
        })
    }
}

/// Calls a method of a date of the class `class`; `None` when there is no
/// such method.
pub fn call(
    class: &str,
    date: &DateTimeImmutable,
    name: &str,
    arguments: &[Value],
) -> Option<Result<Answer, Thrown>> {
    let method = METHODS.iter().find(|m| m.eq_ignore_ascii_case(name))?;
    let call = Call {
        class,
        method,
        arguments,
    };
    Some(match *method {
        "format" | "getTimestamp" | "getMicrosecond" | "getOffset" | "getTimezone" | "diff" => {
            read(&call, date).map(Answer::Value)
        }
        "setTimezone" | "modify" | "add" | "sub" => shifted(&call, date),
        _ => with_fields(&call, date),
    })
}

fn read(call: &Call<'_>, date: &DateTimeImmutable) -> Result<Value, Thrown> {
    Ok(match call.method {
        "format" => PhpString::from(date.format(&call.string(1, "format")?)).into(),
        "getTimestamp" => date.get_timestamp().into(),
        "getMicrosecond" => i64::from(date.get_microsecond()).into(),
        "getOffset" => i64::from(date.get_offset()).into(),
        "getTimezone" => Value::new_object(date.get_timezone()),
        _ => {
            call.check(1, 2)?;
            let target = date_of(&call.arguments[0])
                .ok_or_else(|| call.error(1, "targetObject", "DateTimeInterface"))?;
            let mut diff = date.diff(&target).map_err(|error| thrown(&error))?;
            if call.arguments.get(1).is_some_and(Value::is_truthy) {
                diff.interval.invert = false;
            }
            Value::new_object(diff)
        }
    })
}

fn shifted(call: &Call<'_>, date: &DateTimeImmutable) -> Result<Answer, Thrown> {
    let date = match call.method {
        "setTimezone" => {
            call.check(1, 1)?;
            let zone = zone_of(&call.arguments[0])
                .ok_or_else(|| call.error(1, "timezone", "DateTimeZone"))?;
            Ok(date.set_timezone(&zone))
        }
        "modify" => date.modify(&call.string(1, "modifier")?),
        "add" => match call.interval()? {
            PeriodInterval::Iso(interval) => date.add(&interval),
            PeriodInterval::Relative(interval) => date.add_relative(&interval),
        },
        _ => match call.interval()? {
            PeriodInterval::Iso(interval) => date.sub(&interval),
            PeriodInterval::Relative(interval) => date.sub_relative(&interval),
        },
    };
    call.changed(date)
}

fn with_fields(call: &Call<'_>, date: &DateTimeImmutable) -> Result<Answer, Thrown> {
    let date = match call.method {
        "setTimestamp" => {
            call.check(1, 1)?;
            Ok(date.set_timestamp(call.int(1, "timestamp", 0)?))
        }
        "setDate" => {
            call.check(3, 3)?;
            let (year, month) = (call.int(1, "year", 0)?, call.int(2, "month", 0)?);
            date.set_date(year, month, call.int(3, "day", 0)?)
        }
        "setISODate" => {
            call.check(2, 3)?;
            let (year, week) = (call.int(1, "year", 0)?, call.int(2, "week", 0)?);
            date.set_iso_date(year, week, call.int(3, "dayOfWeek", 1)?)
        }
        "setTime" => {
            call.check(2, 4)?;
            let (hour, minute) = (call.int(1, "hour", 0)?, call.int(2, "minute", 0)?);
            let (second, microsecond) = (call.int(3, "second", 0)?, call.int(4, "microsecond", 0)?);
            date.set_time(hour, minute, second, microsecond)
        }
        _ => {
            call.check(1, 1)?;
            date.set_microsecond(call.int(1, "microsecond", 0)?)
        }
    };
    call.changed(date)
}

/// `DateInterval::format()` as a call; `None` for another name. `days` is
/// the property of an interval that `diff()` made.
pub fn call_interval(
    interval: &DateInterval,
    days: Option<i64>,
    name: &str,
    arguments: &[Value],
) -> Option<Result<Value, Thrown>> {
    let call = Call {
        class: DateInterval::CLASS,
        method: "format",
        arguments,
    };
    name.eq_ignore_ascii_case(call.method).then(|| {
        let format = call.string(1, "format")?;
        Ok(PhpString::from(interval.format_with_days(&format, days)).into())
    })
}
