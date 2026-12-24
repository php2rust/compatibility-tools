//! `preg_match($pattern, $subject, $m, PREG_OFFSET_CAPTURE, $offset)`
//! against PHP 8.4.27's results recorded by
//! `oracle/recorders/php_regex_offset.php` (`scripts/record.sh regex-offset`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rs_compatibility_tools::regex::Pcre;
use serde_json::Value as Json;

#[test]
fn matches_at_an_offset_like_php() {
    let document: Json = serde_json::from_str(include_str!("data/offset.json")).unwrap();
    let cases = document["cases"].as_array().unwrap();
    assert_eq!(30, cases.len());
    for case in cases {
        let pattern = case[0].as_str().unwrap();
        let subject = case[1].as_str().unwrap();
        let offset = usize::try_from(case[2].as_u64().unwrap()).unwrap();
        let expected = case[3].as_array().map(|m| {
            (
                m[0].as_str().unwrap().to_owned(),
                usize::try_from(m[1].as_u64().unwrap()).unwrap(),
            )
        });
        let groups = Pcre::new(pattern.as_bytes())
            .unwrap()
            .captures_from(subject.as_bytes(), offset)
            .unwrap();
        let actual = groups
            .and_then(|g| g[0])
            .map(|(s, e)| (subject[s..e].to_owned(), s));
        assert_eq!(actual, expected, "{pattern} {subject:?} at {offset}");
    }
}
