//! `NumberFormatter::setPattern()`, `getPattern()` and the `SCIENTIFIC`
//! style against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_number_patterns.php` (`scripts/record.sh
//! intl-format-number-patterns`). A case this port refuses
//! (`Error::Unsupported`) is counted, not compared.
//! `NUMBER_PATTERNS_JSON` names another recording (random patterns).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{env, fs};

use php2rs_compatibility_tools::intl_format::{
    Error, MessageError, MessageFormatter, Number, NumberFormatter,
};
use php2rs_compatibility_tools::value::{PhpArray, Value};
use rstest::{fixture, rstest};
use serde_json::{Value as Json, json};

#[fixture]
#[once]
fn data() -> Json {
    let text = env::var_os("NUMBER_PATTERNS_JSON").map_or_else(
        || include_str!("data/number_patterns.json").to_owned(),
        |path| fs::read_to_string(path).unwrap(),
    );
    serde_json::from_str(&text).unwrap()
}

/// The cases that are equal, refused and different.
#[derive(Default)]
struct Tally {
    equal: usize,
    refused: Vec<String>,
    different: Vec<String>,
}

impl Tally {
    fn check(&mut self, case: &Json, got: Result<Json, Error>) {
        match got {
            Err(Error::Unsupported(why)) => self.refused.push(format!("{case}: {why}")),
            Ok(got) if same(case, &got) => self.equal += 1,
            other => self.different.push(difference(case, &other)),
        }
    }

    fn done(&self, max_refused: usize) {
        let (refused, different) = (self.refused.len(), self.different.len());
        let summary = format!(
            "{} equal, {refused} refused, {different} different",
            self.equal
        );
        eprintln!("{summary}");
        if env::var_os("REFUSED").is_some() {
            eprintln!("{}", self.refused.join("\n"));
        }
        let shown: Vec<_> = self
            .different
            .iter()
            .take(20)
            .map(|d| format!("{d}\n"))
            .collect();
        let shown = shown.concat();
        assert!(shown.is_empty(), "{summary}\n{shown}");
        assert!(
            refused <= max_refused || env::var_os("NUMBER_PATTERNS_JSON").is_some(),
            "{summary}"
        );
    }
}

/// JSON values, an int equal to the float of its value.
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => a.as_f64() == b.as_f64(),
        (Json::Array(a), Json::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        _ => a == b,
    }
}

/// The case, and each of its parts that is different.
fn difference(case: &Json, got: &Result<Json, Error>) -> String {
    let Ok(got) = got else {
        return format!("{case}: {got:?}");
    };
    let longest = [case, got].map(|parts| parts.as_array().map_or(0, Vec::len));
    let parts: Vec<_> = (0..longest[0].max(longest[1]))
        .map(|index| (&case[index], &got[index]))
        .filter(|(php, port)| !same(php, port))
        .map(|(php, port)| format!("\n  php  {php}\n  port {port}"))
        .collect();
    format!("{} {} {}{}", case[0], case[1], case[2], parts.concat())
}

fn number(value: &Json) -> Number {
    match value {
        Json::String(s) => Number::Float(match s.as_str() {
            "INF" => f64::INFINITY,
            "-INF" => f64::NEG_INFINITY,
            _ => f64::NAN,
        }),
        value => value
            .as_i64()
            .map_or_else(|| Number::Float(value.as_f64().unwrap()), Number::Int),
    }
}

fn numbers(data: &Json) -> Vec<Number> {
    data["numbers"]
        .as_array()
        .unwrap()
        .iter()
        .map(number)
        .collect()
}

fn text(value: &Json) -> &str {
    value.as_str().unwrap()
}

fn int(value: &Json) -> i32 {
    value.as_i64().unwrap().try_into().unwrap()
}

fn formats(f: &NumberFormatter, numbers: &[Number]) -> Result<Json, Error> {
    numbers
        .iter()
        .map(|&n| Ok(json!(f.format(n, NumberFormatter::TYPE_DEFAULT)?)))
        .collect()
}

fn attributes(f: &NumberFormatter) -> Json {
    (0..=19)
        .map(|attribute| match f.get_attribute(attribute) {
            None => json!(false),
            Some(Number::Int(i)) => json!(i),
            Some(Number::Float(x)) => json!(x),
        })
        .collect()
}

#[rstest]
fn set_pattern(data: &Json) {
    let numbers = numbers(data);
    let mut tally = Tally::default();
    for case in data["patterns"].as_array().unwrap() {
        let run = || {
            let mut f = NumberFormatter::new(case[0].as_str(), NumberFormatter::DECIMAL)?;
            if !f.set_pattern(text(&case[1]))? {
                let (code, message) = (f.get_error_code(), f.get_error_message());
                return Ok(json!([case[0], case[1], code, message]));
            }
            Ok(json!([
                case[0],
                case[1],
                f.pattern(),
                attributes(&f),
                formats(&f, &numbers)?,
                f.format_currency(1234.5678, "EUR")?
            ]))
        };
        tally.check(case, run());
    }
    tally.done(40);
}

#[rstest]
fn setters_in_any_order(data: &Json) {
    let numbers = numbers(data);
    let mut tally = Tally::default();
    for case in data["steps"].as_array().unwrap() {
        let run = || {
            let mut f = NumberFormatter::new(case[0].as_str(), int(&case[1]))?;
            let mut steps = Vec::new();
            for step in case[2].as_array().unwrap() {
                let mut step = step.as_array().unwrap().clone();
                step.pop();
                let is_set = match text(&step[0]) {
                    "pattern" => f.set_pattern(text(&step[1]))?,
                    "text" => f.set_text_attribute(int(&step[1]), text(&step[2])),
                    "symbol" => f.set_symbol(int(&step[1]), text(&step[2]))?,
                    _ => f.set_attribute(int(&step[1]), number(&step[2]))?,
                };
                step.push(json!(is_set));
                steps.push(step);
            }
            Ok(json!([
                case[0],
                case[1],
                steps,
                f.pattern(),
                attributes(&f),
                formats(&f, &numbers)?
            ]))
        };
        tally.check(case, run());
    }
    tally.done(40);
}

#[rstest]
fn scientific_in_every_locale(data: &Json) {
    let mut tally = Tally::default();
    for case in data["scientific"].as_array().unwrap() {
        let run = || {
            let f = NumberFormatter::new(case[0].as_str(), NumberFormatter::SCIENTIFIC)?;
            let format = |n| f.format(n, NumberFormatter::TYPE_DEFAULT);
            Ok(json!([
                case[0],
                f.pattern(),
                format(Number::Float(-1234.5))?,
                format(Number::Float(0.00012))?,
                format(Number::Int(0))?
            ]))
        };
        tally.check(case, run());
    }
    tally.done(0);
}

#[rstest]
fn a_formatter_made_with_a_pattern(data: &Json) {
    let mut tally = Tally::default();
    for case in data["constructor"].as_array().unwrap() {
        let got = match NumberFormatter::from_pattern(Some("de"), text(&case[0])) {
            Err(Error::IntlException(message)) => Ok(json!([case[0], message])),
            Err(error) => Err(error),
            Ok(f) => f
                .format(Number::Float(1234.5678), NumberFormatter::TYPE_DEFAULT)
                .map(|number| json!([case[0], f.pattern(), number])),
        };
        tally.check(case, got);
    }
    tally.done(0);
}

#[rstest]
fn a_message_with_a_number_pattern(data: &Json) {
    for case in data["messages"].as_array().unwrap() {
        let pattern = format!("{{0,number,{}}}", text(&case[0]));
        let got = match MessageFormatter::new(Some("de"), &pattern) {
            Err(MessageError::Intl { code, message }) => json!([case[0], code, message]),
            Err(error) => panic!("{pattern}: {error}"),
            Ok(f) => {
                let arguments = PhpArray::list([Value::Float(1234.5678)]);
                json!([case[0], f.format(&arguments).unwrap()])
            }
        };
        assert_eq!(&got, case);
    }
}
