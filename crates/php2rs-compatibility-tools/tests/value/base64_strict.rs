//! `base64_decode($text, true)` against PHP 8.4.27's results recorded by
//! `oracle/recorders/php_value_base64_strict.php`
//! (`scripts/record.sh value-base64-strict`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;

use php2rs_compatibility_tools::value::base64;
use serde_json::Value as Json;

#[test]
fn strict_decoding_matches_php() {
    let document: Json = serde_json::from_str(include_str!("data/base64_strict.json")).unwrap();
    let cases = document["cases"].as_array().unwrap();
    assert_eq!(47, cases.len());
    for case in cases {
        let input = base64::decode_strict(case[0].as_str().unwrap().as_bytes()).unwrap();
        let actual = base64::decode_strict(&input).map(|bytes| {
            bytes.iter().fold(String::new(), |mut out, b| {
                let _ = write!(out, "{b:02x}");
                out
            })
        });
        assert_eq!(
            actual.as_deref(),
            case[1].as_str(),
            "{:?}",
            String::from_utf8_lossy(&input)
        );
    }
}
