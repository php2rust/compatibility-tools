//! `IntlDateFormatter` against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_date.php` (`scripts/record.sh intl-format-date`). A
//! case this port refuses (`Error::Unsupported`) is counted, not compared.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::env;

use php2rs_compatibility_tools::date;
use php2rs_compatibility_tools::intl_format::{Error, IntlDateFormatter};
use serde_json::Value as Json;

const TYPES: [i32; 5] = [
    IntlDateFormatter::NONE,
    IntlDateFormatter::FULL,
    IntlDateFormatter::LONG,
    IntlDateFormatter::MEDIUM,
    IntlDateFormatter::SHORT,
];

#[derive(Default)]
struct Tally {
    ok: usize,
    refused: Vec<String>,
    failures: Vec<String>,
}

impl Tally {
    fn check(&mut self, ctx: &str, want: &Json, got: Result<String, Error>) {
        match (want, got) {
            (_, Err(Error::Unsupported(why))) => self.refused.push(format!("{ctx}\t{why}")),
            (Json::String(w), Ok(g)) if *w == g => self.ok += 1,
            (w, g) => self.failures.push(format!("{ctx}: php {w} port {g:?}")),
        }
    }
}

fn data() -> Json {
    serde_json::from_str(include_str!("data/date.json")).unwrap()
}

fn report(name: &str, t: &Tally) {
    eprintln!(
        "{name}: {} match, {} refused, {} differ",
        t.ok,
        t.refused.len(),
        t.failures.len()
    );
    for f in t.failures.iter().take(
        env::var("SHOW")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(40),
    ) {
        eprintln!("  {f}");
    }
    // REFUSED=1: why the refused cases were refused, counted.
    if env::var_os("REFUSED").is_some() {
        let mut why = BTreeMap::<&str, usize>::new();
        for r in &t.refused {
            let reason = r.split_once('\t').map_or(r.as_str(), |(_, w)| {
                w.trim_start_matches("Not supported by this port: ")
            });
            *why.entry(reason).or_default() += 1;
        }
        for (reason, n) in why {
            eprintln!("  refused {n}: {reason}");
        }
        for r in t.refused.iter().filter(|r| r.contains("outside")).take(5) {
            eprintln!("  e.g. {r}");
        }
    }
}

#[test]
fn styles() {
    let data = data();
    let mut t = Tally::default();
    let mut patterns = Tally::default();
    for row in data["styles"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        for (i, (&d, &tt)) in TYPES
            .iter()
            .flat_map(|d| TYPES.iter().map(move |t| (d, t)))
            .enumerate()
        {
            let ctx = format!("{locale} {d}/{tt}");
            let f =
                IntlDateFormatter::new(Some(locale), d, tt, Some("America/New_York"), None, None);
            match f {
                Ok(f) => {
                    patterns.check(&ctx, &row["patterns"][i], Ok(f.get_pattern().to_owned()));
                    t.check(&ctx, &row["out"][i], f.format_timestamp(1_700_000_000.0));
                }
                Err(e) => t.check(&ctx, &row["out"][i], Err(e)),
            }
        }
    }
    report("style patterns", &patterns);
    report("styles", &t);
    assert!(patterns.failures.is_empty() && t.failures.is_empty());
}

fn formatter(locale: &str, zone: &str, pattern: &str) -> Result<IntlDateFormatter, Error> {
    IntlDateFormatter::new(
        Some(locale),
        IntlDateFormatter::FULL,
        IntlDateFormatter::FULL,
        Some(zone),
        None,
        Some(pattern),
    )
}

#[test]
fn traditional() {
    let data = data();
    let mut t = Tally::default();
    for row in data["traditional"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let got = IntlDateFormatter::new(
            Some(locale),
            IntlDateFormatter::FULL,
            IntlDateFormatter::NONE,
            Some("UTC"),
            Some(IntlDateFormatter::TRADITIONAL),
            None,
        )
        .and_then(|f| f.format_timestamp(1_700_000_000.0));
        t.check(locale, &row["out"], got);
    }
    report("traditional", &t);
    assert_eq!(t.failures, Vec::<String>::new());
}

#[test]
fn corpus() {
    let data = data();
    let instants = [
        0.0,
        1_700_000_000.0,
        1_720_000_000.789,
        -10_000_000_000.0,
        951_782_400.0,
        4_102_444_800.0,
        253_402_300_799.0,
    ];
    let mut t = Tally::default();
    for row in data["corpus"].as_array().unwrap() {
        let (pattern, locale) = (
            row["pattern"].as_str().unwrap(),
            row["locale"].as_str().unwrap(),
        );
        for (i, ts) in instants.iter().enumerate() {
            let ctx = format!("{locale} {pattern:?} {ts}");
            let got = formatter(locale, "America/New_York", pattern)
                .and_then(|f| f.format_timestamp(*ts));
            t.check(&ctx, &row["out"][i], got);
        }
    }
    report("corpus", &t);
    assert_eq!(t.failures, Vec::<String>::new());
}

#[test]
fn zones() {
    let data = data();
    let mut t = Tally::default();
    for row in data["zones"].as_array().unwrap() {
        let (pattern, locale, zone) = (
            row["pattern"].as_str().unwrap(),
            row["locale"].as_str().unwrap(),
            row["zone"].as_str().unwrap(),
        );
        for (i, ts) in [1_700_000_000.0, 1_720_000_000.0].iter().enumerate() {
            let ctx = format!("{locale} {pattern} {zone} {ts}");
            let got = formatter(locale, zone, pattern).and_then(|f| f.format_timestamp(*ts));
            t.check(&ctx, &row["out"][i], got);
        }
    }
    report("zones", &t);
    assert_eq!(t.failures, Vec::<String>::new());
}

fn thrown(e: &Error) -> Json {
    match e {
        Error::IntlException(m) => serde_json::json!({"throws": ["IntlException", m]}),
        Error::ValueError(m) => serde_json::json!({"throws": ["ValueError", m]}),
        Error::Unsupported(m) => serde_json::json!({"unsupported": m}),
    }
}

#[test]
fn probes() {
    let data = data();
    let mut t = Tally::default();
    let types = [
        (IntlDateFormatter::FULL, IntlDateFormatter::FULL),
        (IntlDateFormatter::SHORT, IntlDateFormatter::SHORT),
        (IntlDateFormatter::NONE, IntlDateFormatter::NONE),
    ];
    for row in data["probes"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        for (i, (d, tt)) in types.iter().enumerate() {
            let ctx = format!("{locale:?} {d}/{tt}");
            let want = &row["out"][i];
            match IntlDateFormatter::new(Some(locale), *d, *tt, Some("UTC"), None, None) {
                Ok(f) => {
                    t.check(&ctx, &row["patterns"][i], Ok(f.get_pattern().to_owned()));
                    t.check(&ctx, want, f.format_timestamp(1_700_000_000.0));
                }
                Err(e @ Error::Unsupported(_)) => t.check(&ctx, want, Err(e)),
                Err(e) => {
                    if thrown(&e) == *want {
                        t.ok += 1;
                    } else {
                        t.failures.push(format!("{ctx}: php {want} port {e:?}"));
                    }
                }
            }
        }
    }
    report("probes", &t);
    assert_eq!(t.failures, Vec::<String>::new());
}

#[test]
fn inputs() {
    let data = data();
    let f = IntlDateFormatter::new(
        Some("en"),
        IntlDateFormatter::FULL,
        IntlDateFormatter::FULL,
        Some("Europe/Berlin"),
        None,
        Some("yyyy-MM-dd HH:mm:ss.SSS zzzz"),
    )
    .unwrap();
    let mut t = Tally::default();
    let cases = data["inputs"].as_array().unwrap();
    let find = |name: &str| cases.iter().find(|c| c["input"] == name).unwrap()["out"].clone();
    t.check("int", &find("int"), f.format_timestamp(1_700_000_000.0));
    t.check(
        "float",
        &find("float"),
        f.format_timestamp(1_700_000_000.789),
    );
    t.check(
        "negative float",
        &find("negative float"),
        f.format_timestamp(-1.5),
    );
    t.check("NAN", &find("NAN"), f.format_timestamp(f64::NAN));
    let utc = date::DateTimeImmutable::new("@1700000000", None).unwrap();
    t.check(
        "DateTime UTC",
        &find("DateTime UTC"),
        f.format_datetime(&utc),
    );
    let tokyo = date::DateTimeImmutable::new(
        "2024-07-03 09:46:40.123456",
        Some(&date::DateTimeZone::new("Asia/Tokyo").unwrap()),
    )
    .unwrap();
    t.check(
        "DateTimeImmutable Tokyo",
        &find("DateTimeImmutable Tokyo"),
        f.format_datetime(&tokyo),
    );
    report("inputs", &t);
    assert!(t.failures.is_empty() && t.refused.is_empty());
}

#[test]
fn errors() {
    let data = data();
    let mut t = Tally::default();
    for row in data["errors"].as_array().unwrap() {
        let a = &row["args"];
        let ctx = a.to_string();
        let got = IntlDateFormatter::new(
            a[0].as_str(),
            i32::try_from(a[1].as_i64().unwrap()).unwrap(),
            i32::try_from(a[2].as_i64().unwrap()).unwrap(),
            a[3].as_str(),
            Some(i32::try_from(a[4].as_i64().unwrap()).unwrap()),
            a[5].as_str(),
        );
        match (got, row.get("throws")) {
            (Err(e @ Error::Unsupported(_)), _) => t.refused.push(format!("{ctx}\t{e}")),
            (Err(e), Some(want)) => {
                if thrown(&e)["throws"] == *want {
                    t.ok += 1;
                } else {
                    t.failures.push(format!("{ctx}: php {want} port {e:?}"));
                }
            }
            (Ok(f), None) => {
                t.check(&ctx, &row["pattern"], Ok(f.get_pattern().to_owned()));
                t.check(&ctx, &row["out"], f.format_timestamp(1_700_000_000.0));
            }
            (got, want) => t.failures.push(format!("{ctx}: php {want:?} port {got:?}")),
        }
    }
    report("errors", &t);
    assert_eq!(t.failures, Vec::<String>::new());
}

#[test]
fn periods() {
    let data = data();
    let day = 1_699_920_000.0;
    let times = [
        0, 30, 1800, 21_600, 43_200, 43_230, 43_260, 45_000, 64_800, 77_400, 86_399,
    ];
    let mut t = Tally::default();
    for row in data["periods"].as_array().unwrap() {
        let (pattern, locale) = (
            row["pattern"].as_str().unwrap(),
            row["locale"].as_str().unwrap(),
        );
        for (i, s) in times.iter().enumerate() {
            let ctx = format!("{locale} {pattern:?} +{s}");
            let got = formatter(locale, "UTC", pattern)
                .and_then(|f| f.format_timestamp(day + f64::from(*s)));
            t.check(&ctx, &row["out"][i], got);
        }
    }
    report("periods", &t);
    assert!(t.failures.is_empty() && t.refused.is_empty());
}
