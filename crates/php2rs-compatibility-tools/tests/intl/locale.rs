//! `Locale::getDefault()`/`setDefault()`, `locale_parse()` and
//! `locale_compose()` against PHP 8.4.27 on ICU 78.3.

use std::env;

use php2rs_compatibility_tools::intl::{Locale, Subtag, locale_compose, locale_parse};
use serde_json::Value;

use crate::data;

fn parsed(value: &Value) -> Option<Vec<(String, String)>> {
    match value {
        Value::Null => None,
        Value::Array(a) if a.is_empty() => Some(Vec::new()),
        Value::Object(o) => Some(
            o.iter()
                .map(|(k, v)| (k.clone(), v.as_str().expect("subtag").to_owned()))
                .collect(),
        ),
        other => panic!("unexpected parse answer {other}"),
    }
}

fn subtag(value: &Value) -> Subtag {
    match value {
        Value::String(s) => Subtag::String(s.clone()),
        Value::Array(a) => Subtag::List(
            a.iter()
                .map(|v| v.as_str().unwrap_or_default().to_owned())
                .collect(),
        ),
        _ => Subtag::Other,
    }
}

fn composed(value: &Value) -> Result<Option<String>, String> {
    match value {
        Value::String(s) => Ok(Some(s.clone())),
        Value::Bool(false) => Ok(None),
        Value::Object(o) => Err(o["message"].as_str().expect("message").to_owned()),
        other => panic!("unexpected compose answer {other}"),
    }
}

fn compose(subtags: &serde_json::Map<String, Value>) -> Result<Option<String>, String> {
    let subtags: Vec<(&str, Subtag)> = subtags
        .iter()
        .map(|(k, v)| (k.as_str(), subtag(v)))
        .collect();
    locale_compose(&subtags).map_err(|e| e.to_string())
}

#[test]
fn environment_default() {
    for case in data()["default"].as_array().expect("default") {
        let env = case["env"].as_object().expect("env");
        let got = Locale::environment_default(|name| {
            env.get(name).and_then(Value::as_str).map(str::to_owned)
        });
        assert_eq!(case["default"].as_str(), Some(got.as_str()), "{env:?}");
    }
}

/// One test: `setDefault()` is process-wide and `locale_parse("")` reads it.
#[test]
fn parse_compose_and_set_default() {
    Locale::set_default("en_US_POSIX");
    let mut failures = Vec::new();
    for case in data()["parse"].as_array().expect("parse") {
        let locale = case["locale"].as_str().expect("locale");
        let expected = parsed(&case["parse"]);
        let got = locale_parse(locale);
        if got != expected {
            failures.push(format!("parse {locale:?}: {got:?}, PHP {expected:?}"));
        }
        if let Value::Object(subtags) = &case["parse"] {
            let expected = composed(&case["compose"]);
            let got = compose(subtags);
            if got != expected {
                failures.push(format!("compose of {locale:?}: {got:?}, PHP {expected:?}"));
            }
        }
    }
    for case in data()["compose"].as_array().expect("compose") {
        let subtags = case["subtags"].as_object().expect("subtags");
        let expected = composed(&case["result"]);
        let got = compose(subtags);
        if got != expected {
            failures.push(format!("compose {subtags:?}: {got:?}, PHP {expected:?}"));
        }
    }
    for case in data()["set_default"].as_array().expect("set_default") {
        let locale = case["locale"].as_str().expect("locale");
        assert_eq!(case["result"].as_bool(), Some(Locale::set_default(locale)));
        if locale.is_empty() {
            // ICU's default from the environment: the oracle has none.
            assert_eq!(
                Locale::get_default(),
                Locale::environment_default(|name| env::var(name).ok())
            );
        } else {
            assert_eq!(
                case["default"].as_str(),
                Some(Locale::get_default().as_str()),
                "{locale}"
            );
        }
    }
    Locale::set_default("en_US_POSIX");
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn three_letter_codes() {
    for (code, language) in data()["languages3"].as_object().expect("languages3") {
        let parsed = locale_parse(code).expect("parse");
        let got = parsed
            .iter()
            .find(|(k, _)| k == "language")
            .map_or("", |(_, v)| v.as_str());
        assert_eq!(language.as_str(), Some(got), "{code}");
    }
    for (code, region) in data()["regions3"].as_object().expect("regions3") {
        let parsed = locale_parse(&format!("en_{code}")).expect("parse");
        let got = parsed
            .iter()
            .find(|(k, _)| k == "region")
            .map_or("", |(_, v)| v.as_str());
        assert_eq!(region.as_str(), Some(got), "{code}");
    }
}
