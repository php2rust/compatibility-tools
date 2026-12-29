//! Every filter of `filter_var()` against the answers of PHP 8.4.27
//! (`oracle/recorders/filter_var_more.php`). `FILTER_JSON` names another
//! recording, for more random texts.
//!
//! Upstream: none

#![cfg(feature = "regex")]
#![allow(clippy::unwrap_used, reason = "a panic is a test failure")]

use std::{env, fs};

use php2rs_compatibility_tools::value::filter::{FilterError, filter_var};
use php2rs_compatibility_tools::value::{error_handler, vectors};
use serde_json::Value as Json;

#[test]
fn every_filter_matches_php() {
    let recorded = env::var("FILTER_JSON").map_or_else(
        |_| include_str!("data/filter_more.json").to_owned(),
        |path| fs::read_to_string(path).unwrap(),
    );
    let cases: Vec<Json> = serde_json::from_str(&recorded).unwrap();
    let mut differ = Vec::new();
    for case in &cases {
        let value = vectors::decode(&case[0]).unwrap();
        let filter = case[1].as_i64().unwrap();
        let options = vectors::decode(&case[2]).unwrap();
        let (answer, warnings) = error_handler::collect(|| filter_var(&value, filter, &options));
        let expected = if case[3][0] == "value" {
            format!("{:?}", vectors::decode(&case[3][1]).unwrap())
        } else {
            let [class, message] = [1, 2].map(|index| case[3][index].as_str().unwrap());
            format!("{class}: {message}")
        };
        let actual = match answer {
            Ok(value) => format!("{value:?}"),
            Err(FilterError::Thrown(thrown)) => thrown.to_string(),
            Err(error @ FilterError::Unsupported(_)) => error.to_string(),
        };
        let warnings: Vec<String> = warnings
            .iter()
            .map(|warning| warning.message.to_string_lossy().into_owned())
            .collect();
        if actual != expected || Json::from(warnings.clone()) != case[4] {
            differ.push(format!(
                "{value:?} {filter} {options:?}: PHP {expected} {}, Rust {actual} {warnings:?}",
                case[4]
            ));
        }
    }
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        cases.len(),
        differ[..differ.len().min(40)].join("\n")
    );
}
