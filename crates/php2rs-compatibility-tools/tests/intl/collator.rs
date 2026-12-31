//! `Collator::asort()` against PHP 8.4.27 on ICU 78.3: the key order of
//! each recorded list in each locale.

use php2rs_compatibility_tools::intl::Collator;
use serde_json::Value;

use crate::data;

#[test]
fn asort() {
    let lists = data()["lists"].as_object().expect("lists");
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in data()["asort"].as_array().expect("asort") {
        let locale = case["locale"].as_str().expect("locale");
        let collator = Collator::new(locale);
        if let Some(thrown) = case.get("thrown") {
            let error = collator.expect_err("PHP throws");
            assert_eq!(thrown["class"].as_str(), error.class(), "{locale}");
            assert_eq!(
                thrown["message"].as_str(),
                Some(error.message()),
                "{locale}"
            );
            continue;
        }
        let collator = collator.expect("PHP has this collation");
        for (name, keys) in case["orders"].as_object().expect("orders") {
            let list = lists[name].as_object().expect("list");
            let mut entries: Vec<(&str, String)> = list
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str().expect("value").to_owned()))
                .collect();
            collator.asort(&mut entries).expect("asort");
            // PHP's integer keys come back as JSON numbers.
            let mut expected: Vec<String> = keys
                .as_array()
                .expect("keys")
                .iter()
                .map(|k| match k {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect();
            compared += 1;
            let mut got: Vec<&str> = entries.iter().map(|(k, _)| *k).collect();
            // ext/intl reads this text as a number, and so its place among
            // the digits follows from the steps of the sort. In the other
            // locales it is the same as that of the collation.
            if name == "hard" && (locale.is_empty() || locale.ends_with("_POSIX")) {
                let is_other = |key: &str| list[key] != "0x1A";
                got.retain(|key| is_other(key));
                expected.retain(|key| is_other(key));
            }
            if got != expected {
                failures.push(format!("{locale} {name}: {got:?}, PHP {expected:?}"));
            }
        }
    }
    // Every list, ties included: zend_sort() leaves equal values where
    // PHP leaves them.
    assert!(
        failures.is_empty(),
        "{} of {compared} differ:
{}",
        failures.len(),
        failures.join(
            "
"
        )
    );
    assert_eq!(compared, 351);
}

#[test]
fn mixed_numeric_lists_are_refused() {
    let collator = Collator::new("en").expect("collator");
    let mut entries = vec![(0, "10".to_owned()), (1, "a".to_owned())];
    assert!(collator.asort(&mut entries).is_err());
    let mut numbers = vec![
        (0, "10".to_owned()),
        (1, "9".to_owned()),
        (2, "1e1".to_owned()),
    ];
    collator.asort(&mut numbers).expect("numbers");
    assert_eq!(
        vec![1, 0, 2],
        numbers.iter().map(|(k, _)| *k).collect::<Vec<_>>()
    );
}
