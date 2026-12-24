//! Replays `tests/data/objects.json` (`scripts/record.sh date`,
//! `oracle/recorders/php_date_objects.php`): the date classes as
//! `php2rs_compatibility_tools::value` objects, their properties, methods, comparisons and
//! argument errors.
//!
//! Upstream: none
#![allow(clippy::expect_used, clippy::unwrap_used)]

use std::slice;

use php2rs_compatibility_tools::date::object::{DateTime, date_of};
use php2rs_compatibility_tools::date::{DateTimeImmutable, DateTimeZone};
use php2rs_compatibility_tools::value::compare::loose_equals;
use php2rs_compatibility_tools::value::deep_clone::deep_clone;
use php2rs_compatibility_tools::value::value::same_object;
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Thrown, Value, datetime, ops};
use serde_json::{Value as Json, json};

fn data() -> Json {
    serde_json::from_str(include_str!("data/objects.json")).expect("tests/data/objects.json")
}

fn array_json(array: &PhpArray) -> Json {
    let mut map = serde_json::Map::new();
    for (key, value) in array.iter() {
        let v = match value {
            Value::Int(i) => json!(i),
            Value::String(s) => json!(String::from_utf8_lossy(s.as_bytes())),
            other => panic!("unexpected property {other:?}"),
        };
        map.insert(String::from_utf8_lossy(&key.bytes()).into_owned(), v);
    }
    Json::Object(map)
}

fn call(object: &Value, name: &str, arguments: &[Value]) -> Result<Value, Thrown> {
    let Value::Object(o) = object else {
        panic!("not an object")
    };
    o.call_method(name, arguments).expect(name)
}

fn text(value: &Value) -> String {
    String::from_utf8_lossy(value.as_string().expect("a string").as_bytes()).into_owned()
}

fn thrown(e: &Thrown) -> Json {
    json!({"class": e.class, "message": String::from_utf8_lossy(e.message.as_bytes())})
}

fn make(case: &Json) -> Value {
    let zone = DateTimeZone::new(case["zone"].as_str().unwrap()).unwrap();
    let date = DateTimeImmutable::new(case["text"].as_str().unwrap(), Some(&zone)).unwrap();
    match case["class"].as_str().unwrap() {
        "DateTime" => DateTime::object(date),
        _ => Value::new_object(date),
    }
}

#[test]
fn dates() {
    let d = data();
    for case in d["dates"].as_array().unwrap() {
        let date = make(case);
        let Value::Object(o) = &date else {
            unreachable!()
        };
        assert_eq!(o.class(), case["class"], "{case}");
        assert_eq!(array_json(&o.properties()), case["array"], "{case}");
        assert_eq!(json!(o.instance_of("DateTimeInterface")), case["interface"]);
        let format = call(&date, "format", &["c u".into()]).unwrap();
        assert_eq!(json!(text(&format)), case["format"], "{case}");
        for (method, key) in [
            ("getTimestamp", "timestamp"),
            ("getMicrosecond", "microsecond"),
            ("getOffset", "offset"),
        ] {
            let Value::Int(i) = call(&date, method, &[]).unwrap() else {
                panic!("{method}")
            };
            assert_eq!(json!(i), case[key], "{method} {case}");
        }
        let zone = call(&date, "getTimezone", &[]).unwrap();
        assert_eq!(
            json!(text(&call(&zone, "getName", &[]).unwrap())),
            case["timezone"]
        );
    }
}

#[test]
fn compare() {
    let d = data();
    let dates: Vec<Value> = d["dates"].as_array().unwrap().iter().map(make).collect();
    for case in d["compare"].as_array().unwrap() {
        let a = &dates[usize::try_from(case["a"].as_u64().unwrap()).unwrap()];
        let b = &dates[usize::try_from(case["b"].as_u64().unwrap()).unwrap()];
        let order = ops::compare(a, b);
        assert_eq!(json!(loose_equals(a, b)), case["eq"], "{case}");
        assert_eq!(json!(order.is_lt()), case["lt"], "{case}");
        assert_eq!(json!(ops::compare(b, a).is_lt()), case["gt"], "{case}");
        assert_eq!(json!(ops::spaceship(a, b)), case["cmp"], "{case}");
    }
}

#[test]
fn zones() {
    let d = data();
    for case in d["zones"].as_array().unwrap() {
        let zone = DateTimeZone::new(case["name"].as_str().unwrap()).unwrap();
        assert_eq!(array_json(&zone.properties()), case["array"], "{case}");
        let object = Value::new_object(zone);
        assert_eq!(
            json!(text(&call(&object, "getName", &[]).unwrap())),
            case["get_name"]
        );
    }
}

#[test]
fn calls() {
    let d = data();
    let paris = DateTimeZone::new("Europe/Paris").unwrap();
    let base = Value::new_object(DateTimeImmutable::new("2010-10-04 13:45", Some(&paris)).unwrap());
    for case in d["calls"].as_array().unwrap() {
        let arg = case["arg"].as_str().unwrap();
        let result = match case["call"].as_str().unwrap() {
            "setTimezone" => call(
                &base,
                "setTimezone",
                &[Value::new_object(DateTimeZone::new(arg).unwrap())],
            ),
            _ => call(&base, "modify", &[arg.into()]),
        };
        let actual = match result {
            Ok(date) => json!(date_of(&date).unwrap().format("c e")),
            Err(e) => thrown(&e),
        };
        assert_eq!(actual, case["result"], "{case}");
    }
    // modify() leaves the immutable base as it was.
    assert_eq!(
        text(&call(&base, "format", &["c".into()]).unwrap()),
        "2010-10-04T13:45:00+02:00"
    );

    let errors = &d["errors"];
    let array = Value::Array(PhpArray::new());
    let datetime = DateTime::object(DateTimeImmutable::new("2010-10-04 13:45", None).unwrap());
    for (key, result) in [
        (
            "format_array",
            call(&base, "format", slice::from_ref(&array)),
        ),
        (
            "modify_array",
            call(&base, "modify", slice::from_ref(&array)),
        ),
        (
            "set_timezone_string",
            call(&base, "setTimezone", &["UTC".into()]),
        ),
        (
            "datetime_format_array",
            call(&datetime, "format", slice::from_ref(&array)),
        ),
    ] {
        assert_eq!(thrown(&result.unwrap_err()), errors[key], "{key}");
    }
    // PHP's "" with a deprecation: refused.
    assert_eq!(errors["format_null"], json!(""));
    assert_eq!(
        call(&base, "format", &[Value::Null]).unwrap_err().class,
        "Unsupported"
    );
}

#[test]
fn mutable_datetime() {
    let date = DateTime::new(DateTimeImmutable::new("2010-10-04 13:45", None).unwrap());
    let copy = date.deep_clone();
    date.modify("-1day").unwrap();
    date.set_timezone(&DateTimeZone::new("Asia/Hong_Kong").unwrap());
    assert_eq!(
        date.get().format("Y-m-d H:i e"),
        "2010-10-03 21:45 Asia/Hong_Kong"
    );
    assert_eq!(copy.get().format("Y-m-d H:i e"), "2010-10-04 13:45 UTC");
    assert!(date.modify("Bad Date").is_err());
    assert_eq!(date.get().format("Y-m-d H:i"), "2010-10-03 21:45");
}

/// `DeepCloner` copies the date classes, as the polyfill does (its
/// instantiable classes): a new instance with the same instant and zone.
#[test]
fn deep_clone_copies_dates() {
    let date = DateTimeImmutable::new(
        "2020-01-02 03:04:05.5",
        Some(&DateTimeZone::new("UTC").unwrap()),
    )
    .unwrap();
    for value in [Value::new_object(date.clone()), DateTime::object(date)] {
        let copy = deep_clone(&value).unwrap();
        let (Value::Object(a), Value::Object(b)) = (&value, &copy) else {
            panic!()
        };
        assert!(!same_object(a, b));
        assert_eq!(a.class(), b.class());
        assert_eq!(
            date_of(&copy).unwrap().format("Y-m-d H:i:s.u e"),
            "2020-01-02 03:04:05.500000 UTC"
        );
    }
}

/// The objects of `value::datetime` have the same PHP classes.
#[test]
fn date_of_reads_the_date_objects_of_the_value_module() {
    let zones = [
        datetime::TimeZone::Utc,
        datetime::TimeZone::Zulu,
        datetime::TimeZone::Gmt,
        datetime::TimeZone::Offset(19_800),
        datetime::TimeZone::Offset(-12_600),
        datetime::TimeZone::identifier("Europe/Berlin").unwrap(),
    ];
    for zone in zones {
        let date = datetime::DateTimeImmutable::from_timestamp(1_720_000_000, 123_456, zone);
        for value in [
            datetime::DateTime::object(date.clone()),
            date.clone().object(),
        ] {
            let read = date_of(&value).expect("a date");
            for format in ["Y-m-d H:i:s.u P T e", "U"] {
                assert_eq!(read.format(format), date.format(format));
            }
            assert_eq!(
                i64::from(read.get_timezone().timezone_type()),
                date.zone().timezone_type()
            );
            // `==` between the two modules' objects.
            assert!(loose_equals(&Value::new_object(read), &value));
        }
    }
}
