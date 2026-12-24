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

use php2rs_compatibility_tools::regex::{
    PREG_BACKTRACK_LIMIT_ERROR, PREG_INTERNAL_ERROR, Pcre, ini_get, ini_set, preg_last_error,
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
        "preg_match" => pattern
            .is_match(bytes)
            .map_or(json!(false), |m| json!(i32::from(m))),
        "preg_match_all" => pattern
            .captures_all(bytes)
            .map_or(json!(false), |all| json!(all.len())),
        "preg_replace" => pattern.replace(bytes, b"&lt;$1").map_or(Json::Null, text),
        "preg_replace_callback" => pattern
            .replace_callback(bytes, |groups| {
                [b"[", groups[0].unwrap_or_default(), b"]"].concat()
            })
            .map_or(Json::Null, text),
        _ => panic!("{function}"),
    }
}

/// PHP exhausts the default limit on this pattern, with and without the
/// JIT; fancy-regex finds that nothing matches without backtracking.
const SOLVED_HERE: &str = "/(?:x+x+)+(?=y)/";

/// Where PHP's outcome is known the port has it; everywhere else it
/// refuses. Only [`SOLVED_HERE`] gets another answer than PHP.
#[test]
fn fails_like_php_or_refuses_under_a_backtrack_limit() {
    let document = document();
    let cases = document["cases"].as_array().unwrap();
    assert_eq!(300, cases.len());
    let mut refused = Vec::new();
    let mut exhausted = 0;
    for case in cases {
        let [function, pattern, subject, jit, limit, result, error, msg] =
            case.as_array().unwrap().as_slice()
        else {
            panic!("{case}");
        };
        let function = function.as_str().unwrap();
        let pattern = pattern.as_str().unwrap();
        let subject = subject.as_str().unwrap();
        ini_set("pcre.jit", jit.as_str().unwrap()).unwrap();
        ini_set("pcre.backtrack_limit", limit.as_str().unwrap()).unwrap();
        let compiled = Pcre::new(pattern.as_bytes()).unwrap();
        let actual = run(function, &compiled, subject);
        let code = preg_last_error();
        let label = format!("{function} {pattern} {subject:?} jit={jit} limit={limit}");
        if code == PREG_INTERNAL_ERROR {
            assert_ne!("1000000", limit.as_str().unwrap(), "{label}");
            refused.push(label);
            continue;
        }
        if pattern == SOLVED_HERE {
            assert_eq!((json!(0), &json!(false)), (actual, result), "{label}");
            continue;
        }
        assert_eq!(&actual, result, "{label}");
        assert_eq!(json!(code), *error, "{label}");
        assert_eq!(preg_last_error_msg(), msg.as_str().unwrap(), "{label}");
        exhausted += usize::from(code == PREG_BACKTRACK_LIMIT_ERROR);
    }
    let is_refused = |start: &str| refused.iter().any(|label| label.starts_with(start));
    // The two upstream tests' inputs are answered, at their limits
    assert!(!is_refused(
        r#"preg_match /^=*(<[^>]+>|[^=]+)=*(.*)$/Ds "rel=front" jit="1" limit="0""#
    ));
    assert!(!is_refused(
        r#"preg_replace /<(\/?(?:script|regex\-error\-test)(?:[\s\/>]|$))/i "<script>alert(1)</script>" jit="0" limit="1""#
    ));
    assert!(is_refused(r#"preg_match /a/ "a" jit="1" limit="0""#));
    assert!(is_refused(r#"preg_match /a/ "b" jit="0" limit="0""#));
    assert!(exhausted > 100, "{exhausted}");
}

#[test]
fn ini_settings_like_php() {
    let document = document();
    let s = &document["settings"];
    assert_eq!(ini_get("pcre.backtrack_limit").unwrap(), s["default_limit"]);
    assert_eq!(ini_get("pcre.jit").unwrap(), s["default_jit"]);
    assert_eq!(
        ini_set("pcre.backtrack_limit", "0").unwrap(),
        s["set_returns"]
    );
    assert_eq!(ini_get("pcre.backtrack_limit").unwrap(), s["after_set"]);
    let a = Pcre::new(b"/a+/").unwrap();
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
    assert_eq!(None, ini_set("pcre.backtrack_limit", "1K"));
    assert_eq!(None, ini_set("memory_limit", "1"));
}

/// A pattern keeps the `pcre.jit` it was compiled under: without the JIT
/// `/qa/` would exhaust the limit, with it PHP matches (refused here).
#[test]
fn jit_is_fixed_when_a_pattern_is_compiled() {
    assert_eq!(json!(1), document()["settings"]["jit_kept"]);
    let compiled = Pcre::new(b"/qa/").unwrap();
    ini_set("pcre.jit", "0").unwrap();
    ini_set("pcre.backtrack_limit", "0").unwrap();
    assert_eq!(
        PREG_INTERNAL_ERROR,
        compiled.is_match(b"qa").unwrap_err().code()
    );
}

/// A raised limit lets a search go on that the default one stops.
#[test]
fn a_raised_limit_reaches_compiled_patterns() {
    let pattern = Pcre::new(br"/^(?:(x+)x+)+\1[^x]/").unwrap();
    let subject = "x".repeat(20);
    assert_eq!(
        PREG_BACKTRACK_LIMIT_ERROR,
        pattern.is_match(subject.as_bytes()).unwrap_err().code()
    );
    ini_set("pcre.backtrack_limit", "100000000").unwrap();
    assert_eq!(Ok(false), pattern.is_match(subject.as_bytes()));
}

#[test]
fn match_error_reports_its_code() {
    ini_set("pcre.backtrack_limit", "0").unwrap();
    let error = Pcre::new(b"/a+/").unwrap().is_match(b"a").unwrap_err();
    ini_set("pcre.backtrack_limit", "1000000").unwrap();
    assert_eq!(PREG_BACKTRACK_LIMIT_ERROR, error.code());
    assert_eq!("Backtrack limit exhausted", error.to_string());
}
