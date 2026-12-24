//! Replays `tests/data/zones.json`: what PHP 8.4.27 answered for zone
//! abbreviations (`new DateTimeZone('EST')`, `'... EDT'` in a date text,
//! `T` in `createFromFormat()`) and for `DateTimeZone::getTransitions()`
//! (`scripts/record.sh date-zones`, `oracle/recorders/php_date_zones.php`).
//!
//! Every answer this port gives must be PHP's; refused cases are counted
//! so a change in the refused set shows up here.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{DateError, DateTimeImmutable, DateTimeZone, FormatError};
use serde_json::{Value, json};

fn data() -> Value {
    serde_json::from_str(include_str!("data/zones.json")).expect("tests/data/zones.json")
}

fn describe(d: &DateTimeImmutable) -> Value {
    let zone = d.get_timezone();
    json!({
        "timestamp": d.get_timestamp(),
        "offset": d.get_offset(),
        "format": d.format("Y-m-d H:i:s I T e P"),
        "name": zone.get_name(),
        "type": zone.timezone_type(),
    })
}

fn thrown(e: &DateError) -> Value {
    json!({"class": e.class(), "message": e.message()})
}

/// Compares answers; refusals are counted, not compared.
#[derive(Default)]
struct Check {
    mismatches: Vec<String>,
    refused: Vec<String>,
}

impl Check {
    fn compare(&mut self, context: &str, expected: &Value, actual: Result<Value, DateError>) {
        let actual = match actual {
            Err(DateError::Unsupported(_)) => {
                self.refused.push(context.to_owned());
                return;
            }
            Err(e) => thrown(&e),
            Ok(v) => v,
        };
        if *expected != actual {
            self.mismatches
                .push(format!("{context}: expected {expected}, got {actual}"));
        }
    }

    fn finish(self, refused: usize) {
        assert!(
            self.mismatches.is_empty(),
            "{} mismatches:\n{}",
            self.mismatches.len(),
            self.mismatches.join("\n")
        );
        assert_eq!(refused, self.refused.len(), "refused: {:?}", self.refused);
    }
}

#[test]
fn abbreviations() {
    let d = data();
    let mut check = Check::default();
    for case in d["abbreviations"].as_array().expect("abbreviations") {
        let text = case["text"].as_str().expect("text");
        let actual = DateTimeZone::new(text).and_then(|zone| {
            let at = |date| DateTimeImmutable::new(date, Some(&zone)).map(|d| describe(&d));
            Ok(json!({
                "name": zone.get_name(),
                "type": zone.timezone_type(),
                "winter": at("2026-01-14 09:00")?,
                "summer": at("2026-07-14 09:00")?,
            }))
        });
        check.compare(text, &case["zone"], actual);
    }
    check.finish(0);
}

#[test]
fn parse() {
    let d = data();
    let mut check = Check::default();
    for case in d["parse"].as_array().expect("parse") {
        let text = case["text"].as_str().expect("text");
        let actual = DateTimeImmutable::new(text, Some(&DateTimeZone::utc())).map(|d| describe(&d));
        check.compare(text, &case["result"], actual);
    }
    // The malformed offsets (`+01:23:4`, `+01:2345`, `+1:23:45`): PHP
    // throws, the port refuses them.
    check.finish(3);
}

#[test]
fn from_format() {
    let d = data();
    let mut check = Check::default();
    for case in d["from_format"].as_array().expect("from_format") {
        let format = case["format"].as_str().expect("format");
        let text = case["text"].as_str().expect("text");
        let actual =
            match DateTimeImmutable::create_from_format(format, text, Some(&DateTimeZone::utc())) {
                Ok(d) => Ok(describe(&d)),
                Err(FormatError::Failed(_)) => Ok(json!(false)),
                Err(FormatError::Date(e)) => Err(e),
            };
        check.compare(text, &case["result"], actual);
    }
    check.finish(0);
}

#[test]
fn transitions() {
    let d = data();
    let mut check = Check::default();
    for case in d["transitions"].as_array().expect("transitions") {
        let zone = case["zone"].as_str().expect("zone");
        let begin = case["begin"].as_i64().expect("begin");
        let end = case["end"].as_i64().expect("end");
        let actual = DateTimeZone::new(zone).and_then(|tz| tz.get_transitions(begin, end)).map(|list| match list {
            None => json!(false),
            Some(list) => Value::Array(
                list.into_iter()
                    .map(|t| {
                        json!({"ts": t.ts, "time": t.time, "offset": t.offset, "isdst": t.isdst, "abbr": t.abbr})
                    })
                    .collect(),
            ),
        });
        check.compare(&format!("{zone} {begin} {end}"), &case["result"], actual);
    }
    check.finish(18);
}
