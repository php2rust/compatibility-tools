//! Replays `tests/date/data/zone_after.json`: what PHP 8.4.27 answered for
//! zone corrections after texts without a time, such as `+1 hour +05:00`
//! (`scripts/record.sh date-zone-after`,
//! `oracle/recorders/php_date_zone_after.php`). Refused cases are counted.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{DateError, DateTimeImmutable, DateTimeZone};
use serde_json::{Value, json};

#[test]
fn zone_corrections_after_other_texts() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("data/zone_after.json")).expect("zone_after.json");
    let utc = DateTimeZone::new("UTC").expect("UTC");
    let mut refused = 0;
    let mut mismatches = Vec::new();
    for expected in cases {
        let text = expected["text"].as_str().expect("text");
        let now = DateTimeImmutable::new("now", Some(&utc)).expect("now");
        let given = expected["given"]
            .as_str()
            .map(|name| DateTimeZone::new(name).expect("zone"));
        let actual = match DateTimeImmutable::new(text, given.as_ref()) {
            Err(DateError::Unsupported(_)) => {
                refused += 1;
                continue;
            }
            Err(e) => json!({"given": expected["given"], "text": text, "message": e.message()}),
            Ok(date) => {
                let zone = date.get_timezone();
                let mut actual = json!({
                    "given": expected["given"],
                    "text": text,
                    "offset": date.get_offset(),
                    "name": zone.get_name(),
                    "type": zone.timezone_type(),
                });
                if expected.get("time").is_some() {
                    actual["time"] = json!(date.format("H:i:s"));
                } else {
                    let seconds = date.get_timestamp() - now.get_timestamp();
                    actual["seconds"] = json!((seconds + 5).div_euclid(10) * 10);
                }
                actual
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
    // Words and dates with a zone directly after them (`now+05:00`), and a
    // letter directly after a zone.
    assert_eq!(390, refused, "refused cases changed");
}
