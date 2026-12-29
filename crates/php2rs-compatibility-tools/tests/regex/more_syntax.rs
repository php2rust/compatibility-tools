//! More of PCRE2's syntax, and the messages of `preg_match()`, against PHP
//! 8.4.27's results recorded by `oracle/recorders/php_regex_more_syntax.php`
//! (`scripts/record.sh regex-more-syntax`): every group of every match, from
//! the start of the subject and from offset 1.
//!
//! Without the feature `regex-pcre2`, the patterns that are not translated
//! are refused; the others must still agree.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{env, fs};

use php2rs_compatibility_tools::regex::{Pcre, PcreError, preg_last_error};
use serde_json::{Value as Json, json};

fn from_hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// The matches from an offset, as the recorder writes them.
fn matches(pattern: &Pcre, subject: &[u8], offset: usize) -> Json {
    let sets = if offset == 0 {
        pattern.captures_all(subject)
    } else {
        pattern
            .captures_from(subject, offset)
            .map(|groups| groups.into_iter().collect())
    };
    let sets: Vec<Vec<i64>> = sets
        .unwrap_or_default()
        .iter()
        .map(|groups| {
            groups
                .iter()
                .flat_map(|group| {
                    group.map_or([-1, -1], |range| {
                        <[usize; 2]>::from(range).map(|n| i64::try_from(n).unwrap())
                    })
                })
                .collect()
        })
        .collect();
    json!([sets, preg_last_error()])
}

#[test]
fn more_syntax_as_php() {
    let any_failure = env::var("MORE_SYNTAX_JSON").is_ok();
    let text = env::var("MORE_SYNTAX_JSON").map_or_else(
        |_| include_str!("data/more_syntax.json").to_owned(),
        |path| fs::read_to_string(path).unwrap(),
    );
    let document: Json = serde_json::from_str(&text).unwrap();
    let native = cfg!(feature = "regex-pcre2");
    let (mut failures, mut refused) = (Vec::new(), 0);
    let cases = document["cases"].as_array().unwrap();
    for case in cases {
        let pattern = from_hex(case[0].as_str().unwrap());
        let subject = case[1].as_str().unwrap().as_bytes();
        let shown = format!("{} {:?}", String::from_utf8_lossy(&pattern), case[1]);
        let compiled = match Pcre::new(&pattern) {
            Ok(compiled) => compiled,
            Err(PcreError::Compile(message)) => {
                // PCRE2 finds the place of the error; the translator does not.
                let same = if native {
                    case[2] == json!(message)
                } else {
                    case[2].is_string()
                };
                if !same {
                    failures.push(format!("{shown}: {message}, PHP {}", case[2]));
                }
                continue;
            }
            Err(PcreError::Unsupported(message)) => {
                refused += 1;
                if native {
                    failures.push(format!("{shown}: refused, {message}"));
                }
                continue;
            }
        };
        if case[2].is_string() {
            failures.push(format!("{shown}: compiles, PHP {}", case[2]));
            continue;
        }
        // How a recursion without an end fails depends on the version of PCRE2.
        let failed = |result: &Json| result[1] != 0;
        let is_loop = |a: &Json, b: &Json| any_failure && failed(a) && failed(b);
        let shown = format!(
            "{}{shown}",
            if compiled.translated().starts_with("(*L") {
                "native "
            } else {
                ""
            }
        );
        let actual = matches(&compiled, subject, 0);
        if actual != case[2] && !is_loop(&actual, &case[2]) {
            failures.push(format!("{shown}: {actual}, PHP {}", case[2]));
        }
        if case[3].is_null() {
            continue;
        }
        // Of the matches from offset 1, the first is compared.
        let mut expected = case[3].clone();
        if let Some(sets) = expected[0].as_array_mut() {
            sets.truncate(1);
        }
        let actual = matches(&compiled, subject, 1);
        if actual != expected && !(any_failure && failed(&expected)) {
            failures.push(format!("{shown} from 1: {actual}, PHP {expected}"));
        }
    }
    println!("{} cases, {refused} refused", cases.len());
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(60)].join("\n")
    );
}
