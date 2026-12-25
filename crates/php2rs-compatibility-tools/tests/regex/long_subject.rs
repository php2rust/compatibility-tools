//! Searches through long subjects against PHP 8.4.27's results recorded by
//! `oracle/recorders/php_regex_long_subject.php`
//! (`scripts/record.sh regex-long-subject`): the backtracking limit counts
//! for one start position at a time.
//!
//! Upstream: league/commonmark tests/pathological/test.php (its email
//! autolinks are cases here).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rs_compatibility_tools::regex::{Pcre, ini_set, preg_last_error};
use serde_json::{Value as Json, json};

#[test]
fn finds_matches_in_long_subjects_like_php() {
    let document: Json = serde_json::from_str(include_str!("data/long_subject.json")).unwrap();
    let cases = document["cases"].as_array().unwrap();
    assert_eq!(26, cases.len());

    for case in cases {
        let text = |i: usize| case[i].as_str().unwrap();
        let times = usize::try_from(case[3].as_u64().unwrap()).unwrap();
        let subject = format!("{}{}{}", text(1), text(2).repeat(times), text(4));
        ini_set("pcre.jit", text(5)).unwrap();

        let matches = Pcre::new(text(0).as_bytes())
            .unwrap()
            .captures_all(subject.as_bytes());

        let actual = matches.map_or(json!(false), |all| {
            all.iter().map(|groups| json!(groups[0].unwrap())).collect()
        });
        assert_eq!(case[6], actual, "{}", text(0));
        assert_eq!(case[7], json!(preg_last_error()), "{}", text(0));
    }
}
