//! Quantifiers after a lookaround and POSIX classes and
//! properties under `/u`, against
//! PHP 8.4.27's results recorded by
//! `oracle/recorders/php_regex_groups_and_classes.php`
//! (`scripts/record.sh regex-groups-and-classes`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;

use php2rs_compatibility_tools::regex::{Pcre, PcreError};
use serde_json::{Value as Json, json};

fn document() -> Json {
    serde_json::from_str(include_str!("data/groups_and_classes.json")).unwrap()
}

#[test]
fn repeats_lookarounds_and_reads_posix_classes_like_php() {
    let document = document();
    let cases = document["cases"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let pattern = case[0].as_str().unwrap();
        let subject = case[1].as_str().unwrap();
        let actual = match Pcre::new(pattern.as_bytes()) {
            Err(PcreError::Compile(_)) => json!(false),
            Err(e) => json!(e.to_string()),
            Ok(regex) => {
                let mut groups = regex
                    .captures_from(subject.as_bytes(), 0)
                    .unwrap()
                    .unwrap_or_default();
                // preg_match() leaves out the groups after the last one
                while groups.last() == Some(&None) {
                    groups.pop();
                }
                json!(groups)
            }
        };
        if actual != case[2] {
            failures.push(format!("{case}: {actual}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {}:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

/// The scripts that the recorder uses.
const SCRIPTS: [&str; 11] = [
    "Greek",
    "atin",
    "Han",
    "Cyrillic",
    "Arabic",
    "Hebrew",
    "Hiragana",
    "Katakana",
    "Thai",
    "Devanagari",
    "Italic",
];

/// The code points of recorded ranges (a number, or the first and the last).
fn code_points(ranges: &Json) -> HashSet<char> {
    let code = |v: &Json| u32::try_from(v.as_u64().unwrap()).unwrap();
    ranges
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|range| match range.as_array() {
            Some(r) => code(&r[0])..=code(&r[1]),
            None => code(range)..=code(range),
        })
        .filter_map(char::from_u32)
        .collect()
}

#[test]
fn sets_have_the_code_points_of_php() {
    let document = document();
    let classes = document["classes"].as_object().unwrap();
    // PCRE's Unicode version is older: it does not know these, and one mark
    // had another category.
    let mut unassigned = code_points(&classes["unassigned"]["u"]);
    unassigned.insert('\u{1171E}');
    // Newer versions of Unicode give these characters more scripts.
    let shared = Pcre::new(br"/[\p{sc:Common}\p{sc:Inherited}]/u").unwrap();
    let shared = |c: char| shared.is_match(c.to_string().as_bytes()).unwrap();
    let all: String = ('\0'..=char::MAX)
        .filter(|c| !unassigned.contains(c))
        .collect();
    let mut failures = Vec::new();
    for (set, ranges) in classes.iter().filter(|(set, _)| *set != "unassigned") {
        for modifiers in ["u", "ui"] {
            let ranges = if ranges[modifiers] == "same" {
                &ranges["u"]
            } else {
                &ranges[modifiers]
            };
            let mut expected = code_points(ranges);
            expected.retain(|c| !unassigned.contains(c));
            let regex = Pcre::new(format!("/(?:{set})+/{modifiers}").as_bytes()).unwrap();
            let actual: HashSet<char> = regex
                .captures_all(all.as_bytes())
                .unwrap()
                .iter()
                .flat_map(|groups| {
                    let (start, end) = groups[0].unwrap();
                    all[start..end].chars()
                })
                .collect();
            let mut wrong: Vec<_> = actual.symmetric_difference(&expected).collect();
            if SCRIPTS.iter().any(|script| set.contains(script)) {
                wrong.retain(|c| !shared(**c));
            }
            wrong.sort_unstable();
            if !wrong.is_empty() {
                wrong.truncate(20);
                failures.push(format!("/{set}/{modifiers}: {wrong:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_script_has_the_characters_that_it_shares() {
    // As PHP 8.4.27: Script_Extensions, but only the script with `sc`.
    for (pattern, matches) in [
        (r"/\p{Hiragana}/u", true),
        (r"/\p{Katakana}/u", true),
        (concat!(r"/\p", "{sc:Hiragana}/u"), false),
        (r"/\p{Latin}/u", false),
    ] {
        let regex = Pcre::new(pattern.as_bytes()).unwrap();
        assert_eq!(regex.is_match("ー".as_bytes()), Ok(matches), "{pattern}");
    }
}
