//! Replays `tests/data/list_identifiers.json`: what PHP 8.4.27 answered
//! for `DateTimeZone::listIdentifiers()` (`scripts/record.sh
//! date-list-identifiers`, `oracle/recorders/php_date_list_identifiers.php`).

use php2rust_date::DateTimeZone;
use serde_json::{Value, json};

fn data() -> Value {
    serde_json::from_str(include_str!("data/list_identifiers.json")).expect("list_identifiers.json")
}

fn answer(result: Result<Vec<String>, php2rust_date::ValueError>) -> Value {
    match result {
        Ok(ids) => json!(ids),
        Err(e) => json!({"class": e.class(), "message": e.message()}),
    }
}

#[test]
fn all_with_bc() {
    let d = data();
    assert_eq!(
        answer(DateTimeZone::list_identifiers(
            DateTimeZone::ALL_WITH_BC,
            None
        )),
        d["all_with_bc"]
    );
}

#[test]
fn groups() {
    let d = data();
    for case in d["groups"].as_array().expect("groups") {
        let group = case["group"].as_i64().expect("group");
        assert_eq!(
            answer(DateTimeZone::list_identifiers(group, None)),
            case["ids"],
            "group {group}"
        );
    }
}

#[test]
fn countries() {
    let d = data();
    for (code, ids) in d["countries"].as_object().expect("countries") {
        assert_eq!(
            answer(DateTimeZone::list_identifiers(
                DateTimeZone::PER_COUNTRY,
                Some(code.as_bytes())
            )),
            *ids,
            "country {code}"
        );
    }
}

#[test]
fn country_codes() {
    let d = data();
    for case in d["country_codes"].as_array().expect("country_codes") {
        let code = case["code"].as_str().map(str::as_bytes);
        let group = case["group"].as_i64().unwrap_or(DateTimeZone::PER_COUNTRY);
        assert_eq!(
            answer(DateTimeZone::list_identifiers(group, code)),
            case["ids"],
            "code {:?}",
            case["code"]
        );
    }
}
