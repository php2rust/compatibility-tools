//! Replays `tests/date/data/gap.json`, what PHP 8.4.27 answered
//! (`scripts/record.sh date-gap`, `oracle/recorders/php_date_gap.php`):
//! a local time in the gap at the start of daylight saving time after each
//! setter, and what the other methods make of it; and the flags and
//! transitions of the zones with a negative daylight saving time.
//!
//! Upstream: none

#![allow(clippy::unwrap_used, reason = "a panic is a test failure")]

use std::array;

use php2rs_compatibility_tools::date::{DateError, DateTimeImmutable, DateTimeZone};
use php2rs_compatibility_tools::value::date_interval::DateInterval;
use serde_json::{Value, json};

const F: &str = "Y-m-d H:i:s.u P T I U";

fn data() -> Value {
    serde_json::from_str(include_str!("data/gap.json")).unwrap()
}

fn numbers<const N: usize>(value: &Value) -> [i64; N] {
    array::from_fn(|i| value[i].as_i64().unwrap())
}

fn interval(spec: &str) -> DateInterval {
    DateInterval::new(spec.as_bytes()).unwrap().unwrap()
}

fn answer(date: &DateTimeImmutable, operation: &str) -> Result<DateTimeImmutable, DateError> {
    if let Some(text) = operation.strip_prefix("modify ") {
        return date.modify(text);
    }
    Ok(match operation {
        "none" => date.clone(),
        "setTime" => date.set_time(2, 40, 0, 0)?,
        "setDate" => date.set_date(2021, 7, 1)?,
        "setISODate" => date.set_iso_date(2021, 13, 1)?,
        "setTimestamp" => date.set_timestamp(date.get_timestamp()),
        "setMicrosecond" => date.set_microsecond(5)?,
        "setTimezone" => date.set_timezone(&date.get_timezone()),
        "setTimezone UTC" => date.set_timezone(&DateTimeZone::utc()),
        // The object is made again from its text and zone.
        "unserialize" => {
            DateTimeImmutable::new(&date.format("Y-m-d H:i:s.u"), Some(&date.get_timezone()))?
        }
        _ => match operation.strip_prefix('-') {
            Some(spec) => date.sub(&interval(spec))?,
            None => date.add(&interval(operation))?,
        },
    })
}

#[test]
fn times_in_a_gap() {
    for case in data()["gaps"].as_array().unwrap() {
        let zone = DateTimeZone::new(case["zone"].as_str().unwrap()).unwrap();
        let start = format!("{} 12:00:01.25", case["day"].as_str().unwrap());
        let start = DateTimeImmutable::new(&start, Some(&zone)).unwrap();
        let [hour, minute] = numbers(&case["time"]);
        let [year, month, day] = numbers(&case["date"]);
        let [iso_year, week, weekday] = numbers(&case["iso"]);
        let timed = start.set_time(hour, minute, 0, 0).unwrap();
        let set = match case["way"].as_str().unwrap() {
            "date" => timed.set_date(year, month, day),
            "iso" => timed.set_iso_date(iso_year, week, weekday),
            _ => start
                .set_date(year, month, day)
                .and_then(|date| date.set_time(hour, minute, 0, 0)),
        }
        .unwrap();
        for (operation, expected) in case["answers"].as_object().unwrap() {
            let actual = answer(&set, operation).unwrap().format(F);
            assert_eq!(expected, &actual, "{operation} of {case}");
        }
    }
}

#[test]
fn negative_daylight_saving_time() {
    let data = data();
    for (name, list) in data["transitions"].as_object().unwrap() {
        let zone = DateTimeZone::new(name).unwrap();
        let actual: Vec<Value> = zone
            .get_transitions(-1_500_000_000, 2_145_916_800)
            .unwrap()
            .into_iter()
            .map(|t| json!([t.ts, t.time, t.offset, t.isdst, t.abbr]))
            .collect();
        assert_eq!(list, &json!(actual), "{name}");
        for flag in data["flags"][name].as_array().unwrap() {
            let instant =
                DateTimeImmutable::create_from_timestamp(flag[0].as_i64().unwrap()).unwrap();
            let actual = instant.set_timezone(&zone).format("T I");
            assert_eq!(flag[1], actual, "{name} {}", flag[0]);
        }
    }
}
