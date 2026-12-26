//! Replays `tests/data/relative.json`, what PHP 8.4.27 answered in the
//! oracle (`scripts/record.sh date-relative`,
//! `oracle/recorders/php_date_relative.php`):
//! `DateInterval::createFromDateString()`, `add()` of such an interval and
//! the dates of a `DatePeriod`.
//!
//! A case outside what the port computes is refused
//! (`DateError::Unsupported`); each test pins how many recorded cases are
//! refused.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{
    DateError, DateTimeImmutable, DateTimeZone, RelativeInterval,
};
use php2rs_compatibility_tools::value::date_interval::DateInterval;
use serde_json::{Value, json};

const F: &str = "Y-m-d H:i:s.u P e";

fn data() -> Value {
    serde_json::from_str(include_str!("data/relative.json")).expect("tests/data/relative.json")
}

/// The start date `Y-m-d H:i:s.u P e` as written in the vectors.
fn start(text: &Value) -> DateTimeImmutable {
    let text = text.as_str().expect("start");
    let (local, zone) = text.rsplit_once(' ').expect("zone");
    let (local, _offset) = local.rsplit_once(' ').expect("offset");
    let zone = DateTimeZone::new(zone).expect("zone");
    let date = DateTimeImmutable::new(local, Some(&zone)).expect("start date");
    assert_eq!(text, date.format(F));
    date
}

fn error_json(e: &DateError) -> Value {
    json!({"class": e.class(), "message": e.message()})
}

#[derive(Default)]
struct Check {
    mismatches: Vec<String>,
    refused: usize,
}

impl Check {
    fn compare(&mut self, context: &str, expected: &Value, actual: Result<Value, DateError>) {
        let actual = match actual {
            Err(DateError::Unsupported(_)) => {
                self.refused += 1;
                return;
            }
            Err(e) => error_json(&e),
            Ok(v) => v,
        };
        if &actual != expected {
            self.mismatches
                .push(format!("{context}: expected {expected}, got {actual}"));
        }
    }

    fn finish(self, refused: usize) {
        assert!(
            self.mismatches.is_empty(),
            "{} mismatches:\n{}",
            self.mismatches.len(),
            self.mismatches[..self.mismatches.len().min(40)].join("\n")
        );
        assert_eq!(refused, self.refused, "refused cases changed");
    }
}

fn interval(text: &str) -> Result<RelativeInterval, DateError> {
    RelativeInterval::create_from_date_string(text)
}

#[test]
fn create_from_date_string() {
    let mut check = Check::default();
    for case in data()["parse"].as_array().expect("parse") {
        let text = case["text"].as_str().expect("text");
        let expected = case.get("error").cloned().unwrap_or_else(|| {
            json!([
                case["y"],
                case["m"],
                case["d"],
                case["h"],
                case["i"],
                case["s"],
                case["f"],
                case["date_string"]
            ])
        });
        let actual = interval(text).map(|i| {
            let f = i.fields();
            json!([f.y, f.m, f.d, f.h, f.i, f.s, f.f, i.date_string()])
        });
        check.compare(text, &expected, actual);
    }
    // `-2400`: a zone correction alone (PHP: "contains non-relative
    // elements"), which the parser reads only after a time.
    check.finish(0);
}

/// The first dates of a period (at most 8), as PHP's iterator gives them.
fn period(
    first: &DateTimeImmutable,
    step: impl Fn(&DateTimeImmutable) -> Result<DateTimeImmutable, DateError>,
) -> Result<Value, DateError> {
    let mut dates = vec![first.format(F)];
    let mut current = first.clone();
    while dates.len() < 8 {
        current = step(&current)?;
        dates.push(current.format(F));
    }
    Ok(json!(dates))
}

#[test]
fn date_period() {
    let mut check = Check::default();
    for case in data()["period"].as_array().expect("period") {
        let text = case["text"].as_str().expect("text");
        let i = interval(text).expect(text);
        let date = start(&case["start"]);
        check.compare(
            &format!("{text} from {}", case["start"]),
            &case["dates"],
            period(&date, |d| d.period_step(&i)),
        );
    }
    check.finish(0);
}

#[test]
fn iso_date_period() {
    let mut check = Check::default();
    for case in data()["iso_period"].as_array().expect("iso_period") {
        let spec = case["interval"].as_str().expect("interval");
        let i = DateInterval::new(spec.as_bytes())
            .expect("supported duration")
            .expect("valid duration");
        let date = start(&case["start"]);
        check.compare(
            &format!("{spec} from {}", case["start"]),
            &case["dates"],
            period(&date, |d| d.period_step_iso(&i)),
        );
    }
    check.finish(0);
}

#[test]
fn add() {
    let mut check = Check::default();
    for case in data()["add"].as_array().expect("add") {
        let text = case["text"].as_str().expect("text");
        let i = interval(text).expect(text);
        let date = start(&case["start"]);
        check.compare(
            &format!("{text} from {}", case["start"]),
            &case["date"],
            date.add_relative(&i).map(|d| json!(d.format(F))),
        );
    }
    check.finish(0);
}
