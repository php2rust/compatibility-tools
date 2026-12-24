//! `MessageFormatter` against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_message_formatter.php` (`scripts/record.sh
//! intl-format-message`): the constructor's exception, `getPattern()`, and
//! `format()`'s result or its `false` with `getErrorCode()` and
//! `getErrorMessage()`. A case this port refuses
//! (`MessageError::Unsupported`) is counted, not compared.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::env;

use php2rs_compatibility_tools::intl_format::{MessageError, MessageFormatter};
use php2rs_compatibility_tools::value::datetime::{DateTimeImmutable, Fields, TimeZone};
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Value};
use serde_json::{Value as Json, json};

/// `new stdClass()`: no `__toString()`.
#[derive(Debug)]
struct StdClass;

impl PhpObject for StdClass {
    fn class(&self) -> &'static str {
        "stdClass"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }
}

fn data() -> Json {
    serde_json::from_str(include_str!("data/message_formatter.json")).unwrap()
}

/// A value as the recorder encodes it.
fn value(v: &Json) -> Value {
    match v {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => n
            .as_i64()
            .map_or_else(|| Value::Float(n.as_f64().unwrap()), Value::Int),
        Json::String(s) => Value::from(s.as_str()),
        Json::Object(o) => {
            if let Some(date) = o.get("date") {
                date_value(date.as_str().unwrap())
            } else if let Some(f) = o.get("float") {
                Value::Float(match f.as_str().unwrap() {
                    "INF" => f64::INFINITY,
                    "-INF" => f64::NEG_INFINITY,
                    "NAN" => f64::NAN,
                    "-0.0" => -0.0,
                    other => other.parse().unwrap(),
                })
            } else if let Some(items) = o.get("array") {
                let mut array = PhpArray::new();
                for item in items.as_array().unwrap() {
                    array.push(value(item)).unwrap();
                }
                Value::Array(array)
            } else {
                Value::new_object(StdClass)
            }
        }
        Json::Array(_) => panic!("value {v}"),
    }
}

/// `new DateTimeImmutable("YYYY-MM-DDTHH:MM:SS+00:00")`.
fn date_value(text: &str) -> Value {
    let field = |a: usize, b: usize| text[a..b].parse::<i64>().unwrap();
    assert!(text.ends_with("+00:00"), "{text}");
    let fields = Fields {
        year: field(0, 4),
        month: field(5, 7),
        day: field(8, 10),
        hour: field(11, 13),
        minute: field(14, 16),
        second: field(17, 19),
        microsecond: 0,
    };
    DateTimeImmutable::from_fields(fields, TimeZone::Utc).object()
}

fn arguments(args: &Json) -> PhpArray {
    let mut array = PhpArray::new();
    for pair in args.as_array().unwrap() {
        let v = value(&pair[1]);
        match &pair[0] {
            Json::Number(n) => array.insert(n.as_i64().unwrap(), v),
            Json::String(s) => array.insert(s.as_str(), v),
            other => panic!("key {other}"),
        }
    }
    array
}

/// The port's answer, in the recorder's shape; `Err` for a refusal.
fn answer(case: &Json) -> Result<Json, String> {
    let locale = case["locale"].as_str().unwrap();
    let pattern = case["pattern"].as_str().unwrap();
    let formatter = match MessageFormatter::new(Some(locale), pattern) {
        Ok(f) => f,
        Err(MessageError::Intl { code, message }) => {
            return Ok(
                json!({"construct": {"class": "IntlException", "message": message, "code": code, "error": message}}),
            );
        }
        Err(e) => return Err(e.to_string()),
    };
    let mut out = json!({"construct": null, "pattern_back": formatter.get_pattern()});
    match formatter.format(&arguments(&case["args"])) {
        Ok(Some(text)) => out["result"] = json!(text),
        Ok(None) => {
            out["result"] = json!(false);
            out["code"] = json!(formatter.get_error_code());
            out["error"] = json!(formatter.get_error_message());
        }
        Err(MessageError::Error(message)) => {
            out["result"] = Json::Null;
            out["throws"] = json!({"class": "Error", "message": message});
        }
        Err(e) => return Err(e.to_string()),
    }
    Ok(out)
}

/// What the recorder wrote, without the fields the port does not
/// answer (the arguments, PHP's warnings).
fn expected(case: &Json) -> Json {
    let mut want = case.clone();
    let o = want.as_object_mut().unwrap();
    for key in ["locale", "pattern", "args", "warnings"] {
        o.remove(key);
    }
    want
}

#[test]
fn message_formatter() {
    let data = data();
    let mut ok = 0;
    let mut refused = BTreeMap::<String, usize>::new();
    let mut failures = Vec::new();
    for case in data["cases"].as_array().unwrap() {
        let ctx = format!(
            "{} {:?} {}",
            case["locale"],
            case["pattern"].as_str().unwrap(),
            case["args"]
        );
        match answer(case) {
            Err(why) => *refused.entry(why).or_default() += 1,
            Ok(got) if got == expected(case) => ok += 1,
            Ok(got) => failures.push(format!(
                "{ctx}\n    php  {}\n    port {got}",
                expected(case)
            )),
        }
    }
    eprintln!(
        "message_formatter: {ok} match, {} refused, {} differ",
        refused.values().sum::<usize>(),
        failures.len()
    );
    let show = env::var("SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    for f in failures.iter().take(show) {
        eprintln!("  {f}");
    }
    if env::var_os("REFUSED").is_some() {
        for (why, n) in &refused {
            eprintln!("  refused {n}: {why}");
        }
    }
    assert_eq!(failures, Vec::<String>::new());
}
