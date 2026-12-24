//! Replays `tests/data/timezone_locale.json`: what PHP 8.4.27 on ICU 78.3
//! answered for `IntlTimeZone::createTimeZone()->getID()` and
//! `Locale::canonicalize()` (`scripts/record.sh intl-timezone-locale`,
//! `oracle/recorders/php_intl_timezone_locale.php`). Every answer this port
//! gives must be PHP's; the refused inputs are counted, so a change in
//! the refused set shows up here.

use std::sync::LazyLock;

use php2rs_compatibility_tools::intl::{IntlTimeZone, Locale};
use serde_json::Value;

fn data() -> &'static Value {
    static DATA: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("data/timezone_locale.json"))
            .expect("timezone_locale.json")
    });
    &DATA
}

fn pairs(key: &str) -> Vec<(&'static str, &'static Value)> {
    data()[key]
        .as_array()
        .expect(key)
        .iter()
        .map(|pair| (pair[0].as_str().expect("input"), &pair[1]))
        .collect()
}

#[test]
fn time_zone_ids() {
    let ids: Vec<&str> = IntlTimeZone::create_enumeration().collect();
    let recorded: Vec<&str> = data()["time_zone_ids"]
        .as_array()
        .expect("time_zone_ids")
        .iter()
        .map(|id| id.as_str().expect("id"))
        .collect();
    assert_eq!(ids, recorded);
}

#[test]
fn create_time_zone() {
    let mut mismatches = Vec::new();
    let mut refused = Vec::new();
    for (id, expected) in pairs("create_time_zone") {
        match IntlTimeZone::create_time_zone(id) {
            Ok(zone) if Some(zone.get_id()) == expected.as_str() => {}
            Ok(zone) => mismatches.push(format!(
                "{id:?}: expected {expected}, got {:?}",
                zone.get_id()
            )),
            Err(_) => refused.push(id),
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
    assert_eq!(refused.len(), 12, "refused cases changed: {refused:#?}");
}

#[test]
fn canonicalize() {
    let mut mismatches = Vec::new();
    let mut refused = Vec::new();
    for (locale, expected) in pairs("canonicalize") {
        match Locale::canonicalize(locale) {
            Ok(answer) if answer.as_deref() == expected.as_str() => {}
            Ok(answer) => {
                mismatches.push(format!("{locale:?}: expected {expected}, got {answer:?}"));
            }
            Err(_) => refused.push(locale),
        }
    }
    let shown: Vec<&String> = mismatches.iter().take(60).collect();
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{shown:#?}",
        mismatches.len()
    );
    assert_eq!(refused.len(), 1737, "refused cases changed: {refused:?}");
}
