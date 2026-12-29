//! `createFromFormat()` with formats and texts of a fixed seed, against
//! the answers of PHP 8.4.27 (`oracle/recorders/php_date_from_format.php`).
//!
//! Upstream: none

#![allow(clippy::unwrap_used, reason = "a panic is a test failure")]

use std::collections::BTreeMap;
use std::{env, fs};

use php2rs_compatibility_tools::date::{DateTimeImmutable, DateTimeZone, FormatError, LastErrors};
use serde_json::{Value, json};

/// A PHP array of positions and messages, which is a JSON list when the
/// positions are 0, 1, ...
fn messages(value: &Value) -> BTreeMap<usize, String> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    match value {
        Value::Array(list) => list.iter().map(text).enumerate().collect(),
        Value::Object(map) => map
            .iter()
            .map(|(at, message)| (at.parse().unwrap(), text(message)))
            .collect(),
        _ => panic!("{value}"),
    }
}

/// `getLastErrors()`; `false` is an empty answer.
fn last_errors(value: &Value) -> LastErrors {
    let count = |name: &str| usize::try_from(value[name].as_u64().unwrap()).unwrap();
    if value.is_null() {
        return LastErrors::default();
    }
    LastErrors {
        warning_count: count("warning_count"),
        warnings: messages(&value["warnings"]),
        error_count: count("error_count"),
        errors: messages(&value["errors"]),
    }
}

#[test]
fn formats_and_texts() {
    let file =
        env::var("DATE_FORMATS").unwrap_or_else(|_| "tests/date/data/from_format.json".to_owned());
    let recorded: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    let zone = DateTimeZone::new(recorded["zone"].as_str().unwrap()).unwrap();
    let mut failed = Vec::new();
    let cases = recorded["cases"].as_array().unwrap();
    for case in cases {
        let [format, text] = [0, 1].map(|at| case[at].as_str().unwrap());
        let answer = DateTimeImmutable::create_from_format_with_errors(format, text, Some(&zone));
        let (given, notices) = match answer {
            Ok((date, notices)) => (
                json!([
                    date.format("Y-m-d H:i:s.u e"),
                    date.get_timezone().timezone_type()
                ]),
                notices,
            ),
            Err(FormatError::Failed(notices)) => (Value::Null, notices),
            Err(FormatError::Date(error)) => (json!(error.to_string()), LastErrors::default()),
        };
        if given != case[2] || notices != last_errors(&case[3]) {
            failed.push(format!(
                "{format:?} {text:?}\n  {given} {notices:?}\n  {case}"
            ));
        }
    }
    failed.sort_by_key(String::len);
    failed.truncate(12);
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert!(cases.len() > 3000);
}
