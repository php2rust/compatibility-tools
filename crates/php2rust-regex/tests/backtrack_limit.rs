//! `pcre.backtrack_limit`, `pcre.jit` and `preg_last_error()` against PHP
//! 8.4.27's results recorded by
//! `oracle/recorders/php_regex_backtrack_limit.php`
//! (`scripts/record.sh regex-backtrack-limit`).
//!
//! Upstream: guzzlehttp/psr7 tests/HeaderTest.php
//! (testParseReportsPcreFailures) and league/commonmark
//! tests/unit/Extension/DisallowedRawHtml/DisallowedRawHtmlRendererTest.php
//! (testRegexErrorIsNotTreatedAsNoMatch): their inputs are cases here.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rust_regex::{
    DEFAULT_BACKTRACK_LIMIT, PREG_BACKTRACK_LIMIT_ERROR, Pcre, ini_get, ini_set, preg_last_error,
    preg_last_error_msg,
};
use serde_json::{Value as Json, json};

fn document() -> Json {
    serde_json::from_str(include_str!("data/backtrack_limit.json")).unwrap()
}

/// What the PHP function returns, as JSON.
fn run(function: &str, pattern: &Pcre, subject: &str) -> Json {
    let bytes = subject.as_bytes();
    let text = |out: Vec<u8>| json!(String::from_utf8(out).unwrap());
    match function {
        "preg_match" => pattern.is_match(bytes).map_or(json!(false), |m| json!(i32::from(m))),
        "preg_match_all" => pattern
            .captures_all(bytes)
            .map_or(json!(false), |all| json!(all.len())),
        "preg_replace" => pattern
            .replace(bytes, b"&lt;$1")
            .map_or(Json::Null, text),
        "preg_replace_callback" => pattern
            .replace_callback(bytes, |groups| {
                [b"[", groups[0].unwrap_or_default(), b"]"].concat()
            })
            .map_or(Json::Null, text),
        _ => panic!("{function}"),
    }
}

#[test]
fn fails_like_php_under_a_backtrack_limit() {
    let document = document();
    let cases = document["cases"].as_array().unwrap();
    assert_eq!(58, cases.len());
    for case in cases {
        let [function, pattern, subject, jit, limit, result, error, msg] = case
            .as_array()
            .unwrap()
            .as_slice()
        else {
            panic!("{case}");
        };
        let compiled = Pcre::new(pattern.as_str().unwrap().as_bytes()).unwrap();
        ini_set("pcre.jit", jit.as_str().unwrap()).unwrap();
        ini_set("pcre.backtrack_limit", limit.as_str().unwrap()).unwrap();
        let actual = run(function.as_str().unwrap(), &compiled, subject.as_str().unwrap());
        let actual_error = preg_last_error();
        let actual_msg = preg_last_error_msg();
        ini_set("pcre.jit", "1").unwrap();
        ini_set("pcre.backtrack_limit", "1000000").unwrap();
        let label = format!("{function} {pattern} {subject:?} jit={jit} limit={limit}");
        assert_eq!(&actual, result, "{label}");
        assert_eq!(json!(actual_error), *error, "{label}");
        assert_eq!(actual_msg, msg.as_str().unwrap(), "{label}");
    }
}

#[test]
fn ini_settings_like_php() {
    let document = document();
    let s = &document["settings"];
    assert_eq!(ini_get("pcre.backtrack_limit").unwrap(), s["default_limit"]);
    assert_eq!(
        DEFAULT_BACKTRACK_LIMIT.to_string(),
        s["default_limit"].as_str().unwrap()
    );
    assert_eq!(ini_get("pcre.jit").unwrap(), s["default_jit"]);
    assert_eq!(ini_set("pcre.backtrack_limit", "0").unwrap(), s["set_returns"]);
    assert_eq!(ini_get("pcre.backtrack_limit").unwrap(), s["after_set"]);
    let a = Pcre::new(b"/a/").unwrap();
    assert!(a.is_match(b"a").is_err());
    assert_eq!(json!(false), s["fails"]);
    assert_eq!(json!(preg_last_error()), s["error"]);
    assert_eq!(
        ini_set("pcre.backtrack_limit", "1000000").unwrap(),
        s["restore_returns"]
    );
    assert_eq!(json!(preg_last_error()), s["error_kept"]);
    assert_eq!(json!(i32::from(a.is_match(b"a").unwrap())), s["matches"]);
    assert_eq!(json!(preg_last_error()), s["error_cleared"]);
    assert_eq!(preg_last_error_msg(), s["error_msg_cleared"]);
    assert_eq!(json!(PREG_BACKTRACK_LIMIT_ERROR), s["constant"]);
}

#[test]
fn match_error_reports_its_code() {
    ini_set("pcre.backtrack_limit", "0").unwrap();
    let error = Pcre::new(b"/a/").unwrap().is_match(b"a").unwrap_err();
    ini_set("pcre.backtrack_limit", "1000000").unwrap();
    assert_eq!(PREG_BACKTRACK_LIMIT_ERROR, error.code());
    assert_eq!("Backtrack limit exhausted", error.to_string());
}
