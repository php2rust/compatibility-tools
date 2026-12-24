//! Replays `tests/data/diff_objects.json`, what PHP 8.4.27 answered in the
//! oracle (`scripts/record.sh date-diff-objects`,
//! `oracle/recorders/php_date_diff_objects.php`): the `DateInterval`
//! object `diff()` returns (`(array)` and `__serialize()`, with `days`) and
//! a `DatePeriod` of 4 recurrences built on it, which keeps that `days`.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{DatePeriod, DateTimeImmutable, DateTimeZone, PeriodEnd};
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Value};
use serde_json::{Map, Value as Json, json};

fn data() -> Json {
    serde_json::from_str(include_str!("data/diff_objects.json"))
        .expect("tests/data/diff_objects.json")
}

/// A PHP array of scalars as JSON.
fn to_json(array: &PhpArray) -> Json {
    let mut map = Map::new();
    for (key, value) in array.iter() {
        let value = match value {
            Value::Int(n) => json!(n),
            Value::Float(f) => json!(f),
            Value::Bool(b) => json!(b),
            Value::String(s) => json!(s.to_string_lossy()),
            _ => Json::Null,
        };
        map.insert(String::from_utf8_lossy(&key.bytes()).into_owned(), value);
    }
    Json::Object(map)
}

#[test]
fn recorded_diff_objects() {
    let data = data();
    let cases = data.as_array().expect("cases");
    assert_eq!(4, cases.len());
    for case in cases {
        let zone = DateTimeZone::new(case["zone"].as_str().expect("zone")).expect("zone");
        let from = DateTimeImmutable::new(case["from"].as_str().expect("from"), Some(&zone))
            .expect("from");
        let to = DateTimeImmutable::new(case["to"].as_str().expect("to"), Some(&zone)).expect("to");
        let diff = from.diff(&to).expect("diff");
        assert_eq!(to_json(&diff.properties()), case["properties"], "{case}");
        assert_eq!(to_json(&diff.properties()), case["serialize"], "{case}");

        let period = DatePeriod::from_values(
            &Value::new_object(from),
            &Value::new_object(diff),
            &PeriodEnd::Recurrences(4),
            0,
        )
        .expect("a start date and an interval")
        .expect("period");
        let Value::Object(interval) = period.get_date_interval() else {
            panic!("an interval object");
        };
        assert_eq!(
            to_json(&interval.properties()),
            case["period_interval"],
            "{case}"
        );
        assert_eq!(
            to_json(&interval.properties()),
            case["period_property"],
            "{case}"
        );
        assert_eq!(json!(period.recurrences()), case["period_recurrences"]);
    }
}
