//! Replays `tests/data/period.json`, what PHP 8.4.27 answered in the
//! oracle (`scripts/record.sh date-period`,
//! `oracle/recorders/php_date_period.php`): `new DatePeriod()` with each
//! start date, interval, end (a date or a number of recurrences) and
//! options, through the object as PHP code sees it: `foreach` (at most 8
//! dates), the properties, the getters and `(array)`.
//!
//! A case outside what the port computes is refused
//! (`DateError::Unsupported`); the test pins how many recorded cases are
//! refused.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::object::DateTime;
use php2rs_compatibility_tools::date::{
    DateError, DatePeriod, DateTimeImmutable, DateTimeZone, PeriodEnd, PeriodInterval,
    RelativeInterval,
};
use php2rs_compatibility_tools::value::date_interval::DateInterval;
use php2rs_compatibility_tools::value::{Key, PhpObject, Thrown, Value};
use serde_json::{Value as Json, json};

const F: &str = "Y-m-d H:i:s.u P e";

fn data() -> Json {
    serde_json::from_str(include_str!("data/period.json")).expect("tests/data/period.json")
}

/// `new $class($text, new DateTimeZone($zone))`.
fn date(class: &str, text: &str, zone: &str) -> Value {
    let zone = DateTimeZone::new(zone).expect("zone");
    let date = DateTimeImmutable::new(text, Some(&zone)).expect("date");
    if class == "DateTime" {
        DateTime::object(date)
    } else {
        Value::new_object(date)
    }
}

fn str_of(value: &Json) -> &str {
    value.as_str().expect("string")
}

/// `[$d::class, $d->format(F)]`, or null.
fn date_json(value: &Value) -> Json {
    match value {
        Value::Object(o) => {
            let formatted = o
                .call_method("format", &[Value::from(F)])
                .expect("format()")
                .expect("format()");
            json!([
                o.class(),
                formatted.to_php_string().expect("a string").to_string()
            ])
        }
        _ => Json::Null,
    }
}

fn int_json(value: &Value) -> Json {
    match value {
        Value::Int(i) => json!(i),
        Value::Bool(b) => json!(b),
        _ => Json::Null,
    }
}

fn run(period: &DatePeriod) -> Result<Json, Thrown> {
    let mut dates = Vec::new();
    let mut iterator = period.iterator().expect("Traversable")?;
    iterator.rewind()?;
    while dates.len() < 8 && iterator.valid()? {
        let (key, date) = (iterator.key()?, iterator.current()?);
        let Json::Array(mut entry) = date_json(&date) else {
            panic!("a date");
        };
        entry.insert(0, int_json(&key));
        dates.push(Json::Array(entry));
        if dates.len() < 8 {
            iterator.next()?;
        }
    }
    let interval = period.get_date_interval();
    let Value::Object(i) = &interval else {
        panic!("an interval");
    };
    let field = |name: &str| i.property(name.as_bytes()).unwrap_or(Value::Int(0));
    #[expect(clippy::cast_possible_truncation, reason = "microseconds below 10^6")]
    let f = match field("f") {
        Value::Float(f) => (f * 1e6).round() as i64,
        _ => 0,
    };
    let call = |name: &str| period.call_method(name, &[]).expect(name).expect(name);
    Ok(json!({
        "dates": dates,
        "recurrences": int_json(&period.property(b"recurrences").expect("recurrences")),
        "get_recurrences": int_json(&call("getRecurrences")),
        "include_start_date": int_json(period.properties().get(&Key::from("include_start_date")).expect("include_start_date")),
        "include_end_date": int_json(period.properties().get(&Key::from("include_end_date")).expect("include_end_date")),
        "start": date_json(&call("getStartDate")),
        "end": date_json(&call("getEndDate")),
        "interval": [
            int_json(&field("y")), int_json(&field("m")), int_json(&field("d")),
            int_json(&field("h")), int_json(&field("i")), int_json(&field("s")),
            f, int_json(&field("invert")),
        ],
        "keys": period.properties().keys().map(|k| match k {
            Key::Str(s) => s.to_string(),
            Key::Int(i) => i.to_string(),
        }).collect::<Vec<_>>(),
    }))
}

#[test]
fn construct() {
    let mut mismatches = Vec::new();
    let mut refused = 0;
    let cases = data();
    let cases = cases["construct"].as_array().expect("construct");
    for case in cases {
        let s = &case["start"];
        let start = date(str_of(&s[0]), str_of(&s[1]), str_of(&s[2]));
        let (kind, spec) = (str_of(&case["interval"][0]), str_of(&case["interval"][1]));
        let interval = if kind == "iso" {
            PeriodInterval::Iso(
                DateInterval::new(spec.as_bytes())
                    .expect("supported")
                    .expect("valid"),
            )
        } else {
            PeriodInterval::Relative(RelativeInterval::create_from_date_string(spec).expect(spec))
        };
        let e = &case["end"];
        let end = if str_of(&e[0]) == "recurrences" {
            PeriodEnd::Recurrences(e[1].as_i64().expect("recurrences"))
        } else {
            PeriodEnd::Date(date(str_of(&e[1]), str_of(&e[2]), "UTC"))
        };
        let options = case["options"].as_i64().expect("options");
        let actual = match DatePeriod::new(&start, interval, &end, options).expect("dates") {
            Err(DateError::Unsupported(_)) => {
                refused += 1;
                continue;
            }
            Err(e) => json!({"class": e.class(), "message": e.message()}),
            Ok(period) => match run(&period) {
                Ok(v) => v,
                Err(t) if t.class == "Unsupported" => {
                    refused += 1;
                    continue;
                }
                Err(t) => json!({"class": t.class, "message": t.message.to_string()}),
            },
        };
        if actual != case["result"] {
            mismatches.push(format!(
                "{}: expected {}, got {actual}",
                json!([s, case["interval"], e, options]),
                case["result"]
            ));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} of {} mismatches:\n{}",
        mismatches.len(),
        cases.len(),
        mismatches[..mismatches.len().min(3)].join("\n")
    );
    assert_eq!(refused, 0, "refused cases");
}
