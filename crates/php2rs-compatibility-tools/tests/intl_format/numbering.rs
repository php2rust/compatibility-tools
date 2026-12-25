//! `NumberFormatter` with the locale keyword `numbers`
//! (`ar@numbers=arab`), against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_numbering.php` (`scripts/record.sh
//! intl-format-numbering`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use md5::{Digest as _, Md5};
use php2rs_compatibility_tools::intl_format::{Error, Number, NumberFormatter};
use serde_json::Value as Json;

fn data() -> Json {
    serde_json::from_str(include_str!("data/numbering.json")).unwrap()
}

fn number(json: &Json) -> f64 {
    match json.as_str() {
        Some("NAN") => f64::NAN,
        Some("INF") => f64::INFINITY,
        Some("-INF") => f64::NEG_INFINITY,
        _ => json.as_f64().unwrap(),
    }
}

/// The recorded numbers in the three styles.
fn texts(locale: &str, numbers: &[Json]) -> Vec<String> {
    let mut texts = Vec::new();
    for style in [
        NumberFormatter::DECIMAL,
        NumberFormatter::PERCENT,
        NumberFormatter::CURRENCY,
    ] {
        let f = NumberFormatter::new(Some(locale), style).unwrap();
        for json in numbers {
            texts.push(if style == NumberFormatter::CURRENCY {
                f.format_currency(number(json), "EUR").unwrap().unwrap()
            } else {
                let number = json
                    .as_i64()
                    .map_or_else(|| Number::Float(number(json)), Number::Int);
                f.format(number, NumberFormatter::TYPE_DEFAULT)
                    .unwrap()
                    .unwrap()
            });
        }
    }
    texts
}

#[test]
fn corpus() {
    let data = data();
    let numbers = data["numbers"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in data["corpus"].as_array().unwrap() {
        let locale = format!(
            "{}@numbers={}",
            case["locale"].as_str().unwrap(),
            case["system"].as_str().unwrap()
        );
        let got = texts(&locale, numbers);
        let want: Vec<_> = case["out"]
            .as_array()
            .unwrap()
            .iter()
            .map(|text| text.as_str().unwrap())
            .collect();
        if got != want {
            failures.push(format!("{locale}: php {want:?} port {got:?}"));
        }
    }
    assert_eq!(failures.first(), None, "{} differ", failures.len());
}

/// Every locale ICU ships with every numbering system with digits.
#[test]
fn every_locale() {
    let data = data();
    let numbers = data["numbers"].as_array().unwrap();
    let mut failures = Vec::new();
    for (locale, sum) in data["sums"].as_object().unwrap() {
        let mut hash = Md5::new();
        for system in data["systems"].as_object().unwrap().keys() {
            for text in texts(&format!("{locale}@numbers={system}"), numbers) {
                hash.update(text);
                hash.update("\n");
            }
        }
        let got = hash.finalize().iter().fold(String::new(), |mut hex, byte| {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
            hex
        });
        if sum.as_str() != Some(got.as_str()) {
            failures.push(locale.clone());
        }
    }
    assert_eq!(failures, Vec::<String>::new());
}

#[test]
fn parse() {
    let data = data();
    let (mut equal, mut refused, mut failures) = (0, 0, Vec::new());
    for case in data["corpus"].as_array().unwrap() {
        let system = case["system"].as_str().unwrap();
        let locale = format!("{}@numbers={system}", case["locale"].as_str().unwrap());
        let f = NumberFormatter::new(Some(&locale), NumberFormatter::DECIMAL).unwrap();
        for (text, want) in case["out"]
            .as_array()
            .unwrap()
            .iter()
            .zip(case["parse"].as_array().unwrap())
        {
            let text = text.as_str().unwrap();
            let mut offset = 0;
            match f.parse(text, NumberFormatter::TYPE_DOUBLE, Some(&mut offset)) {
                Err(Error::Unsupported(_)) => {
                    assert_eq!(system, "hanidec");
                    refused += 1;
                }
                Err(error) => failures.push(format!("{locale} {text}: {error:?}")),
                Ok(got) => {
                    let got = match got {
                        Some(Number::Int(int)) => Json::from(int),
                        Some(Number::Float(float)) if float.is_nan() => Json::from("NAN"),
                        Some(Number::Float(float)) if float.is_infinite() => {
                            Json::from(if float > 0.0 { "INF" } else { "-INF" })
                        }
                        Some(Number::Float(float)) => Json::from(float),
                        None => Json::from(false),
                    };
                    if got == *want {
                        equal += 1;
                    } else {
                        failures.push(format!("{locale} {text}: php {want} port {got}"));
                    }
                }
            }
        }
    }
    assert_eq!(failures.first(), None, "{} differ", failures.len());
    assert_eq!((equal, refused), (4235, 55));
}

/// A name ICU does not know fails; the systems without ten digits are not
/// ported.
#[test]
fn other_names() {
    for case in data()["refused"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let locale = format!("en@numbers={name}");
        match NumberFormatter::new(Some(&locale), NumberFormatter::DECIMAL) {
            Err(Error::IntlException(message)) => {
                assert_eq!(case["throws"].as_str(), Some(message.as_str()), "{name}");
            }
            Err(Error::Unsupported(_)) => assert!(case["throws"].is_null(), "{name}"),
            other => panic!("{name}: {other:?}"),
        }
    }
}
