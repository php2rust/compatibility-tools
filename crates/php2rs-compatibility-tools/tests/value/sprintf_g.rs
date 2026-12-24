//! `sprintf()`'s `%g` and `%G` (`numeric::format_g`), recorded from PHP
//! 8.4.27 (`data/sprintf_g.json`, `oracle/recorders/php_value_sprintf_g.php`).
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use php2rs_compatibility_tools::value::numeric::format_g;

/// The recorder's `var_export()` text of a value, as a float.
fn value(text: &str) -> f64 {
    match text {
        "INF" => f64::INFINITY,
        "-INF" => f64::NEG_INFINITY,
        "NAN" => f64::NAN,
        other => other.parse().unwrap(),
    }
}

#[test]
fn format_g_matches_sprintf() {
    let cases: Vec<(String, Option<usize>, String, String)> =
        serde_json::from_str(include_str!("data/sprintf_g.json")).unwrap();
    let mut failures = Vec::new();
    for (text, precision, lower, upper) in &cases {
        let v = value(text);
        let got = (
            format_g(v, *precision, false),
            format_g(v, *precision, true),
        );
        if got != (lower.clone(), upper.clone()) {
            failures.push(format!(
                "{text} {precision:?}: {got:?}, PHP {lower:?} {upper:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(cases.len(), 456);
}
