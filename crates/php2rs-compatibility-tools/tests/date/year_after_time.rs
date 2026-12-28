//! Replays `tests/date/data/year_after_time.json`: what PHP 8.4.27 answered
//! for a year after a time, such as `Nov 6 08:49:37 1994`, and for names
//! such as `thurs`, which are no day names
//! (`scripts/record.sh date-year-after-time`,
//! `oracle/recorders/php_date_year_after_time.php`). Refused cases are
//! counted.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{DateError, DateTimeImmutable, DateTimeZone};
use serde_json::{Value, json};

#[test]
fn years_after_times() {
    let cases: Vec<Value> = serde_json::from_str(include_str!("data/year_after_time.json"))
        .expect("year_after_time.json");
    let utc = DateTimeZone::new("UTC").expect("UTC");
    let mut refused = Vec::new();
    let mut mismatches = Vec::new();
    for expected in cases {
        let text = expected["text"].as_str().expect("text");
        let actual = match DateTimeImmutable::new(text, Some(&utc)) {
            Err(DateError::Unsupported(_)) => {
                refused.push(text.to_owned());
                continue;
            }
            Err(e) => json!({"text": text, "message": e.message()}),
            Ok(date) => {
                let format = expected["format"].as_str().unwrap_or("Y-m-d H:i:s P");
                json!({"text": text, "format": format, "date": date.format(format)})
            }
        };
        if actual != expected {
            mismatches.push(format!("expected {expected}\n     got {actual}"));
        }
    }
    assert!(
        mismatches.is_empty(),
        "{} mismatches:\n{}",
        mismatches.len(),
        mismatches.join("\n")
    );
    // `pm` after a space, other texts after a time that are no year, a letter
    // directly
    // after the year, and `thurs` before another text.
    assert_eq!(310, refused.len(), "refused cases changed: {refused:#?}");
}
