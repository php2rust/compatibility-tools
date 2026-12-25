//! `strtotime()`, `createFromFormat(DATE_RFC2822)` and `gmdate()` against the
//! answers PHP 8.4.27 gave in the oracle (tests/data/dates.json,
//! `oracle/recorders/http_foundation_dates.php`). A text the port refuses
//! must be listed in `REFUSED_*`, so a change in what is read shows up;
//! every other text must give PHP's answer, `false` included.
//!
//! Upstream: none

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test helpers; a panic is a test failure"
)]

use php2rs_compatibility_tools::value::datetime::{DateTimeImmutable, TimeZone, gmdate};
use php2rs_compatibility_tools::value::{base64, dateparse};
use serde_json::Value as Json;

fn data() -> Json {
    serde_json::from_str(include_str!("data/dates.json")).unwrap()
}

fn text(field: &Json) -> Vec<u8> {
    base64::decode_strict(field.as_str().unwrap().as_bytes()).unwrap()
}

/// Texts PHP reads that the port refuses (`Unsupported`).
const REFUSED_STRTOTIME: &[&str] = &[
    "a",
    "x",
    "EST",
    "CET",
    "0x10",
    "May",
    "may",
    "sept",
    "Sept",
    "next",
    "last",
    "ago",
    "first",
    "third",
    "week",
    "day",
    "monday next week",
    "next monday",
    "last friday",
    "this week",
    "Fri, 20 May 2011 15:25:52 GMT+2",
    "Fri, 20 May 2011 15:25:52 EST",
    "Fri, 20 May 2011 15:25:52 PST",
    "Fri, 20 May 2011 15:25:52 CET",
    "Fri, 20 May 2011 15:25:52 XYZ",
    "Fri, 20 May 2011 15:25:52 GMT GMT",
    "May 20 2011",
    "May 20, 2011",
    "Fri, 20 May 2011 15:25:52.5 GMT",
    "Fri, 20 Mai 2011 15:25:52 GMT",
    "Fri, 20 May 99999 15:25:52 GMT",
    "2011/05/20",
    "05/20/2011",
    "20.05.2011",
    "20151301",
    "20150132",
    "99999999",
    "201501012500",
    "201501011260",
    "20150101120061",
    "2400600001",
    "201501011",
    "+1 weekday",
    "1234567890",
    "-",
    "+",
    "1.5",
    "Tue,",
    ",",
    ";",
    "\"",
    "Fri, 20 May 2011 15:25:52 GMT; path=/",
    "Fri, 20 May 2011 15:25:52 GMTx",
    "15:25:52",
    "15:25",
];

const REFUSED_RFC2822: &[&str] = &[
    "Fri, 20 May 2011 15:25:52 GMT+2",
    "Fri, 20 May 2011 15:25:52 EST",
    "Fri, 20 May 2011 15:25:52 PST",
    "Fri, 20 May 2011 15:25:52 CET",
    "Fri, 20 May 2011 15:25:52 XYZ",
    "Fri, 20 May 2011 15:25:52 GMT GMT",
    "Fri, 20 May 2011 15:25:52.5 GMT",
    "Fri, 20 Mai 2011 15:25:52 GMT",
    "Fri, 20 May 2011 15:25:52 GMTx",
    "Tue, 4 Sep 2012 20:00:00 EST",
    "Tue, 4 Sep 2012 20:00:00 Europe/Paris",
    "Tue, 4 Sep 2012 20:00:00 a",
];

#[test]
fn strtotime_matches_php() {
    let data = data();
    let base = data["base"].as_i64().unwrap();
    assert_eq!(data["timezone"], "UTC");
    let mut refused = Vec::new();
    for case in data["strtotime"].as_array().unwrap() {
        let input = text(&case[0]);
        let shown = String::from_utf8_lossy(&input).into_owned();
        match dateparse::strtotime(&input, base) {
            Ok(answer) => assert_eq!(answer, case[1].as_i64(), "strtotime({shown:?})"),
            Err(_) => refused.push(shown),
        }
    }
    assert_eq!(refused, REFUSED_STRTOTIME);
}

#[test]
fn rfc2822_matches_php() {
    let mut refused = Vec::new();
    for case in data()["rfc2822"].as_array().unwrap() {
        let input = text(&case[0]);
        let shown = String::from_utf8_lossy(&input).into_owned();
        match dateparse::create_from_format_rfc2822(&input) {
            Ok(None) => assert!(
                case[1].is_null(),
                "createFromFormat({shown:?}) is {}",
                case[1]
            ),
            Ok(Some(date)) => {
                let expected = &case[1];
                assert!(
                    !expected.is_null(),
                    "createFromFormat({shown:?}) is false in PHP"
                );
                assert_eq!(date.timestamp(), expected[0].as_i64().unwrap(), "{shown:?}");
                assert_eq!(date.timezone().name(), expected[2], "{shown:?}");
                assert_eq!(date.format("Y-m-d H:i:s.u T P"), expected[3], "{shown:?}");
            }
            Err(_) => {
                if !REFUSED_RFC2822.contains(&shown.as_str()) {
                    refused.push(shown);
                }
            }
        }
    }
    // Every refusal is listed; texts PHP rejects as well may be refused
    // too when their first error is in a word.
    let unexpected: Vec<_> = refused
        .into_iter()
        .filter(|shown| {
            data()["rfc2822"]
                .as_array()
                .unwrap()
                .iter()
                .any(|case| text(&case[0]) == shown.as_bytes() && !case[1].is_null())
        })
        .collect();
    assert!(
        unexpected.is_empty(),
        "refused but read by PHP: {unexpected:?}"
    );
}

#[test]
fn gmdate_matches_php() {
    for case in data()["gmdate"].as_array().unwrap() {
        let timestamp = case[0].as_i64().unwrap();
        assert_eq!(
            gmdate("D, d M Y H:i:s T", timestamp),
            case[1],
            "{timestamp}"
        );
        assert_eq!(
            gmdate("D, d-M-Y H:i:s T", timestamp),
            case[2],
            "{timestamp}"
        );
        assert_eq!(gmdate("D, d M Y H:i:s", timestamp), case[3], "{timestamp}");
    }
}

/// `gmdate()` with the other format characters, as PHP 8.4.27 answers.
#[test]
fn gmdate_formats_every_character() {
    for (timestamp, expected) in [
        (
            0,
            "70 1970 +1970 0 1970 01 0 31 1 st am AM 12 12 041 Z Thu, 01 Jan 1970 00:00:00 +0000 Thu 4",
        ),
        (
            1_798_182_610,
            "26 2026 +2026 0 2026 52 358 31 12 th am AM 7 07 340 Z Fri, 25 Dec 2026 07:10:10 +0000 Fri 5",
        ),
        (
            951_782_400,
            "00 2000 +2000 1 2000 09 59 29 2 th am AM 12 12 041 Z Tue, 29 Feb 2000 00:00:00 +0000 Tue 2",
        ),
        (
            1_704_067_199,
            "23 2023 +2023 0 2023 52 364 31 12 st pm PM 11 11 041 Z Sun, 31 Dec 2023 23:59:59 +0000 Sun 7",
        ),
        (
            1_230_768_000,
            "09 2009 +2009 0 2009 01 0 31 1 st am AM 12 12 041 Z Thu, 01 Jan 2009 00:00:00 +0000 Thu 4",
        ),
        (
            1_262_304_000,
            "10 2010 +2010 0 2009 53 0 31 1 st am AM 12 12 041 Z Fri, 01 Jan 2010 00:00:00 +0000 Fri 5",
        ),
        (
            -62_135_596_800,
            "01 0001 +0001 0 1 01 0 31 1 st am AM 12 12 041 Z Mon, 01 Jan 0001 00:00:00 +0000 Mon 1",
        ),
        (
            -1,
            "69 1969 +1969 0 1970 01 364 31 12 st pm PM 11 11 041 Z Wed, 31 Dec 1969 23:59:59 +0000 Wed 3",
        ),
        (
            253_402_300_800,
            "00 +10000 +10000 1 9999 52 0 31 1 st am AM 12 12 041 Z Sat, 01 Jan 10000 00:00:00 +0000 Sat 6",
        ),
        (
            43_200,
            "70 1970 +1970 0 1970 01 0 31 1 st pm PM 12 12 541 Z Thu, 01 Jan 1970 12:00:00 +0000 Thu 4",
        ),
        (
            -99_999_999_999,
            "-99 -1199 -1199 0 -1199 07 45 28 2 th pm PM 2 02 634 Z Thu, 15 Feb -1199 14:13:21 +0000 Thu 4",
        ),
    ] {
        assert_eq!(
            gmdate("y x X L o W z t n S a A g h B p r D N", timestamp),
            expected,
            "{timestamp}"
        );
    }
}

/// `$date->setTimezone($zone)->format('p r B g')`, as PHP 8.4.27 answers.
#[test]
fn format_in_a_zone() {
    for (zone, expected) in [
        (TimeZone::Utc, "Z Fri, 25 Dec 2026 07:10:10 +0000 340 7"),
        (TimeZone::Zulu, "Z Fri, 25 Dec 2026 07:10:10 +0000 340 7"),
        (
            TimeZone::Gmt,
            "+00:00 Fri, 25 Dec 2026 07:10:10 +0000 340 7",
        ),
        (
            TimeZone::Offset(0),
            "Z Fri, 25 Dec 2026 07:10:10 +0000 340 7",
        ),
        (
            TimeZone::Offset(19_800),
            "+05:30 Fri, 25 Dec 2026 12:40:10 +0530 340 12",
        ),
    ] {
        let date = DateTimeImmutable::from_timestamp(1_798_182_610, 0, zone);
        assert_eq!(date.format("p r B g"), expected);
    }
}
