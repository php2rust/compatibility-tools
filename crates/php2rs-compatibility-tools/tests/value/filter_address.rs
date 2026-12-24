//! `filter_var()` with `FILTER_VALIDATE_EMAIL`, `FILTER_VALIDATE_URL` and
//! `FILTER_VALIDATE_IP` against PHP 8.4.27's answers recorded by
//! `oracle/recorders/filter_var_address.php`
//! (`scripts/record.sh value-filter-address`): the "answered" inputs give
//! PHP's result, the "refused" ones `Unsupported`.
//!
//! Upstream: none

use php2rs_compatibility_tools::value::filter::filter_var;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpString, Value, vectors};
use serde_json::Value as Json;

type TestResult = Result<(), vectors::Error>;

fn data() -> Result<Json, vectors::Error> {
    Ok(serde_json::from_str(include_str!(
        "data/filter_address.json"
    ))?)
}

/// A recorded JSON value as PHP's: objects are arrays with string keys
/// (`json_encode()` of arrays that are not lists).
fn php(json: &Json) -> Result<Value, vectors::Error> {
    Ok(match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => Value::Int(n.as_i64().ok_or("an int")?),
        Json::String(s) => Value::String(PhpString::from(s.as_str())),
        Json::Array(items) => {
            let mut array = PhpArray::new();
            for item in items {
                let _ = array.push(php(item)?);
            }
            Value::Array(array)
        }
        Json::Object(map) => {
            let mut array = PhpArray::new();
            for (key, item) in map {
                array.insert(Key::from(key.as_str()), php(item)?);
            }
            Value::Array(array)
        }
    })
}

#[test]
fn answered_inputs_match_php() -> TestResult {
    let data = data()?;
    let cases = data["answered"].as_array().ok_or("answered")?;
    let mut differ = Vec::new();
    for case in cases {
        let (value, options, expected) = (php(&case[0])?, php(&case[2])?, php(&case[3])?);
        let filter = case[1].as_i64().ok_or("filter")?;
        match filter_var(&value, filter, &options) {
            Ok(actual) if actual == expected => {}
            actual => differ.push(format!(
                "{value:?} {filter} {options:?}: PHP {expected:?}, Rust {actual:?}"
            )),
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        cases.len(),
        differ[..differ.len().min(40)].join("\n")
    );
    Ok(())
}

#[test]
fn refused_inputs_are_unsupported() -> TestResult {
    let data = data()?;
    let mut answered = Vec::new();
    for case in data["refused"].as_array().ok_or("refused")? {
        let (value, options) = (php(&case[0])?, php(&case[2])?);
        let filter = case[1].as_i64().ok_or("filter")?;
        if let Ok(actual) = filter_var(&value, filter, &options) {
            answered.push(format!("{value:?} {filter} {options:?}: {actual:?}"));
        }
    }
    assert!(answered.is_empty(), "answered:\n{}", answered.join("\n"));
    Ok(())
}
