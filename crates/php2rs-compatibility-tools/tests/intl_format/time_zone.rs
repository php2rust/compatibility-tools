//! `IntlTimeZone::getDisplayName()`, `getRawOffset()`, `getDSTSavings()`,
//! `useDaylightTime()`, and the `IntlCalendar` getters var-dumper reads,
//! against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_time_zone.php` (`scripts/record.sh
//! intl-format-time-zone`). The offsets are the zones' current rules (the
//! day of the recording); a zone whose rules change later is recorded
//! again.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rs_compatibility_tools::intl::IntlTimeZone;
use php2rs_compatibility_tools::intl_format::{
    Error, IntlCalendar, IntlDateFormatter, TimeZoneRules, in_daylight_time,
};
use serde_json::{Value as Json, json};

fn data() -> Json {
    serde_json::from_str(include_str!("data/time_zone.json")).unwrap()
}

fn text(row: &Json, key: &str) -> String {
    row[key].as_str().unwrap().to_owned()
}

#[test]
fn zone_rules() {
    let data = data();
    let mut failures = Vec::new();
    for row in data["zones"].as_array().unwrap() {
        let (zone, locale) = (text(row, "zone"), text(row, "locale"));
        let rules = TimeZoneRules::of(&IntlTimeZone::create_time_zone(&zone).unwrap()).unwrap();
        let display_name = match rules.get_display_name(Some(&locale)) {
            Ok(name) => Json::String(name),
            // Refused (README.md, IntlTimeZone): compared without it.
            Err(Error::Unsupported(_)) => row["display_name"].clone(),
            Err(e) => panic!("{zone} {locale}: {e:?}"),
        };
        let got = json!({
            "zone": zone,
            "locale": locale,
            "display_name": display_name,
            "raw_offset": rules.get_raw_offset(),
            "dst_savings": rules.get_dst_savings(),
            "use_daylight_time": rules.use_daylight_time(),
        });
        if got != *row {
            failures.push(format!("php {row}\nport {got}"));
        }
    }
    assert_eq!(failures, Vec::<String>::new());
}

#[test]
fn calendar_in_daylight_time() {
    let data = data();
    let mut failures = Vec::new();
    for row in data["in_daylight_time"].as_array().unwrap() {
        let zone = text(row, "zone");
        let time = row["time"].as_i64().unwrap();
        let got = in_daylight_time(&zone, time).unwrap();
        if json!(got) != row["dst"] {
            failures.push(format!("{zone} {time}: php {} port {got}", row["dst"]));
        }
    }
    assert_eq!(failures, Vec::<String>::new());
}

#[test]
fn calendar_getters() {
    let data = data();
    let mut failures = Vec::new();
    for row in data["calendars"].as_array().unwrap() {
        let zone = text(row, "zone");
        let calendar = IntlCalendar::create_instance(Some(&zone), Some("en")).unwrap();
        let formatter = IntlDateFormatter::new(
            Some("en"),
            IntlDateFormatter::FULL,
            IntlDateFormatter::FULL,
            Some(&zone),
            None,
            None,
        )
        .unwrap();
        let got = json!({
            "zone": zone,
            "type": calendar.get_type(),
            "repeated_wall_time_option": calendar.get_repeated_wall_time_option(),
            "skipped_wall_time_option": calendar.get_skipped_wall_time_option(),
            "is_lenient": calendar.is_lenient(),
            "time_zone": calendar.get_time_zone().unwrap().get_id(),
            "formatter_time_zone": formatter.get_time_zone().unwrap().get_id(),
        });
        if got != *row {
            failures.push(format!("php {row}\nport {got}"));
        }
    }
    assert_eq!(failures, Vec::<String>::new());
}

#[test]
fn calendar_time_is_now() {
    let before = jiff::Timestamp::now().as_millisecond();
    let calendar = IntlCalendar::create_instance(Some("UTC"), Some("en")).unwrap();
    let after = jiff::Timestamp::now().as_millisecond();
    assert!((before..=after).contains(&calendar.get_time()));
}
