//! `set_error_handler()`, the "Array to string conversion" `E_WARNING` and
//! `trigger_error()` with `E_USER_DEPRECATED`,
//! recorded from PHP 8.4.27 (`tests/data/error_handler.json`,
//! `oracle/recorders/php_value_error_handler.php`).
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::cell::{Cell, RefCell};

use php2rs_compatibility_tools::value::error_handler::{
    self, E_DEPRECATED, E_NOTICE, E_USER_DEPRECATED, E_WARNING, ErrorLevel,
};
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value, ops};
use rstest::rstest;
use serde_json::Value as Json;

fn recorded() -> Json {
    serde_json::from_str(include_str!("data/error_handler.json")).unwrap()
}

fn value(name: &str) -> Value {
    let mut array = PhpArray::new();
    match name {
        "empty" => {}
        "list" => {
            let _ = array.push(Value::Int(1));
            let _ = array.push(Value::Int(2));
        }
        "map" => array.insert("a", Value::Int(1)),
        other => panic!("no value {other}"),
    }
    Value::Array(array)
}

fn operate(operation: &str, value: &Value) -> Result<Value, Thrown> {
    let x = Value::from("x");
    match operation {
        "cast" => ops::to_string(value).map(Value::String),
        "concat_left" => ops::concat(value, &x),
        "concat_right" => ops::concat(&x, value),
        other => panic!("no operation {other}"),
    }
}

/// The recorder's `outcome()`.
fn outcome(result: Result<Value, Thrown>) -> Json {
    match result {
        Ok(Value::String(s)) => serde_json::json!(["result", s.to_string_lossy()]),
        Ok(other) => panic!("not a string: {other:?}"),
        Err(e) => serde_json::json!([
            "thrown",
            e.class,
            e.message.to_string_lossy(),
            (e.class == "ErrorException").then_some(E_WARNING)
        ]),
    }
}

thread_local! {
    /// The recorder's `$seen`.
    static SEEN: RefCell<Vec<(i64, String)>> = const { RefCell::new(Vec::new()) };
    static CALLS: Cell<i64> = const { Cell::new(0) };
}

/// The recorder's recording handler: `$seen[] = [$type, $message]; return true;`.
#[expect(clippy::unnecessary_wraps, reason = "an error handler's signature")]
fn record(error: &error_handler::Error) -> Result<bool, Thrown> {
    SEEN.with(|s| {
        s.borrow_mut().push((
            error.level.constant(),
            error.message.to_string_lossy().into_owned(),
        ));
    });
    Ok(true)
}

fn seen() -> Json {
    serde_json::json!(SEEN.with(RefCell::take))
}

#[test]
fn constants_are_php_values() {
    let recorded = recorded();
    assert_eq!(recorded["E_WARNING"], E_WARNING);
    assert_eq!(recorded["E_NOTICE"], E_NOTICE);
    assert_eq!(recorded["E_DEPRECATED"], E_DEPRECATED);
    assert_eq!(recorded["E_USER_DEPRECATED"], E_USER_DEPRECATED);
    assert_eq!(ErrorLevel::Warning.constant(), E_WARNING);
    assert_eq!(ErrorLevel::UserDeprecated.constant(), E_USER_DEPRECATED);
}

/// The recorder's `outcome()` of `trigger_error()`, which returns true.
fn trigger_outcome(result: Result<(), Thrown>) -> Json {
    match result {
        Ok(()) => serde_json::json!(["result", true]),
        Err(e) => serde_json::json!(["thrown", e.class, e.message.to_string_lossy(), e.code]),
    }
}

/// `trigger_error('A deprecation', E_USER_DEPRECATED)` under a handler
/// that throws an `ErrorException` with the level as its severity.
fn throwing(levels: i64) -> Json {
    trigger_outcome(error_handler::with_handler(
        levels,
        |error| {
            Err(Thrown::new(
                "ErrorException",
                error.message.clone(),
                error.level.constant(),
            ))
        },
        || error_handler::user_deprecated("A deprecation"),
    ))
}

/// The same under the recording handler: the outcome and what it saw.
fn handled(levels: i64) -> Json {
    SEEN.with(|s| s.borrow_mut().clear());
    let outcome = trigger_outcome(error_handler::with_handler(levels, record, || {
        error_handler::user_deprecated("A deprecation")
    }));
    serde_json::json!([outcome, seen()])
}

#[rstest]
#[case::no_handler(
    "no_handler",
    trigger_outcome(error_handler::user_deprecated("A deprecation"))
)]
#[case::handled_all("handled_all", handled(error_handler::E_ALL))]
#[case::throwing_all("throwing_all", throwing(error_handler::E_ALL))]
#[case::handled_user_deprecated("handled_user_deprecated", handled(E_USER_DEPRECATED))]
#[case::throwing_user_deprecated("throwing_user_deprecated", throwing(E_USER_DEPRECATED))]
#[case::handled_deprecated("handled_deprecated", handled(E_DEPRECATED))]
#[case::throwing_deprecated("throwing_deprecated", throwing(E_DEPRECATED))]
fn trigger_error_user_deprecated(#[case] name: &str, #[case] actual: Json) {
    assert_eq!(actual, recorded()["user_deprecated"][name]);
}

#[rstest]
#[case::no_handler("no_handler")]
#[case::throwing("throwing")]
#[case::handled("handled")]
#[case::masked("masked")]
fn array_to_string_conversion(#[case] mode: &str) {
    for case in recorded()["cases"].as_array().unwrap() {
        let operation = case["operation"].as_str().unwrap();
        let value = value(case["value"].as_str().unwrap());
        let label = format!("{operation} {}", case["value"]);
        SEEN.with(|s| s.borrow_mut().clear());
        let actual = match mode {
            "no_handler" => outcome(operate(operation, &value)),
            "throwing" => outcome(error_handler::with_handler(
                error_handler::E_ALL,
                |error| Err(Thrown::new("ErrorException", error.message.clone(), 0)),
                || operate(operation, &value),
            )),
            "handled" => serde_json::json!([
                outcome(error_handler::with_handler(
                    error_handler::E_ALL,
                    record,
                    || { operate(operation, &value) }
                )),
                seen()
            ]),
            "masked" => serde_json::json!([
                outcome(error_handler::with_handler(
                    E_NOTICE | E_DEPRECATED,
                    record,
                    || { operate(operation, &value) }
                )),
                seen()
            ]),
            other => panic!("no mode {other}"),
        };
        assert_eq!(actual, case[mode], "{label}");
    }
}

#[test]
fn collect_gathers_the_errors_a_closure_raises() {
    let (result, errors) = error_handler::collect(|| ops::to_string(&value("list")));
    assert_eq!(result.unwrap().as_bytes(), b"Array");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].level, ErrorLevel::Warning);
    assert_eq!(errors[0].message.as_bytes(), b"Array to string conversion");
}

#[test]
fn the_handler_is_restored_and_not_reentered() {
    let result = error_handler::with_handler(
        error_handler::E_ALL,
        |_| {
            CALLS.with(|c| c.set(c.get() + 1));
            // an error raised inside the handler does not reach it again
            error_handler::trigger(ErrorLevel::Warning, "inner")?;
            Ok(true)
        },
        || ops::to_string(&value("empty")),
    );
    assert!(result.is_ok());
    assert_eq!(CALLS.with(Cell::get), 1);
    // outside with_handler(), no handler: the conversion is silent
    assert!(ops::to_string(&value("empty")).is_ok());
    assert_eq!(CALLS.with(Cell::get), 1);
}
