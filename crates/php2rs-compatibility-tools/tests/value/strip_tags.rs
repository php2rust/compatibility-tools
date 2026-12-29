//! `strip_tags()` against the answers of PHP 8.4.27
//! (`oracle/recorders/php_value_strip_tags.php`). `STRIP_TAGS_JSON` names
//! another recording, for more random texts.
//!
//! Upstream: none

#![allow(clippy::unwrap_used, reason = "a panic is a test failure")]

use std::{env, fs};

use php2rs_compatibility_tools::value::base64;
use php2rs_compatibility_tools::value::strip_tags::strip_tags;

#[test]
fn strip_tags_matches_php() {
    let recorded = env::var("STRIP_TAGS_JSON").map_or_else(
        |_| include_str!("data/strip_tags.json").to_owned(),
        |path| fs::read_to_string(path).unwrap(),
    );
    let cases: Vec<[String; 3]> = serde_json::from_str(&recorded).unwrap();
    let decode = |text: &str| base64::decode_strict(text.as_bytes()).unwrap();
    let differ: Vec<String> = cases
        .iter()
        .filter_map(|[string, allowed, expected]| {
            let (string, allowed) = (decode(string), decode(allowed));
            let actual = strip_tags(&string, &allowed);
            (actual != decode(expected)).then(|| {
                format!(
                    "{} allowed {}: PHP {}, Rust {}",
                    string.escape_ascii(),
                    allowed.escape_ascii(),
                    decode(expected).escape_ascii(),
                    actual.escape_ascii()
                )
            })
        })
        .collect();
    assert!(
        differ.is_empty(),
        "{} of {} differ:\n{}",
        differ.len(),
        cases.len(),
        differ[..differ.len().min(40)].join("\n")
    );
}
