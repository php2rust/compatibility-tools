//! `IntlDateFormatter::format()` and `parse()` with ICU's `roc` calendar
//! (`IntlCalendar::createInstance($zone, 'zh_TW@calendar=roc')`), against
//! PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_date_roc.php` (`scripts/record.sh
//! intl-format-date-roc`). A case this port refuses (`Error::Unsupported`)
//! is counted, not compared.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use php2rs_compatibility_tools::intl_format::{Error, IntlCalendar, IntlDateFormatter};
use serde_json::Value as Json;

/// 1946-12-15T00:00Z, in milliseconds.
const CENTURY_START: i64 = -727_315_200_000;

fn data() -> Json {
    serde_json::from_str(include_str!("data/date_roc.json")).unwrap()
}

/// The formatter of a recorded case.
fn formatter(case: &Json) -> IntlDateFormatter {
    let zone = case["zone"].as_str().unwrap();
    let calendar = IntlCalendar::create_instance(Some(zone), case["calendar"].as_str()).unwrap();
    IntlDateFormatter::new_with_calendar(
        case["locale"].as_str(),
        IntlDateFormatter::FULL,
        IntlDateFormatter::FULL,
        Some(zone),
        calendar,
        case["pattern"].as_str(),
    )
    .unwrap()
}

/// A case's name in a message.
fn name(case: &Json) -> String {
    format!(
        "{} {} {} {:?}",
        case["locale"], case["calendar"], case["zone"], case["pattern"]
    )
}

/// Prints the counts and fails on a difference.
fn report(what: &str, ok: usize, refused: &BTreeMap<String, usize>, failures: &[String]) {
    eprintln!(
        "{what}: {ok} match, {} refused, {} differ",
        refused.values().sum::<usize>(),
        failures.len()
    );
    for (why, n) in refused {
        eprintln!("  refused {n}: {why}");
    }
    for f in failures.iter().take(60) {
        eprintln!("  {f}");
    }
    assert_eq!(failures, Vec::<String>::new());
}

#[test]
fn roc_format() {
    let data = data();
    let instants = data["instants"].as_array().unwrap();
    let (mut ok, mut failures, mut refused) = (0, Vec::new(), BTreeMap::<String, usize>::new());
    for case in data["format"].as_array().unwrap() {
        let f = formatter(case);
        for (instant, want) in instants.iter().zip(case["out"].as_array().unwrap()) {
            #[expect(clippy::cast_precision_loss, reason = "the recorded seconds are small")]
            let seconds = instant.as_i64().unwrap() as f64;
            match f.format_timestamp(seconds) {
                Err(Error::Unsupported(why)) => *refused.entry(why).or_default() += 1,
                Err(e) => failures.push(format!("{} {instant}: {e:?}", name(case))),
                Ok(got) if want.as_str() == Some(got.as_str()) => ok += 1,
                Ok(got) => {
                    failures.push(format!("{} {instant}: php {want} port {got:?}", name(case)));
                }
            }
        }
    }
    report("roc format", ok, &refused, &failures);
}

#[test]
fn roc_parse() {
    let data = data();
    let texts = data["texts"].as_array().unwrap();
    let (mut ok, mut failures, mut refused) = (0, Vec::new(), BTreeMap::<String, usize>::new());
    for case in data["parse"].as_array().unwrap() {
        let mut f = formatter(case);
        f.set_lenient(false);
        // The two-digit years as on the day of the recording: 80 years
        // before 2026-12-15.
        f.set_two_digit_year_start(CENTURY_START);
        for (text, want) in texts.iter().zip(case["out"].as_array().unwrap()) {
            let text = text.as_str().unwrap();
            let mut position = 0;
            match f.parse(text, Some(&mut position)) {
                Err(Error::Unsupported(why)) => *refused.entry(why).or_default() += 1,
                Err(e) => failures.push(format!("{} {text:?}: {e:?}", name(case))),
                Ok(got) => {
                    let got = Json::from(vec![
                        got.map_or(Json::Bool(false), Json::from),
                        Json::from(position),
                    ]);
                    if &got == want {
                        ok += 1;
                    } else {
                        failures.push(format!("{} {text:?}: php {want} port {got}", name(case)));
                    }
                }
            }
        }
    }
    report("roc parse", ok, &refused, &failures);
}
