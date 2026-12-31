//! `preg_replace()` with references and with a limit, against PHP 8.5.14's
//! results recorded by `oracle/recorders/php_regex_replace.php`
//! (`scripts/record.sh regex-replace`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rs_compatibility_tools::regex::Pcre;
use serde_json::Value as Json;

#[test]
fn replaces_like_php() {
    let document: Json = serde_json::from_str(include_str!("data/replace.json")).unwrap();
    let cases = document["cases"].as_array().unwrap();
    assert_eq!(96, cases.len());
    for case in cases {
        let text = |index: usize| case[index].as_str().unwrap().as_bytes();
        let pcre = Pcre::new(text(0)).unwrap();
        let limit = usize::try_from(case[3].as_i64().unwrap()).ok();

        let (result, count) = pcre.replace_limited(text(2), text(1), limit).unwrap();

        assert_eq!(text(4), result, "{case}");
        assert_eq!(count as u64, case[5].as_u64().unwrap(), "{case}");
        if limit.is_none() {
            assert_eq!(pcre.replace(text(2), text(1)).unwrap(), result, "{case}");
        }
    }
}
