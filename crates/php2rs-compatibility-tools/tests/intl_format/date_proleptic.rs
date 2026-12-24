//! `IntlDateFormatter::format()` before 1582-10-15 with the proleptic
//! Gregorian calendar (`setGregorianChange(-PHP_FLOAT_MAX)`), against PHP
//! 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_date_proleptic.php` (`scripts/record.sh
//! intl-format-date-proleptic`). A case this port refuses
//! (`Error::Unsupported`) is counted, not compared.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use php2rs_compatibility_tools::intl_format::{Error, IntlCalendar, IntlDateFormatter};
use serde_json::Value as Json;

#[test]
fn proleptic() {
    let data: Json = serde_json::from_str(include_str!("data/date_proleptic.json")).unwrap();
    let instants = data["instants"].as_array().unwrap();
    let (mut ok, mut failures, mut refused) = (0, Vec::new(), BTreeMap::<String, usize>::new());
    for case in data["cases"].as_array().unwrap() {
        let (locale, zone, pattern) = (
            case["locale"].as_str().unwrap(),
            case["zone"].as_str().unwrap(),
            case["pattern"].as_str().unwrap(),
        );
        let mut calendar = IntlCalendar::new_gregorian(Some(zone), Some(locale)).unwrap();
        calendar.set_gregorian_change(-f64::MAX).unwrap();
        let f = IntlDateFormatter::new_with_calendar(
            Some(locale),
            IntlDateFormatter::FULL,
            IntlDateFormatter::FULL,
            Some(zone),
            calendar,
            Some(pattern),
        )
        .unwrap();
        for (instant, want) in instants.iter().zip(case["out"].as_array().unwrap()) {
            #[expect(clippy::cast_precision_loss, reason = "the recorded seconds are small")]
            let seconds = instant.as_i64().unwrap() as f64;
            match f.format_timestamp(seconds) {
                Err(Error::Unsupported(why)) => *refused.entry(why).or_default() += 1,
                Err(e) => failures.push(format!("{locale} {zone} {pattern:?} {instant}: {e:?}")),
                Ok(got) if want.as_str() == Some(got.as_str()) => ok += 1,
                Ok(got) => failures.push(format!(
                    "{locale} {zone} {pattern:?} {instant}: php {want} port {got:?}"
                )),
            }
        }
    }
    eprintln!(
        "proleptic: {ok} match, {} refused, {} differ",
        refused.values().sum::<usize>(),
        failures.len()
    );
    for (why, n) in &refused {
        eprintln!("  refused {n}: {why}");
    }
    for f in failures.iter().take(60) {
        eprintln!("  {f}");
    }
    assert_eq!(failures, Vec::<String>::new());
}
