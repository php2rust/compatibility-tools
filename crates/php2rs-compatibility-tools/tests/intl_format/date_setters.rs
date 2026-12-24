//! `IntlDateFormatter`'s setters as symfony/form's `DateType` calls them,
//! against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_date_setters.php` (`scripts/record.sh
//! intl-format-date-setters`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rs_compatibility_tools::date;
use php2rs_compatibility_tools::intl_format::IntlDateFormatter;
use serde_json::{Value as Json, json};

#[test]
fn setters() {
    let data: Json = serde_json::from_str(include_str!("data/date_setters.json")).unwrap();
    assert!(date::date_default_timezone_set("Europe/Paris"));
    let mut failures = Vec::new();
    for case in data["cases"].as_array().unwrap() {
        let locale = case["locale"].as_str().unwrap();
        let date_type = i32::try_from(case["date"].as_i64().unwrap()).unwrap();
        let mut f = IntlDateFormatter::new(
            Some(locale),
            date_type,
            IntlDateFormatter::NONE,
            Some("America/Sao_Paulo"),
            None,
            None,
        )
        .unwrap();
        for step in case["steps"].as_array().unwrap() {
            let (method, arg) = (step[0].as_str().unwrap(), &step[1][0]);
            let returned = match method {
                "setPattern" => json!(f.set_pattern(arg.as_str().unwrap()).unwrap()),
                "setTimeZone" => json!(f.set_time_zone(arg.as_str()).unwrap()),
                "setLenient" => {
                    f.set_lenient(arg.as_bool().unwrap());
                    Json::Null
                }
                _ => f
                    .parse(arg.as_str().unwrap(), None)
                    .unwrap()
                    .map_or(Json::Bool(false), Json::from),
            };
            let got = json!([
                method,
                step[1],
                returned,
                f.get_pattern(),
                f.get_time_zone_id(),
                f.is_lenient(),
                f.format_timestamp(1_265_169_906.0).unwrap(),
                f.get_error_code(),
            ]);
            if got != *step {
                failures.push(format!("{locale} {date_type}: php {step} port {got}"));
            }
        }
    }
    assert_eq!(failures, Vec::<String>::new());
}
