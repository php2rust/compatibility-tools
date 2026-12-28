//! Replays `tests/date/data/signed_year.json`: what PHP 8.4.27 answered for
//! ISO dates whose year has a sign, such as `+99999999-07-01 09:00`
//! (`scripts/record.sh date-signed-year`,
//! `oracle/recorders/php_date_signed_year.php`). Refused cases are counted.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{DateError, DateTimeImmutable, DateTimeZone};
use serde_json::{Value, json};

#[test]
fn dates_with_a_signed_year() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("data/signed_year.json")).expect("signed_year.json");
    let utc = DateTimeZone::new("UTC").expect("UTC");
    let mut refused = Vec::new();
    let mut mismatches = Vec::new();
    for expected in cases {
        let text = expected["text"].as_str().expect("text");
        let actual = match DateTimeImmutable::new(text, Some(&utc)) {
            Err(DateError::Unsupported(_)) => {
                refused.push(expected);
                continue;
            }
            Err(e) => json!({"text": text, "message": e.message()}),
            Ok(date) => json!({"text": text, "date": date.format("Y-m-d H:i:s.v P")}),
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
    // The two years at the ends of the 64-bit timestamp, which PHP overflows,
    // and years of one and three digits before a time.
    assert_eq!(6, refused.len(), "refused cases changed: {refused:#?}");
}
