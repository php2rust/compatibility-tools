//! Replays `tests/data/intervals.json`, what PHP 8.4.27 answered in the
//! oracle (`scripts/record.sh date`, `oracle/recorders/php_date_intervals.php`):
//! `add()`, `sub()` and `diff()`.
//!
//! Every answer this port gives must be PHP's. A case outside what the port
//! computes is refused (`DateError::Unsupported`); each test pins how many
//! recorded cases are refused, so a change in the refused set shows up
//! here.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{DateError, DateTimeImmutable, DateTimeZone};
use php2rs_compatibility_tools::value::date_interval::DateInterval;
use serde_json::{Value, json};

const ADD_SUB_REFUSED: usize = 0;

const F: &str = "Y-m-d H:i:s.u P e T I";

fn data() -> Value {
    serde_json::from_str(include_str!("data/intervals.json")).expect("tests/data/intervals.json")
}

fn date_at(timestamp: &Value, microsecond: &Value, zone: &Value) -> DateTimeImmutable {
    let zone = zone.as_str().expect("zone");
    DateTimeImmutable::create_from_timestamp(timestamp.as_i64().expect("timestamp"))
        .expect("timestamp")
        .set_timezone(&DateTimeZone::new(zone).expect(zone))
        .set_microsecond(microsecond.as_i64().expect("microsecond"))
        .expect("microsecond")
}

/// Compares the answers; refusals are counted, not compared.
#[derive(Default)]
struct Check {
    mismatches: Vec<String>,
    refused: usize,
}

impl Check {
    fn compare(&mut self, context: &str, expected: &Value, actual: Result<Value, DateError>) {
        match actual {
            Err(DateError::Unsupported(_)) => self.refused += 1,
            Err(e) => self
                .mismatches
                .push(format!("{context}: expected {expected}, got {e}")),
            Ok(v) if &v != expected => {
                self.mismatches
                    .push(format!("{context}: expected {expected}, got {v}"));
            }
            Ok(_) => {}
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

#[test]
fn add_and_sub() {
    let mut check = Check::default();
    for case in data()["shift"].as_array().expect("shift") {
        let date = date_at(&case["timestamp"], &case["microsecond"], &case["zone"]);
        assert_eq!(case["date"], json!(date.format(F)), "base {case}");
        let spec = case["interval"].as_str().expect("interval");
        let mut interval = DateInterval::new(spec.as_bytes())
            .expect("supported duration")
            .expect("valid duration");
        interval.invert = case["invert"].as_bool().expect("invert");
        interval.microsecond = case["f"].as_i64().expect("f");
        let context = format!(
            "{} {spec} invert={} f={}",
            case["date"], interval.invert, interval.microsecond
        );
        check.compare(
            &format!("add {context}"),
            &case["add"],
            date.add(&interval).map(|d| json!(d.format(F))),
        );
        check.compare(
            &format!("sub {context}"),
            &case["sub"],
            date.sub(&interval).map(|d| json!(d.format(F))),
        );
    }
    check.finish(ADD_SUB_REFUSED);
}

#[test]
fn diff() {
    let mut check = Check::default();
    for case in data()["diff"].as_array().expect("diff") {
        let (a, b) = (&case["a"], &case["b"]);
        let from = date_at(&a[0], &a[1], &a[2]);
        let to = date_at(&b[0], &b[1], &b[2]);
        let actual = from.diff(&to).map(|d| {
            let i = d.interval;
            json!([
                i.y,
                i.m,
                i.d,
                i.h,
                i.i,
                i.s,
                i.microsecond,
                i64::from(i.invert),
                d.days
            ])
        });
        check.compare(&format!("{a} -> {b}"), &case["result"], actual);
    }
    // The 2 x 150 pairs from an identifier zone other than UTC
    // (Europe/Paris twice, America/New_York twice), and 21 pairs of two
    // offsets where the target falls in another month.
    check.finish(321);
}
