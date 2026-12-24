//! `IntlDateFormatter::parse()` of formatters that are not lenient, against
//! PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_date_parse.php` (`scripts/record.sh
//! intl-format-date-parse`). A formatter or text this port refuses
//! (`Error::Unsupported`) is counted, not compared.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::env;

use php2rs_compatibility_tools::intl_format::{Error, IntlCalendar, IntlDateFormatter};
use serde_json::Value as Json;

/// 1946-12-15T11:01Z: the recording was made 2026-12-15 11:01Z, and ICU
/// puts two-digit years in the 100 years from 80 years before now.
const CENTURY_START: i64 = -727_275_540_000;

fn style(name: &str) -> i32 {
    match name {
        "FULL" => IntlDateFormatter::FULL,
        "LONG" => IntlDateFormatter::LONG,
        "MEDIUM" => IntlDateFormatter::MEDIUM,
        "SHORT" => IntlDateFormatter::SHORT,
        _ => IntlDateFormatter::NONE,
    }
}

fn formatter(case: &Json) -> Result<IntlDateFormatter, Error> {
    let locale = case["locale"].as_str().unwrap();
    let zone = case["zone"].as_str().unwrap();
    let (date, time) = (
        style(case["date"].as_str().unwrap()),
        style(case["time"].as_str().unwrap()),
    );
    let pattern = case["pattern"].as_str();
    let mut f = if case["calendar"] == "proleptic" {
        let mut calendar = IntlCalendar::new_gregorian(Some(zone), Some(locale))?;
        calendar.set_gregorian_change(-f64::MAX)?;
        IntlDateFormatter::new_with_calendar(
            Some(locale),
            date,
            time,
            Some(zone),
            calendar,
            pattern,
        )?
    } else {
        IntlDateFormatter::new(Some(locale), date, time, Some(zone), None, pattern)?
    };
    f.set_lenient(false);
    f.set_two_digit_year_start(CENTURY_START);
    Ok(f)
}

#[test]
fn parse() {
    let data: Json = serde_json::from_str(include_str!("data/date_parse.json")).unwrap();
    let (mut ok, mut failures, mut refused) = (0, Vec::new(), BTreeMap::<String, usize>::new());
    for case in data["cases"].as_array().unwrap() {
        let ctx = format!(
            "{} {:?} {}",
            case["locale"].as_str().unwrap(),
            case["actual_pattern"].as_str().unwrap(),
            case["zone"].as_str().unwrap(),
        );
        let answers = case["answers"].as_array().unwrap();
        let f = match formatter(case) {
            Ok(f) => f,
            Err(Error::Unsupported(why)) => {
                *refused.entry(why).or_default() += answers.len();
                continue;
            }
            Err(e) => panic!("{ctx}: {e:?}"),
        };
        for answer in answers {
            let text = answer[0].as_str().unwrap();
            let mut pos = 0;
            match f.parse(text, Some(&mut pos)) {
                Err(Error::Unsupported(why)) => *refused.entry(why).or_default() += 1,
                Err(e) => failures.push(format!("{ctx} {text:?}: {e:?}")),
                Ok(got) => {
                    let got = (
                        got.map_or(Json::Bool(false), Json::from),
                        Json::from(pos),
                        Json::from(f.get_error_code()),
                    );
                    if (&got.0, &got.1, &got.2) == (&answer[1], &answer[2], &answer[3]) {
                        ok += 1;
                    } else {
                        failures.push(format!(
                            "{ctx} {text:?}: php {} {} {} port {} {} {}",
                            answer[1], answer[2], answer[3], got.0, got.1, got.2
                        ));
                    }
                }
            }
        }
    }
    eprintln!(
        "date parse: {ok} match, {} refused, {} differ",
        refused.values().sum::<usize>(),
        failures.len()
    );
    for (why, n) in &refused {
        eprintln!("  refused {n}: {why}");
    }
    let show = env::var("SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    for f in failures.iter().take(show) {
        eprintln!("  {f}");
    }
    assert_eq!(failures, Vec::<String>::new());
}
