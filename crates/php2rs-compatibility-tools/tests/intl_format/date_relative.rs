//! `IntlDateFormatter`'s `RELATIVE_*` date types against PHP 8.4.27 on ICU
//! 78.3, recorded by `oracle/recorders/intl_format_date_relative.php`
//! (`scripts/record.sh intl-format-date-relative`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::OnceLock;

use php2rs_compatibility_tools::date::{DateTimeImmutable, DateTimeZone};
use php2rs_compatibility_tools::intl_format::{Calendar, Error, IntlCalendar, IntlDateFormatter};
use serde_json::{Value as Json, json};

fn cases(name: &str) -> &'static [Json] {
    static DATA: OnceLock<Json> = OnceLock::new();
    let data =
        DATA.get_or_init(|| serde_json::from_str(include_str!("data/date_relative.json")).unwrap());
    data[name].as_array().unwrap()
}

fn int(value: &Json) -> i32 {
    i32::try_from(value.as_i64().unwrap()).unwrap()
}

/// The time of day on a day counted from today.
fn at(days: i32, time: &str, zone: &str) -> DateTimeImmutable {
    let zone = DateTimeZone::new(zone).unwrap();
    DateTimeImmutable::new("today", Some(&zone))
        .unwrap()
        .modify(&format!("{days:+} days"))
        .unwrap()
        .modify(time)
        .unwrap()
}

fn formatter(locale: &str, date: i32, time: i32, zone: &str) -> Result<IntlDateFormatter, Error> {
    IntlDateFormatter::new(Some(locale), date, time, Some(zone), None, None)
}

fn check(name: &str, equal: usize, refused: usize, failures: &[String]) {
    eprintln!("{name}: {equal} equal, {refused} refused");
    assert_eq!(failures, <[String; 0]>::default(), "{name}");
}

/// Every locale's patterns and words.
#[test]
fn locales() {
    let (mut equal, mut refused, mut failures) = (0, 0, Vec::new());
    for case in cases("locales") {
        let locale = case[0].as_str().unwrap();
        if let Err(error) = formatter(locale, 131, -1, "UTC") {
            assert!(matches!(error, Error::Unsupported(_)), "{locale}: {error}");
            refused += 1;
            continue;
        }
        let new = |date, time| formatter(locale, date, time, "UTC").unwrap();
        let types = [128, 129, 130, 131];
        let patterns: Vec<_> = types
            .iter()
            .flat_map(|date| [-1, 0, 1, 2, 3].map(|time| new(*date, time)))
            .map(|formatter| formatter.get_pattern().to_owned())
            .collect();
        let (relative, short) = (new(131, -1), new(3, -1));
        let days: Vec<_> = (-5..=5)
            .map(|day| {
                let instant = at(day, "12:00", "UTC");
                match relative.format_datetime(&instant) {
                    Ok(text) if text == short.format_datetime(&instant).unwrap() => Json::Null,
                    Ok(text) => json!(text),
                    // Another calendar than the Gregorian one.
                    Err(_) => Json::Null,
                }
            })
            .collect();
        let tomorrow = at(1, "15:04:05", "UTC");
        let texts: Vec<_> = types
            .iter()
            .zip(0..)
            .map(|(date, time)| {
                (!days[6].is_null()).then(|| new(*date, time).format_datetime(&tomorrow).unwrap())
            })
            .collect();
        let got = json!([locale, patterns, days, texts]);
        if got == *case {
            equal += 1;
        } else {
            failures.push(format!("\n  php  {case}\n  port {got}"));
        }
    }
    check("locales", equal, refused, &failures);
    assert_eq!((equal, refused), (632, 274));
}

/// Which day it is depends on the formatter's zone.
#[test]
fn zones() {
    let mut failures = Vec::new();
    for case in cases("zones") {
        let text = |index: usize| case[index].as_str().unwrap();
        let formatter = formatter(text(0), 130, 3, text(1)).unwrap();
        let got = formatter
            .format_datetime(&at(int(&case[2]), text(3), text(1)))
            .unwrap();
        if got != text(4) {
            failures.push(format!("{case}: {got}"));
        }
    }
    check("zones", cases("zones").len(), 0, &failures);
}

/// A day without a word is written with the date pattern, in the locale's
/// calendar.
#[test]
fn absolute() {
    let (mut equal, mut refused, mut failures) = (0, 0, Vec::new());
    for case in cases("absolute") {
        let (locale, date, time) = (case[0].as_str(), int(&case[1]), int(&case[2]));
        let formatter = match &case[3] {
            Json::String(calendar) => {
                let calendar = IntlCalendar::create_instance(Some("UTC"), Some(calendar)).unwrap();
                IntlDateFormatter::new_with_calendar(
                    locale,
                    date,
                    time,
                    Some("UTC"),
                    calendar,
                    None,
                )
            }
            calendar => {
                let calendar = calendar.as_i64().map(|_| int(calendar));
                IntlDateFormatter::new(locale, date, time, Some("UTC"), calendar, None)
            }
        };
        match formatter.and_then(|formatter| formatter.format_timestamp(1_265_169_906.0)) {
            Ok(text) if text == case[4] => equal += 1,
            Err(Error::Unsupported(_)) => refused += 1,
            other => failures.push(format!("{case}: {other:?}")),
        }
    }
    check("absolute", equal, refused, &failures);
    assert_eq!((equal, refused), (120, 48));
}

/// The numbering systems with ten digits; the others are refused.
#[test]
fn numbers() {
    let (mut equal, mut refused, mut failures) = (0, 0, Vec::new());
    for case in cases("numbers") {
        let locale = format!("ja@numbers={}", case[0].as_str().unwrap());
        match formatter(&locale, 130, 3, "UTC") {
            Ok(formatter) => {
                let got = formatter.format_datetime(&at(1, "03:04", "UTC")).unwrap();
                if got == case[1] {
                    equal += 1;
                } else {
                    failures.push(format!("{case}: {got}"));
                }
            }
            Err(_) => refused += 1,
        }
    }
    check("numbers", equal, refused, &failures);
    assert_eq!((equal, refused), (78, 6));
}

/// Every pair of types, with and without a pattern.
#[test]
fn constructor() {
    let mut failures = Vec::new();
    for case in cases("constructor") {
        let formatter = IntlDateFormatter::new(
            Some("en"),
            int(&case[0]),
            int(&case[1]),
            Some("UTC"),
            None,
            case[2].as_str(),
        );
        let got = match formatter {
            Ok(formatter) => {
                // The default pattern's text has today's date.
                let text = case[4].as_str().map(|php| {
                    let text = formatter
                        .format_datetime(&at(0, "15:04:05", "UTC"))
                        .unwrap();
                    if php.starts_with(|c: char| c.is_ascii_digit()) && php.len() > 8 {
                        php[..8].to_owned() + &text[8..]
                    } else {
                        text
                    }
                });
                json!([
                    case[0],
                    case[1],
                    case[2],
                    formatter.get_pattern(),
                    text,
                    formatter.get_locale(),
                    formatter.is_lenient()
                ])
            }
            Err(Error::IntlException(message)) => json!([case[0], case[1], case[2], message]),
            Err(error) => json!(error.to_string()),
        };
        if got != *case {
            failures.push(format!("\n  php  {case}\n  port {got}"));
        }
    }
    check("constructor", cases("constructor").len(), 0, &failures);
}

#[test]
fn setters() {
    let mut formatter = formatter("en", 131, 3, "UTC").unwrap();
    for step in cases("setters") {
        let (method, argument) = (step[0].as_str().unwrap(), &step[1][0]);
        let returned = match method {
            "setPattern" => json!(formatter.set_pattern(argument.as_str().unwrap()).unwrap()),
            "setTimeZone" => json!(formatter.set_time_zone(argument.as_str()).unwrap()),
            "setCalendar" => json!(
                formatter
                    .set_calendar(Calendar::Type(int(argument)))
                    .unwrap()
            ),
            _ => {
                formatter.set_lenient(argument.as_bool().unwrap());
                Json::Null
            }
        };
        let got = json!([
            method,
            step[1],
            returned,
            formatter.get_pattern(),
            formatter.is_lenient(),
            formatter.get_error_code(),
            formatter.format_datetime(&at(0, "03:04", "UTC")).unwrap(),
        ]);
        assert_eq!(got, *step);
    }
}
