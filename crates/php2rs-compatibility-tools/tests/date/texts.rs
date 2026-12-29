//! Replays `tests/date/data/date_texts.json`, what PHP 8.4.27 read in date
//! texts (`scripts/record.sh date-texts`,
//! `oracle/recorders/php_date_texts.php`): `date_parse()` with its warnings,
//! errors and relative part, `modify()`, the constructor,
//! `DateInterval::createFromDateString()` and `add()`.
//!
//! Upstream: none

#![allow(clippy::unwrap_used, reason = "a panic is a test failure")]

use std::collections::BTreeMap;
use std::{env, fs, thread};

use php2rs_compatibility_tools::date::{
    DateParse, DateTimeImmutable, DateTimeZone, DayOfMonth, RelativeInterval, date_parse,
};
use serde_json::{Map, Value, json};

const F: &str = "Y-m-d H:i:s.u e";

/// The bases of the recorder.
fn bases() -> [DateTimeImmutable; 4] {
    [
        ("2020-02-29 13:14:15.678901", "UTC"),
        ("2021-03-28 01:30:00", "Europe/Paris"),
        ("2023-12-31 23:59:59", "America/New_York"),
        ("2022-07-13 00:00:00", "+02:00"),
    ]
    .map(|(text, zone)| {
        DateTimeImmutable::new(text, Some(&DateTimeZone::new(zone).unwrap())).unwrap()
    })
}

/// `date_parse()` as the recorder writes it: without what is empty.
fn compact(p: &DateParse) -> Map<String, Value> {
    let mut out = Map::new();
    let mut set = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            out.insert(key.to_owned(), value);
        }
    };
    for (key, value) in [
        ("year", p.year),
        ("month", p.month),
        ("day", p.day),
        ("hour", p.hour),
        ("minute", p.minute),
        ("second", p.second),
        ("fraction", p.fraction),
    ] {
        set(key, value.map(Value::from));
    }
    let notices = |list: &BTreeMap<usize, &str>| {
        (!list.is_empty()).then(|| {
            list.iter()
                .map(|(at, message)| (at.to_string(), json!(message)))
                .collect::<Map<_, _>>()
                .into()
        })
    };
    set("warnings", notices(&p.warnings));
    set("errors", notices(&p.errors));
    set(
        "warning_count",
        (p.warning_count > 0).then(|| json!(p.warning_count)),
    );
    set(
        "error_count",
        (p.error_count > 0).then(|| json!(p.error_count)),
    );
    if p.is_localtime {
        set("is_localtime", Some(json!(true)));
        let zone_type = p.zone.as_ref().map_or(0, DateTimeZone::timezone_type);
        set("zone_type", Some(json!(zone_type)));
        if let Some(zone) = &p.zone {
            let name = zone.get_name();
            match zone_type {
                3 => {
                    set("tz_id", Some(json!(name)));
                    set("tz_abbr", (name == "UTC").then(|| json!(name)));
                }
                kind => {
                    let date = DateTimeImmutable::from_parts(0, 0, zone.clone());
                    let dst = date.format("I") == "1";
                    let offset = date.get_offset() - if dst { 3600 } else { 0 };
                    set("zone", Some(json!(offset)));
                    set("is_dst", dst.then(|| json!(true)));
                    set("tz_abbr", (kind == 2).then(|| json!(name)));
                }
            }
        }
    }
    if let Some(r) = p.relative {
        let mut relative = Map::new();
        for (key, value) in [
            ("year", r.year),
            ("month", r.month),
            ("day", r.day),
            ("hour", r.hour),
            ("minute", r.minute),
            ("second", r.second),
            ("weekday", r.weekday.unwrap_or(0)),
            ("weekdays", r.weekdays.unwrap_or(0)),
        ] {
            if value != 0 {
                relative.insert(key.to_owned(), json!(value));
            }
        }
        for (key, value) in [
            (
                "first_day_of_month",
                r.day_of_month == Some(DayOfMonth::First),
            ),
            (
                "last_day_of_month",
                r.day_of_month == Some(DayOfMonth::Last),
            ),
        ] {
            if value {
                relative.insert(key.to_owned(), json!(true));
            }
        }
        set("relative", Some(relative.into()));
    }
    out
}

type Wrong = BTreeMap<&'static str, Vec<String>>;

fn replay(cases: &[Value]) -> Wrong {
    let bases = bases();
    let paris = DateTimeZone::new("Europe/Paris").unwrap();
    let mut wrong = Wrong::new();
    let mut check = |what: &'static str, text: &str, expected: &Value, actual: &Value| {
        if expected != actual {
            wrong
                .entry(what)
                .or_default()
                .push(format!("{text:?}\n  PHP  {expected}\n  here {actual}"));
        }
    };
    for case in cases {
        let text = case[0].as_str().unwrap();
        let mut actual = compact(&date_parse(text));
        if case[1].get("error_count").is_some() {
            if let Err(e) = DateTimeImmutable::new(text, None) {
                actual.insert("message".to_owned(), json!(e.message()));
            }
            check("date_parse", text, &case[1], &actual.into());
            continue;
        }
        check("date_parse", text, &case[1], &actual.into());
        let show = |date: Result<DateTimeImmutable, _>| match date {
            Ok(date) => json!(date.format(F)),
            Err(e) => json!(format!("{e}")),
        };
        let modified: Value = bases.iter().map(|b| show(b.modify(text))).collect();
        check("modify", text, &case[2], &modified);
        if !case[3].is_null() {
            let new = show(DateTimeImmutable::new(text, Some(&paris)));
            check("new", text, &case[3], &new);
        }
        match RelativeInterval::create_from_date_string(text) {
            Ok(interval) => {
                let f = interval.fields();
                let fields = json!([f.y, f.m, f.d, f.h, f.i, f.s, f.f]);
                check("interval", text, &case[4], &fields);
                let sums: Value = bases
                    .iter()
                    .map(|b| show(b.add_relative(&interval)))
                    .collect();
                check("add", text, &case[5], &sums);
            }
            Err(e) => check("interval", text, &case[4], &json!(e.message())),
        }
    }
    wrong
}

#[test]
fn date_texts() {
    let path = env::var("DATE_TEXTS").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/date/data/date_texts.json"
        )
        .to_owned()
    });
    let data: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    let cases = data["texts"].as_array().unwrap();
    let threads = thread::available_parallelism().map_or(1, usize::from);
    let mut wrong = Wrong::new();
    thread::scope(|scope| {
        let parts: Vec<_> = cases
            .chunks(cases.len().div_ceil(threads))
            .map(|part| scope.spawn(|| replay(part)))
            .collect();
        for part in parts {
            for (what, list) in part.join().unwrap() {
                wrong.entry(what).or_default().extend(list);
            }
        }
    });
    let shown: usize = env::var("SHOW").map_or(5, |n| n.parse().unwrap());
    let report: Vec<String> = wrong
        .iter()
        .map(|(what, list)| {
            let first: Vec<_> = list.iter().take(shown).map(String::as_str).collect();
            format!("{what}: {} wrong\n{}", list.len(), first.join("\n"))
        })
        .collect();
    assert_eq!(report.len(), 0, "{}", report.join("\n"));
}
