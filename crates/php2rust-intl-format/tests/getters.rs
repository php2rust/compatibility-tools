//! The getters and setters of `NumberFormatter` and `IntlDateFormatter`,
//! and `IntlCalendar`, against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_getters.php` (`scripts/record.sh intl-format-getters`).
//! A case this port refuses (`Error::Unsupported`) is counted, not
//! compared.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::env;

use php2rust_intl_format::{
    Calendar, Error, IntlCalendar, IntlDateFormatter, Number, NumberFormatter,
};
use serde_json::{Value as Json, json};

#[derive(Default)]
struct Tally {
    ok: usize,
    refused: Vec<String>,
    failures: Vec<String>,
}

impl Tally {
    fn check(&mut self, ctx: &str, want: &Json, got: Result<Json, Error>) {
        match got {
            Err(Error::Unsupported(why)) => self.refused.push(format!("{ctx}\t{why}")),
            Ok(g) if *want == g => self.ok += 1,
            Ok(g) => self.failures.push(format!("{ctx}: php {want} port {g}")),
            Err(e) => self.failures.push(format!("{ctx}: php {want} port {e:?}")),
        }
    }

    fn done(&self, name: &str) {
        eprintln!(
            "{name}: {} match, {} refused, {} differ",
            self.ok,
            self.refused.len(),
            self.failures.len()
        );
        for f in self.failures.iter().take(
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
            for r in &self.refused {
                let reason = r.split_once('\t').map_or(r.as_str(), |(_, w)| w);
                *why.entry(reason).or_default() += 1;
            }
            for (reason, n) in why {
                eprintln!("  refused {n}: {reason}");
            }
        }
        assert_eq!(self.failures, Vec::<String>::new(), "{name}");
    }
}

fn data() -> Json {
    serde_json::from_str(include_str!("data/getters.json")).unwrap()
}

fn style(name: &str) -> i32 {
    match name {
        "decimal" => NumberFormatter::DECIMAL,
        "percent" => NumberFormatter::PERCENT,
        "currency" => NumberFormatter::CURRENCY,
        other => panic!("style {other}"),
    }
}

fn number(value: &Json) -> Number {
    value
        .as_i64()
        .map_or_else(|| Number::Float(value.as_f64().unwrap()), Number::Int)
}

fn number_json(value: Option<Number>) -> Json {
    match value {
        None => Json::Bool(false),
        Some(Number::Int(i)) => json!(i),
        Some(Number::Float(f)) => json!(f),
    }
}

fn text_json(value: Option<String>) -> Json {
    value.map_or(Json::Bool(false), Json::String)
}

fn thrown(e: &Error) -> Result<Json, Error> {
    match e {
        Error::IntlException(m) => Ok(json!({"throws": ["IntlException", m]})),
        Error::ValueError(m) => Ok(json!({"throws": ["ValueError", m]})),
        Error::Unsupported(_) => Err(e.clone()),
    }
}

/// What `getters()` and `outputs()` of the recorder read.
fn compare_formatter(t: &mut Tally, ctx: &str, row: &Json, numbers: &[Json], f: &NumberFormatter) {
    for i in 0..=20 {
        t.check(
            &format!("{ctx} getAttribute({i})"),
            &row["attributes"][i],
            Ok(number_json(f.get_attribute(i32::try_from(i).unwrap()))),
        );
    }
    for i in 0..=8 {
        t.check(
            &format!("{ctx} getTextAttribute({i})"),
            &row["text"][i],
            f.get_text_attribute(i32::try_from(i).unwrap())
                .map(text_json),
        );
    }
    for i in 0..=17 {
        t.check(
            &format!("{ctx} getSymbol({i})"),
            &row["symbols"][i],
            f.get_symbol(i32::try_from(i).unwrap()).map(text_json),
        );
    }
    let mut outputs = Vec::new();
    for n in numbers {
        outputs.push(f.format(number(n), NumberFormatter::TYPE_DEFAULT));
    }
    outputs.push(f.format(Number::Float(f64::INFINITY), NumberFormatter::TYPE_DEFAULT));
    outputs.push(f.format(Number::Float(f64::NAN), NumberFormatter::TYPE_DEFAULT));
    outputs.push(f.format_currency(-1234.5, "USD"));
    outputs.push(f.format_currency(1234.5, "JPY"));
    for (i, got) in outputs.into_iter().enumerate() {
        t.check(
            &format!("{ctx} out[{i}]"),
            &row["out"][i],
            got.map(text_json),
        );
    }
}

#[test]
fn number_attributes() {
    let data = data();
    let numbers = data["numbers"].as_array().unwrap();
    let mut t = Tally::default();
    for row in data["number"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let name = row["style"].as_str().unwrap();
        let ctx = format!("{locale} {name} {}", row["sequence"]);
        let mut f = match NumberFormatter::new(Some(locale), style(name)) {
            Ok(f) => f,
            Err(e) => {
                t.check(&ctx, &Json::Null, Err(e));
                continue;
            }
        };
        for (i, step) in row["sequence"].as_array().unwrap().iter().enumerate() {
            let got = f.set_attribute(
                i32::try_from(step[0].as_i64().unwrap()).unwrap(),
                number(&step[1]),
            );
            t.check(
                &format!("{ctx} set {i}"),
                &row["set"][i],
                got.map(Json::Bool),
            );
        }
        compare_formatter(&mut t, &ctx, row, numbers, &f);
    }
    t.done("number_attributes");
}

#[test]
fn number_text_attributes() {
    let data = data();
    let numbers = data["numbers"].as_array().unwrap();
    let mut t = Tally::default();
    for row in data["text"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let name = row["style"].as_str().unwrap();
        let ctx = format!("{locale} {name} {}", row["sequence"]);
        let mut f = NumberFormatter::new(Some(locale), style(name)).unwrap();
        for (i, step) in row["sequence"].as_array().unwrap().iter().enumerate() {
            let got = f.set_text_attribute(
                i32::try_from(step[0].as_i64().unwrap()).unwrap(),
                step[1].as_str().unwrap(),
            );
            t.check(
                &format!("{ctx} set {i}"),
                &row["set"][i],
                Ok(Json::Bool(got)),
            );
        }
        compare_formatter(&mut t, &ctx, row, numbers, &f);
    }
    t.done("number_text_attributes");
}

#[test]
fn number_symbols() {
    let data = data();
    let numbers = data["numbers"].as_array().unwrap();
    let mut t = Tally::default();
    for row in data["symbols"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let name = row["style"].as_str().unwrap();
        let symbol = i32::try_from(row["symbol"].as_i64().unwrap()).unwrap();
        let value = row["value"].as_str().unwrap();
        let ctx = format!("{locale} {name} setSymbol({symbol}, {value:?})");
        let mut f = NumberFormatter::new(Some(locale), style(name)).unwrap();
        let got = f.set_symbol(symbol, value);
        t.check(&format!("{ctx} set"), &row["set"], got.map(Json::Bool));
        compare_formatter(&mut t, &ctx, row, numbers, &f);
    }
    t.done("number_symbols");
}

#[test]
fn calendars() {
    // The recorder's default locale, for `""`.
    php_intl::Locale::set_default("en_US");
    let data = data();
    let mut t = Tally::default();
    for row in data["calendars"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let got = IntlCalendar::create_instance(Some("UTC"), Some(locale)).map(|c| {
            json!([
                c.get_type(),
                c.get_locale(php2rust_intl_format::VALID_LOCALE)
                    .unwrap_or("?"),
                row["calendar"][2],
                c.get_first_day_of_week(),
                c.get_minimal_days_in_first_week(),
            ])
        });
        t.check(&format!("{locale} createInstance"), &row["calendar"], got);
        let formatter = (|| {
            let none = IntlDateFormatter::new(
                Some(locale),
                IntlDateFormatter::NONE,
                IntlDateFormatter::NONE,
                Some("UTC"),
                Some(IntlDateFormatter::GREGORIAN),
                None,
            )?;
            let medium = IntlDateFormatter::new(
                Some(locale),
                IntlDateFormatter::MEDIUM,
                IntlDateFormatter::MEDIUM,
                Some("UTC"),
                Some(IntlDateFormatter::GREGORIAN),
                None,
            )?;
            let o = none.get_calendar_object();
            Ok(json!([
                none.get_locale(),
                none.get_locale(),
                medium.get_locale(),
                row["formatter"][3],
                o.get_type(),
                o.get_locale(php2rust_intl_format::VALID_LOCALE)?,
                row["formatter"][6],
                o.get_first_day_of_week(),
                o.get_minimal_days_in_first_week(),
                medium
                    .get_calendar_object()
                    .get_locale(php2rust_intl_format::VALID_LOCALE)?,
            ]))
        })();
        let formatter = formatter.or_else(|e| thrown(&e));
        t.check(&format!("{locale} formatter"), &row["formatter"], formatter);
    }
    t.done("calendars");
}

#[test]
fn calendar_setters() {
    let data = data();
    let mut t = Tally::default();
    for row in data["calendar_setters"].as_array().unwrap() {
        let value = i32::try_from(row["value"].as_i64().unwrap()).unwrap();
        let mut c = IntlCalendar::create_instance(Some("UTC"), Some("en_US")).unwrap();
        let set = c
            .set_first_day_of_week(value)
            .map(Json::Bool)
            .or_else(|e| thrown(&e));
        let got = set.map(|s| json!([s, c.get_first_day_of_week()]));
        t.check(&format!("setFirstDayOfWeek({value})"), &row["first"], got);
        let mut c = IntlCalendar::create_instance(Some("UTC"), Some("en_US")).unwrap();
        let set = c
            .set_minimal_days_in_first_week(value)
            .map(Json::Bool)
            .or_else(|e| thrown(&e));
        let got = set.map(|s| json!([s, c.get_minimal_days_in_first_week()]));
        t.check(
            &format!("setMinimalDaysInFirstWeek({value})"),
            &row["minimal"],
            got,
        );
    }
    t.done("calendar_setters");
}

#[test]
fn weeks() {
    let data = data();
    let days: Vec<php_date::DateTimeImmutable> = data["week_days"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            php_date::DateTimeImmutable::new(
                &format!("{} 12:00:00", d.as_str().unwrap()),
                Some(&php_date::DateTimeZone::new("UTC").unwrap()),
            )
            .unwrap()
        })
        .collect();
    let mut t = Tally::default();
    for row in data["weeks"].as_array().unwrap() {
        let first = i32::try_from(row["first"].as_i64().unwrap()).unwrap();
        let min = i32::try_from(row["minimal"].as_i64().unwrap()).unwrap();
        let mut c =
            IntlCalendar::create_instance(Some("UTC"), Some("en_US@calendar=gregorian")).unwrap();
        c.set_first_day_of_week(first).unwrap();
        c.set_minimal_days_in_first_week(min).unwrap();
        let f = IntlDateFormatter::new_with_calendar(
            Some("fr_FR"),
            IntlDateFormatter::NONE,
            IntlDateFormatter::NONE,
            Some("UTC"),
            c,
            Some("Y-ww W e c w YYYY"),
        )
        .unwrap();
        for (day, want) in days.iter().zip(row["out"].as_array().unwrap()) {
            t.check(
                &format!("first {first} min {min} {}", day.format("Y-m-d")),
                want,
                f.format_datetime(day).map(Json::String),
            );
        }
    }
    t.done("weeks");
}

#[test]
fn formatters() {
    let data = data();
    let instant = php_date::DateTimeImmutable::new(
        "2020-02-20 13:37:00",
        Some(&php_date::DateTimeZone::new("UTC").unwrap()),
    )
    .unwrap();
    let described = |d: &IntlDateFormatter| -> Result<Json, Error> {
        let o = d.get_calendar_object();
        Ok(json!({
            "calendar": d.get_calendar().map_or(Json::Bool(false), |c| json!(c)),
            "object": [o.get_type(), o.get_locale(php2rust_intl_format::VALID_LOCALE)?, o.get_first_day_of_week(), o.get_minimal_days_in_first_week(), o.get_time_zone_id()],
            "locale": d.get_locale(),
            "pattern": d.get_pattern(),
            "zone": d.get_time_zone_id(),
            "out": d.format_datetime(&instant)?,
        }))
    };
    let mut t = Tally::default();
    for row in data["formatters"].as_array().unwrap() {
        let want = &row["result"];
        if let Some(calendar) = row.get("set_calendar") {
            let got = (|| {
                let mut d = IntlDateFormatter::new(
                    Some("en_US"),
                    IntlDateFormatter::NONE,
                    IntlDateFormatter::NONE,
                    Some("Europe/Paris"),
                    Some(IntlDateFormatter::GREGORIAN),
                    Some("yyyy-MM-dd HH:mm Y-ww"),
                )?;
                let arg = match calendar {
                    Json::String(l) => Calendar::Object(IntlCalendar::create_instance(
                        Some("Asia/Tokyo"),
                        Some(l),
                    )?),
                    n => Calendar::Type(i32::try_from(n.as_i64().unwrap()).unwrap()),
                };
                let set = d.set_calendar(arg)?;
                let mut out = described(&d)?;
                out["set"] = Json::Bool(set);
                Ok(out)
            })();
            t.check(&format!("setCalendar({calendar})"), want, got);
            continue;
        }
        let locale = row["calendar"].as_str().unwrap();
        let zone = row["zone"].as_str();
        let types = &row["types"];
        let pattern = row["pattern"].as_str();
        let got = (|| {
            let c = IntlCalendar::create_instance(Some("America/New_York"), Some(locale))?;
            let d = IntlDateFormatter::new_with_calendar(
                Some("en_GB"),
                i32::try_from(types[0].as_i64().unwrap()).unwrap(),
                i32::try_from(types[1].as_i64().unwrap()).unwrap(),
                zone,
                c,
                pattern,
            )?;
            described(&d)
        })()
        .or_else(|e| thrown(&e));
        t.check(&format!("{locale} {zone:?} {types} {pattern:?}"), want, got);
    }
    t.done("formatters");
}

#[test]
fn gregorian_keyword() {
    const TYPES: [i32; 5] = [
        IntlDateFormatter::NONE,
        IntlDateFormatter::FULL,
        IntlDateFormatter::LONG,
        IntlDateFormatter::MEDIUM,
        IntlDateFormatter::SHORT,
    ];
    let data = data();
    let mut t = Tally::default();
    for row in data["gregorian_keyword"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let differs: Vec<&Json> = row["differs"].as_array().unwrap().iter().collect();
        for dt in TYPES {
            for tt in TYPES {
                let want = differs
                    .iter()
                    .find(|d| d[0] == json!(dt) && d[1] == json!(tt))
                    .map(|d| d[2].clone());
                let got = (|| {
                    let keyword = IntlDateFormatter::new(
                        Some(&format!("{locale}@calendar=gregorian")),
                        dt,
                        tt,
                        Some("UTC"),
                        Some(IntlDateFormatter::GREGORIAN),
                        None,
                    )?;
                    let plain = IntlDateFormatter::new(
                        Some(locale),
                        dt,
                        tt,
                        Some("UTC"),
                        Some(IntlDateFormatter::GREGORIAN),
                        None,
                    )?;
                    let p = keyword.get_pattern();
                    Ok(if p == plain.get_pattern() {
                        Json::Null
                    } else {
                        json!(p)
                    })
                })();
                t.check(
                    &format!("{locale}@calendar=gregorian {dt} {tt}"),
                    &want.unwrap_or(Json::Null),
                    got,
                );
            }
        }
    }
    t.done("gregorian_keyword");
}

/// What `~` in a prefix set as text formats to, in each locale ICU ships:
/// its approximately sign (ICU does not quote it).
#[test]
fn approximately() {
    let data = data();
    let mut checked = 0;
    for row in data["approximately"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let mut f = NumberFormatter::new(Some(locale), NumberFormatter::DECIMAL).unwrap();
        assert!(f.set_text_attribute(NumberFormatter::POSITIVE_PREFIX, "a~"));
        let got = f
            .format(Number::Int(1), NumberFormatter::TYPE_DEFAULT)
            .unwrap();
        assert_eq!(row["literal"].as_str(), got.as_deref(), "{locale}");
        checked += 1;
    }
    assert_eq!(906, checked);
}
