//! Named time zones (`TimeZone::identifier()`), the default time zone and
//! the constructor and `createFromFormat()` in them, against the answers
//! PHP 8.4.27 gave in the oracle (`tests/data/named_zones.json`,
//! `oracle/recorders/php_value_named_zones.php`).
//!
//! Upstream: none

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers; a panic is a test failure"
)]

use php2rs_compatibility_tools::value::date_create::{create_from_format, date_create};
use php2rs_compatibility_tools::value::datetime::{
    DateTimeImmutable, TimeZone, date_default_timezone_get, date_default_timezone_set,
};
use serde_json::{Value as Json, json};

fn data() -> Json {
    serde_json::from_str(include_str!("data/named_zones.json")).unwrap()
}

fn shown(date: &DateTimeImmutable, format: &str) -> Json {
    json!([date.format(format), date.zone().timezone_type()])
}

fn zone(name: &Json) -> TimeZone {
    TimeZone::identifier(name.as_str().unwrap()).unwrap()
}

#[test]
fn constructor_in_a_named_zone() {
    let d = data();
    let format = d["format"].as_str().unwrap();
    for case in d["construct"].as_array().unwrap() {
        let local = case[1].as_str().unwrap();
        let date = date_create(local.as_bytes(), Some(zone(&case[0])))
            .unwrap()
            .unwrap();
        assert_eq!(shown(&date, format), case[2], "{case}");
    }
}

#[test]
fn set_timezone_to_a_named_zone() {
    let d = data();
    let format = d["format"].as_str().unwrap();
    for case in d["set_timezone"].as_array().unwrap() {
        let date = DateTimeImmutable::from_timestamp(case[1].as_i64().unwrap(), 0, TimeZone::Utc)
            .set_timezone(zone(&case[0]));
        assert_eq!(shown(&date, format), case[2], "{case}");
    }
}

#[test]
fn default_time_zone() {
    let d = data();
    let format = d["format"].as_str().unwrap();
    for case in d["default"].as_array().unwrap() {
        assert!(date_default_timezone_set(case[0].as_str().unwrap()));
        let local = case[1].as_str().unwrap();
        let date = date_create(local.as_bytes(), None).unwrap().unwrap();
        assert_eq!(shown(&date, format), case[2], "constructor {case}");
        let date = create_from_format(b"!Y-m-d", &local.as_bytes()[..10], None)
            .unwrap()
            .unwrap();
        assert_eq!(shown(&date, format), case[3], "!Y-m-d {case}");
        let from_format = create_from_format(b"Y-m-d H:i:s", &local.as_bytes()[..19], None)
            .unwrap()
            .map(|date| shown(&date, format));
        assert_eq!(
            from_format.unwrap_or(Json::Null),
            case[4],
            "Y-m-d H:i:s {case}"
        );
    }
    assert!(date_default_timezone_set("UTC"));
}

#[test]
fn default_time_zone_set_and_get() {
    for case in data()["default_set"].as_array().unwrap() {
        assert!(date_default_timezone_set("UTC"));
        let set = date_default_timezone_set(case[0].as_str().unwrap());
        assert_eq!(json!(set), case[1], "{case}");
        assert_eq!(json!(date_default_timezone_get().name()), case[2], "{case}");
    }
    assert!(date_default_timezone_set("UTC"));
}
