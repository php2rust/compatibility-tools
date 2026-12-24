//! `NumberFormatter` against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_number.php` (`scripts/record.sh intl-format-number`). A
//! case this port refuses (`Error::Unsupported`) is counted, not compared.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::env;

use php2rs_compatibility_tools::intl;
use php2rs_compatibility_tools::intl_format::{Error, Number, NumberFormatter};
use serde_json::Value as Json;

#[derive(Default)]
struct Tally {
    ok: usize,
    refused: Vec<String>,
    failures: Vec<String>,
}

impl Tally {
    fn check(&mut self, ctx: &str, want: &Json, got: Result<Option<String>, Error>) {
        match (want, got) {
            (_, Err(Error::Unsupported(why))) => self.refused.push(format!("{ctx}\t{why}")),
            (Json::String(w), Ok(Some(g))) if *w == g => self.ok += 1,
            (Json::Bool(false), Ok(None)) => self.ok += 1,
            (w, g) => self.failures.push(format!("{ctx}: php {w} port {g:?}")),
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
                let reason = r.split_once('\t').map_or(r.as_str(), |(_, w)| {
                    w.trim_start_matches("Not supported by this port: ")
                });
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
    serde_json::from_str(include_str!("data/number.json")).unwrap()
}

/// A recorded number as PHP's `format()` takes it (numeric strings are
/// PHP's numbers, `INF` and `NAN` the floats).
fn number(value: &Json) -> Number {
    match value {
        Json::Number(n) => n
            .as_i64()
            .map_or_else(|| Number::Float(n.as_f64().unwrap()), Number::Int),
        Json::String(s) => match s.as_str() {
            "INF" => Number::Float(f64::INFINITY),
            "-INF" => Number::Float(f64::NEG_INFINITY),
            "NAN" => Number::Float(f64::NAN),
            s => s
                .parse::<i64>()
                .map_or_else(|_| Number::Float(s.parse().unwrap()), Number::Int),
        },
        other => panic!("not a number: {other}"),
    }
}

/// As `formatCurrency()` takes it: a float (`(float) "-0"` is -0.0).
fn float(value: &Json) -> f64 {
    if let Json::String(s) = value
        && let Ok(f) = s.parse::<f64>()
    {
        return f;
    }
    match number(value) {
        #[expect(clippy::cast_precision_loss, reason = "PHP's (float) cast")]
        Number::Int(i) => i as f64,
        Number::Float(f) => f,
    }
}

fn style(name: &str) -> i32 {
    match name {
        "decimal" => NumberFormatter::DECIMAL,
        "percent" => NumberFormatter::PERCENT,
        "currency" => NumberFormatter::CURRENCY,
        "scientific" => NumberFormatter::SCIENTIFIC,
        other => panic!("style {other}"),
    }
}

fn thrown(e: &Error) -> Json {
    match e {
        Error::IntlException(m) => serde_json::json!(["IntlException", m]),
        Error::ValueError(m) => serde_json::json!(["ValueError", m]),
        Error::Unsupported(m) => serde_json::json!(["Unsupported", m]),
    }
}

#[test]
fn locales() {
    let data = data();
    let mut t = Tally::default();
    for row in data["locales"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        for (i, name) in ["decimal", "percent", "currency", "scientific"]
            .iter()
            .enumerate()
        {
            let got = NumberFormatter::new(Some(locale), style(name))
                .and_then(|f| f.pattern().map(|p| Some(p.to_owned())));
            t.check(&format!("{locale} {name}"), &row["patterns"][i], got);
        }
        let f = NumberFormatter::new(Some(locale), NumberFormatter::CURRENCY);
        for (i, n) in [1.0, -1.0].into_iter().enumerate() {
            let got = f.clone().and_then(|f| f.format_currency(n, "XYZ"));
            t.check(&format!("{locale} spacing {n}"), &row["spacing"][i], got);
        }
    }
    t.done("locales");
}

#[test]
fn corpus() {
    let data = data();
    let numbers = data["numbers"].as_array().unwrap();
    let mut t = Tally::default();
    for row in data["corpus"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let name = row["style"].as_str().unwrap();
        let (f, code) = match name.split_once(':') {
            Some((_, code)) => (
                NumberFormatter::new(Some(locale), NumberFormatter::CURRENCY),
                Some(code),
            ),
            None => (NumberFormatter::new(Some(locale), style(name)), None),
        };
        for (n, want) in numbers.iter().zip(row["out"].as_array().unwrap()) {
            let got = f.clone().and_then(|f| match code {
                Some(code) => f.format_currency(float(n), code),
                None => f.format(number(n), NumberFormatter::TYPE_DEFAULT),
            });
            t.check(&format!("{locale} {name} {n}"), want, got);
        }
    }
    t.done("corpus");
}

fn attribute(name: &str) -> i32 {
    match name {
        "GROUPING_USED" => NumberFormatter::GROUPING_USED,
        "DECIMAL_ALWAYS_SHOWN" => NumberFormatter::DECIMAL_ALWAYS_SHOWN,
        "MAX_INTEGER_DIGITS" => NumberFormatter::MAX_INTEGER_DIGITS,
        "MIN_INTEGER_DIGITS" => NumberFormatter::MIN_INTEGER_DIGITS,
        "INTEGER_DIGITS" => NumberFormatter::INTEGER_DIGITS,
        "MAX_FRACTION_DIGITS" => NumberFormatter::MAX_FRACTION_DIGITS,
        "MIN_FRACTION_DIGITS" => NumberFormatter::MIN_FRACTION_DIGITS,
        "FRACTION_DIGITS" => NumberFormatter::FRACTION_DIGITS,
        "MULTIPLIER" => NumberFormatter::MULTIPLIER,
        "GROUPING_SIZE" => NumberFormatter::GROUPING_SIZE,
        "ROUNDING_MODE" => NumberFormatter::ROUNDING_MODE,
        "ROUNDING_INCREMENT" => NumberFormatter::ROUNDING_INCREMENT,
        "FORMAT_WIDTH" => NumberFormatter::FORMAT_WIDTH,
        "PADDING_POSITION" => NumberFormatter::PADDING_POSITION,
        "SECONDARY_GROUPING_SIZE" => NumberFormatter::SECONDARY_GROUPING_SIZE,
        "SIGNIFICANT_DIGITS_USED" => NumberFormatter::SIGNIFICANT_DIGITS_USED,
        "MIN_SIGNIFICANT_DIGITS" => NumberFormatter::MIN_SIGNIFICANT_DIGITS,
        "MAX_SIGNIFICANT_DIGITS" => NumberFormatter::MAX_SIGNIFICANT_DIGITS,
        "LENIENT_PARSE" => NumberFormatter::LENIENT_PARSE,
        other => panic!("attribute {other}"),
    }
}

#[test]
fn attributes() {
    const NUMBERS: [f64; 8] = [
        0.0,
        1.5,
        -2.5,
        12.345,
        0.123_45,
        1_234_567.891,
        -0.005,
        123.0,
    ];
    let data = data();
    let mut t = Tally::default();
    for row in data["attributes"].as_array().unwrap() {
        let Some(name) = row["attribute"].as_str() else {
            continue;
        };
        let locale = row["locale"].as_str().unwrap();
        let style_name = row["style"].as_str().unwrap();
        let value = number(&row["value"]);
        let ctx = format!("{locale} {style_name} {name}={}", row["value"]);
        let made = NumberFormatter::new(Some(locale), style(style_name)).and_then(|mut f| {
            let set = f.set_attribute(attribute(name), value)?;
            Ok((f, set))
        });
        match &made {
            Ok((_, set)) if Json::Bool(*set) == row["set"] => {}
            Ok((_, set)) => t
                .failures
                .push(format!("{ctx}: set php {} port {set}", row["set"])),
            Err(_) => {}
        }
        for (n, want) in NUMBERS.iter().zip(row["out"].as_array().unwrap()) {
            let n = if n.fract() == 0.0 {
                #[expect(clippy::cast_possible_truncation, reason = "whole numbers")]
                Number::Int(*n as i64)
            } else {
                Number::Float(*n)
            };
            let got = made.clone().and_then(|(f, _)| {
                if style_name == "currency" {
                    let Number::Float(x) = n else {
                        let Number::Int(i) = n else { unreachable!() };
                        #[expect(clippy::cast_precision_loss, reason = "small whole numbers")]
                        return f.format_currency(i as f64, "EUR");
                    };
                    f.format_currency(x, "EUR")
                } else {
                    f.format(n, NumberFormatter::TYPE_DEFAULT)
                }
            });
            t.check(&format!("{ctx} {n:?}"), want, got);
        }
    }
    t.done("attributes");
}

#[test]
fn types() {
    let data = data();
    let f = NumberFormatter::new(Some("en"), NumberFormatter::DECIMAL).unwrap();
    let mut t = Tally::default();
    for row in data["types"].as_array().unwrap() {
        let input = row["input"].as_str().unwrap();
        let n = match input {
            "true" => Number::Int(1),
            "NULL" => Number::Int(0),
            s => number(&Json::String(s.trim_matches('\'').to_owned())),
        };
        for (ty, want) in row["out"].as_array().unwrap().iter().enumerate() {
            let ty = i32::try_from(ty).unwrap();
            match (want, f.format(n, ty)) {
                (Json::Object(row), Err(error)) if row["throws"] == thrown(&error) => t.ok += 1,
                (_, got) => t.check(&format!("{input} type {ty}"), want, got),
            }
        }
    }
    t.done("types");
}

#[test]
fn errors() {
    let data = data();
    intl::Locale::set_default("en_US");
    let mut t = Tally::default();
    for row in data["errors"].as_array().unwrap() {
        let locale = row["args"][0].as_str().unwrap();
        let s = i32::try_from(row["args"][1].as_i64().unwrap()).unwrap();
        let ctx = format!("{locale} {s}");
        match NumberFormatter::new(Some(locale), s) {
            Err(Error::Unsupported(why)) => t.refused.push(format!("{ctx}\t{why}")),
            Err(e) if row["throws"] == thrown(&e) => t.ok += 1,
            Err(e) => t.failures.push(format!("{ctx}: php {row} port {e:?}")),
            Ok(f) => {
                t.check(
                    &format!("{ctx} pattern"),
                    &row["pattern"],
                    f.pattern().map(|p| Some(p.to_owned())),
                );
                t.check(
                    &format!("{ctx} locale"),
                    &row["locale"],
                    Ok(Some(f.locale().to_owned())),
                );
                let got = f.format(Number::Float(12.345), NumberFormatter::TYPE_DEFAULT);
                t.check(&format!("{ctx} format"), &row["out"], got);
            }
        }
    }
    t.done("errors");
}

#[test]
fn probes() {
    let data = data();
    let mut t = Tally::default();
    for row in data["probes"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let made = NumberFormatter::new(Some(locale), NumberFormatter::DECIMAL).and_then(|d| {
            Ok((
                d,
                NumberFormatter::new(Some(locale), NumberFormatter::CURRENCY)?,
            ))
        });
        match made {
            Err(Error::Unsupported(why)) => t.refused.push(format!("{locale}\t{why}")),
            Err(e) if row["throws"] == thrown(&e) => t.ok += 1,
            Err(e) => t.failures.push(format!("{locale}: php {row} port {e:?}")),
            Ok((d, c)) => {
                t.check(
                    &format!("{locale} resolved"),
                    &row["resolved"],
                    Ok(Some(d.locale().to_owned())),
                );
                let got = [
                    d.format(Number::Float(-1_234_567.891), NumberFormatter::TYPE_DEFAULT),
                    c.format_currency(-1234.5, "EUR"),
                    c.format_currency(1234.5, "USD"),
                ];
                for (i, got) in got.into_iter().enumerate() {
                    t.check(&format!("{locale} {i}"), &row["out"][i], got);
                }
            }
        }
    }
    t.done("probes");
}

#[test]
fn specific() {
    let data = data();
    let mut t = Tally::default();
    for row in data["specific"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let code = row["code"].as_str().unwrap();
        let got = NumberFormatter::new(Some(locale), NumberFormatter::CURRENCY)
            .and_then(|c| c.format_currency(-1_234_567.891, code));
        t.check(&format!("{locale} {code}"), &row["out"], got);
    }
    t.done("specific");
}

#[test]
fn codes() {
    let data = data();
    let c = NumberFormatter::new(Some("en_US"), NumberFormatter::CURRENCY).unwrap();
    let d = NumberFormatter::new(Some("en_US"), NumberFormatter::DECIMAL).unwrap();
    let mut t = Tally::default();
    for row in data["codes"].as_array().unwrap() {
        let code = row["code"].as_str().unwrap();
        t.check(
            &format!("{code} currency"),
            &row["out"][0],
            c.format_currency(-1234.5, code),
        );
        t.check(
            &format!("{code} decimal"),
            &row["out"][1],
            d.format_currency(-1234.5, code),
        );
    }
    t.done("codes");
}
