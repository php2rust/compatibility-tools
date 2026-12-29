//! `NumberFormatter::parse()` against PHP 8.4.27 on ICU 78.3, recorded by
//! `oracle/recorders/intl_format_parse.php` (`scripts/record.sh
//! intl-format-parse`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::env;

use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use php2rs_compatibility_tools::intl_format::{Error, Number, NumberFormatter};
use serde_json::Value as Json;

fn decimal_digit(c: char) -> bool {
    CodePointMapData::<GeneralCategory>::new().get(c) == GeneralCategory::DecimalNumber
}

fn data() -> Json {
    serde_json::from_str(include_str!("data/parse.json")).unwrap()
}

/// The formatter of a recorded setting.
fn formatter(locale: &str, setting: &str) -> NumberFormatter {
    let mut f = NumberFormatter::new(Some(locale), NumberFormatter::DECIMAL).unwrap();
    let attributes: &[(i32, i64)] = match setting {
        "grouping" => &[(NumberFormatter::GROUPING_USED, 1)],
        "no_grouping" => &[(NumberFormatter::GROUPING_USED, 0)],
        "fraction_2" => &[
            (NumberFormatter::GROUPING_USED, 1),
            (NumberFormatter::FRACTION_DIGITS, 2),
        ],
        "no_grouping_fraction_0" => &[
            (NumberFormatter::GROUPING_USED, 0),
            (NumberFormatter::FRACTION_DIGITS, 0),
        ],
        "lenient" => &[(NumberFormatter::LENIENT_PARSE, 1)],
        "parse_int_only" => &[(NumberFormatter::PARSE_INT_ONLY, 1)],
        other => panic!("setting {other}"),
    };
    for &(a, v) in attributes {
        f.set_attribute(a, Number::Int(v)).unwrap();
    }
    f
}

fn type_of(name: &str) -> i32 {
    match name {
        "double" => NumberFormatter::TYPE_DOUBLE,
        "int64" => NumberFormatter::TYPE_INT64,
        "int32" => NumberFormatter::TYPE_INT32,
        "default" => NumberFormatter::TYPE_DEFAULT,
        other => panic!("type {other}"),
    }
}

/// Whether a recorded result is the port's.
fn same(want: &Json, got: Option<Number>) -> bool {
    match (want, got) {
        (Json::Bool(false), None) => true,
        (Json::Number(w), Some(Number::Int(g))) => w.as_i64() == Some(g),
        (Json::Array(f), Some(Number::Float(g))) => {
            let repr = f[1].as_str().unwrap();
            match repr {
                "NAN" => g.is_nan(),
                "INF" => g == f64::INFINITY,
                "-INF" => g == f64::NEG_INFINITY,
                r => r.parse::<f64>().unwrap().to_bits() == g.to_bits(),
            }
        }
        _ => false,
    }
}

/// One `parse()` call against its answer: a description of the
/// difference, if any.
fn compare(
    f: &NumberFormatter,
    text: &str,
    ty: i32,
    start: i64,
    answer: &[Json],
) -> Option<String> {
    let mut offset = start;
    let got = f.parse(text, ty, Some(&mut offset));
    match (&answer[0], got) {
        (Json::String(t), Err(Error::ValueError(m))) if t == "throw" && answer[2] == m => None,
        (_, Err(e)) => Some(format!("{e}")),
        (want, Ok(got)) => {
            let ok = same(want, got)
                && answer[1].as_i64() == Some(offset)
                && answer[2].as_i64() == Some(i64::from(f.get_error_code()))
                && answer[3].as_str() == Some(&*f.get_error_message());
            (!ok).then(|| {
                format!(
                    "php {want} {} {} {} port {got:?} {offset} {} {}",
                    answer[1],
                    answer[2],
                    answer[3],
                    f.get_error_code(),
                    f.get_error_message()
                )
            })
        }
    }
}

fn report(name: &str, ok: usize, failures: &[String]) {
    eprintln!("{name}: {ok} match, {} differ", failures.len());
    let show = env::var("SHOW")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(40);
    for f in failures.iter().take(show) {
        eprintln!("  {f}");
    }
    assert!(failures.is_empty(), "{name}");
}

#[test]
fn numbers() {
    let data = data();
    let (mut ok, mut failures) = (0, Vec::new());
    for row in data["numbers"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let texts = row["texts"].as_array().unwrap();
        for (setting, by_type) in row["answers"].as_object().unwrap() {
            let f = formatter(locale, setting);
            for (ty, answers) in by_type.as_object().unwrap() {
                for (text, answer) in texts.iter().zip(answers.as_array().unwrap()) {
                    let text = text.as_str().unwrap();
                    match compare(&f, text, type_of(ty), 0, answer.as_array().unwrap()) {
                        None => ok += 1,
                        Some(diff) => {
                            failures.push(format!("{locale} {setting} {ty} {text:?}: {diff}"));
                        }
                    }
                }
            }
        }
    }
    report("parse numbers", ok, &failures);
}

#[test]
fn starts() {
    let data = data();
    let (mut ok, mut failures) = (0, Vec::new());
    for row in data["starts"].as_array().unwrap() {
        let row = row.as_array().unwrap();
        let (locale, text, start) = (
            row[0].as_str().unwrap(),
            row[1].as_str().unwrap(),
            row[2].as_i64().unwrap(),
        );
        let f = NumberFormatter::new(Some(locale), NumberFormatter::DECIMAL).unwrap();
        match compare(&f, text, NumberFormatter::TYPE_DOUBLE, start, &row[3..]) {
            None => ok += 1,
            Some(diff) => failures.push(format!("{locale} {text:?} from {start}: {diff}")),
        }
    }
    report("parse starts", ok, &failures);
}

/// The code points taken as separators and signs: each set recorded is
/// what `parse()` takes.
#[test]
fn sets() {
    let data = data();
    let (mut ok, mut failures) = (0, Vec::new());
    for row in data["sets"].as_array().unwrap() {
        let locale = row["locale"].as_str().unwrap();
        let lenient = row["mode"] == "lenient";
        let mut formatter = NumberFormatter::new(Some(locale), NumberFormatter::DECIMAL).unwrap();
        formatter
            .set_attribute(
                NumberFormatter::LENIENT_PARSE,
                Number::Int(i64::from(lenient)),
            )
            .unwrap();
        let parse = |text: &str| {
            let mut offset = 0;
            let r = formatter
                .parse(text, NumberFormatter::TYPE_DOUBLE, Some(&mut offset))
                .unwrap();
            (r, offset)
        };
        let is = |r: Option<Number>, v: f64| matches!(r, Some(Number::Float(g)) if g.to_bits() == v.to_bits());
        for (name, cps) in row["sets"].as_object().unwrap() {
            let want: Vec<u32> = cps
                .as_array()
                .unwrap()
                .iter()
                .map(|c| u32::try_from(c.as_u64().unwrap()).unwrap())
                .collect();
            let mut got = Vec::new();
            for cp in 0x20..=0xffff_u32 {
                let Some(ch) = char::from_u32(cp) else {
                    continue;
                };
                let width = i64::try_from(ch.len_utf8()).unwrap();
                let member = match name.as_str() {
                    "grouping" => {
                        let (found, end) = parse(&format!("1{ch}234"));
                        is(found, 1234.0) && end == 4 + width
                    }
                    "decimal" => {
                        let (found, end) = parse(&format!("1{ch}5"));
                        is(found, 1.5) && end == 2 + width
                    }
                    "minus" => {
                        let (found, end) = parse(&format!("{ch}1"));
                        is(found, -1.0) && end == 1 + width
                    }
                    "once" => {
                        let (found, end) = parse(&format!("{ch}1"));
                        is(found, 1.0) && end == 1 + width
                    }
                    "repeated" => {
                        let (found, end) = parse(&format!("{ch}{ch}1"));
                        is(found, 1.0) && end == 1 + 2 * width
                    }
                    other => panic!("set {other}"),
                };
                // The recorder leaves out the decimal digits.
                if member && !decimal_digit(ch) {
                    got.push(cp);
                }
            }
            let missing: Vec<String> = want
                .iter()
                .filter(|c| !got.contains(c))
                .map(|c| format!("{c:04X}"))
                .collect();
            let extra: Vec<String> = got
                .iter()
                .filter(|c| !want.contains(c))
                .map(|c| format!("{c:04X}"))
                .collect();
            if missing.is_empty() && extra.is_empty() {
                ok += 1;
            } else {
                failures.push(format!(
                    "{locale} {} {name}: missing {missing:?}, extra {extra:?}",
                    row["mode"]
                ));
            }
        }
    }
    report("parse sets", ok, &failures);
}

#[test]
fn errors() {
    let data = data();
    let (mut ok, mut failures) = (0, Vec::new());
    for row in data["errors"].as_array().unwrap() {
        let row = row.as_array().unwrap();
        let f = NumberFormatter::new(Some("en"), NumberFormatter::DECIMAL).unwrap();
        let good = match row[0].as_str().unwrap() {
            "no_position" => {
                let got = f
                    .parse(row[1].as_str().unwrap(), NumberFormatter::TYPE_DOUBLE, None)
                    .unwrap();
                same(&row[2], got)
                    && row[3].as_i64() == Some(i64::from(f.get_error_code()))
                    && row[4].as_str() == Some(&*f.get_error_message())
            }
            "type" => {
                let ty = i32::try_from(row[1].as_i64().unwrap()).unwrap();
                matches!(f.parse("1", ty, None), Err(Error::ValueError(m)) if row[3] == m)
            }
            "reset" => {
                f.parse("x", NumberFormatter::TYPE_DOUBLE, None).unwrap();
                f.parse("1", NumberFormatter::TYPE_DOUBLE, None).unwrap();
                row[1].as_i64() == Some(i64::from(f.get_error_code()))
                    && row[2].as_str() == Some(&*f.get_error_message())
            }
            "style" => {
                let style = i32::try_from(row[1].as_i64().unwrap()).unwrap();
                let g = NumberFormatter::new(Some("en"), style).unwrap();
                matches!(
                    g.parse(row[2].as_str().unwrap(), NumberFormatter::TYPE_DOUBLE, None),
                    Err(Error::Unsupported(_))
                )
            }
            other => panic!("error case {other}"),
        };
        if good {
            ok += 1;
        } else {
            failures.push(format!("{row:?}"));
        }
    }
    report("parse errors", ok, &failures);
}
