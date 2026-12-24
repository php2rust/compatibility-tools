//! `DateTime::format()` and `DateTimeImmutable::format()` against PHP 8.4.27.
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use php2rs_compatibility_tools::value::datetime::{DateTime, DateTimeImmutable, Fields, TimeZone};

#[test]
fn format_hour_matches_php() {
    let cases: Vec<(i64, String, String)> =
        serde_json::from_str(include_str!("data/format_hour.json")).unwrap();
    assert_eq!(cases.len(), 24);
    for (hour, mutable, immutable) in cases {
        let date = DateTimeImmutable::from_fields(
            Fields {
                year: 2010,
                month: 1,
                day: 1,
                hour,
                minute: 11,
                second: 12,
                microsecond: 0,
            },
            TimeZone::Utc,
        );
        assert_eq!(date.format(r"G H \G"), immutable, "hour {hour}");
        assert_eq!(
            DateTime::new(date).format(r"G H \G"),
            mutable,
            "hour {hour}"
        );
    }
}
