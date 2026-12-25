//! `preg_match_all()` and `preg_replace()` against PHP 8.4.27's results
//! recorded by `oracle/recorders/php_regex_match_all.php`
//! (`scripts/record.sh regex-match-all`): the retry after an empty match,
//! `\K`, and the verbs that choose the newline,
//! and `\Q` in a character class.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rs_compatibility_tools::regex::Pcre;
use serde_json::Value as Json;

fn cases() -> Vec<Json> {
    let document: Json = serde_json::from_str(include_str!("data/match_all.json")).unwrap();
    let cases = document["cases"].as_array().unwrap().clone();
    assert_eq!(566, cases.len());
    cases
}

#[test]
fn finds_every_match_like_php() {
    for case in cases() {
        let pattern = case[0].as_str().unwrap();
        let subject = case[1].as_str().unwrap();
        let expected: Vec<(String, usize)> = case[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m[0].as_str().unwrap().to_owned(),
                    usize::try_from(m[1].as_u64().unwrap()).unwrap(),
                )
            })
            .collect();
        let actual: Vec<(String, usize)> = Pcre::new(pattern.as_bytes())
            .unwrap()
            .captures_all(subject.as_bytes())
            .unwrap()
            .into_iter()
            .filter_map(|g| g[0])
            .map(|(s, e)| (subject[s..e].to_owned(), s))
            .collect();
        assert_eq!(actual, expected, "{pattern} {subject:?}");
    }
}

#[test]
fn replaces_every_match_like_php() {
    for case in cases() {
        let pattern = case[0].as_str().unwrap();
        let subject = case[1].as_str().unwrap();
        let expected = case[3].as_str().unwrap();
        let actual = Pcre::new(pattern.as_bytes())
            .unwrap()
            .replace(subject.as_bytes(), b"[$0]")
            .unwrap();
        assert_eq!(
            String::from_utf8(actual).unwrap(),
            expected,
            "{pattern} {subject:?}"
        );
    }
}
