//! The rules for a lowered `pcre.backtrack_limit` on patterns they were
//! not derived from, against PHP 8.4.27's results recorded by
//! `oracle/recorders/php_regex_backtrack_limit_held_out.php`
//! (`scripts/record.sh regex-backtrack-limit-held-out`). Every search has a
//! match; the port either fails as PHP does or refuses.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use php2rust_regex::{PREG_BACKTRACK_LIMIT_ERROR, Pcre, ini_set};
use serde_json::Value as Json;

/// How many searches the port answers, how many it refuses, and the
/// answered ones PHP answers otherwise.
#[derive(Debug, Default, PartialEq, Eq)]
struct Outcome {
    answered: usize,
    refused: usize,
    wrong: Vec<String>,
}

/// Runs each case with `pcre.jit` and `pcre.backtrack_limit` set, and
/// compares it with the case's `column`: 1, or a negative
/// `preg_last_error()`.
fn outcome(jit: &str, limit: &str, column: usize) -> Outcome {
    let document: Json =
        serde_json::from_str(include_str!("data/backtrack_limit_held_out.json")).unwrap();
    ini_set("pcre.jit", jit).unwrap();
    ini_set("pcre.backtrack_limit", limit).unwrap();
    let mut outcome = Outcome::default();
    let mut answered_by_source = BTreeMap::new();
    for case in document["cases"].as_array().unwrap() {
        let pattern = case[1].as_str().unwrap();
        let subject = case[2].as_str().unwrap();
        // A pattern this crate does not translate has no answer either
        let compiled = match Pcre::new(pattern.as_bytes()) {
            Ok(compiled) => compiled,
            Err(e) => {
                println!("jit={jit} limit={limit} {pattern}: {e}");
                outcome.refused += 1;
                continue;
            }
        };
        let code = compiled.is_match(subject.as_bytes()).unwrap_err().code();
        if code != PREG_BACKTRACK_LIMIT_ERROR {
            if jit == "0" {
                println!("jit=0 limit={limit} {pattern} {subject:?}: no match here");
            }
            outcome.refused += 1;
            continue;
        }
        outcome.answered += 1;
        *answered_by_source
            .entry(case[0].as_str().unwrap())
            .or_insert(0) += 1;
        if case[column].as_i64().unwrap() != -code {
            outcome.wrong.push(format!("{pattern} {subject:?}"));
        }
    }
    println!("jit={jit} limit={limit} answered {answered_by_source:?}");
    outcome
}

/// The outcome with no wrong answer.
const fn right(answered: usize, refused: usize) -> Outcome {
    Outcome {
        answered,
        refused,
        wrong: Vec::new(),
    }
}

#[test]
fn zero_limit_with_the_jit() {
    assert_eq!(right(902, 997), outcome("1", "0", 3));
}

#[test]
fn zero_limit_without_the_jit() {
    assert_eq!(right(1879, 20), outcome("0", "0", 4));
}

#[test]
fn limit_of_one_without_the_jit() {
    assert_eq!(right(1879, 20), outcome("0", "1", 5));
}
