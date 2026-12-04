//! `Collator::asort()` against PHP 8.4.27 on ICU 78.3: the key order of
//! each recorded list in each locale.

use std::cmp::Ordering;

use php2rust_intl::{Collator, CollatorError};
use serde_json::Value;

use crate::data;

#[test]
fn asort() {
    let lists = data()["lists"].as_object().expect("lists");
    let mut failures = Vec::new();
    let (mut compared, mut exact) = (0, 0);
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
        let Ok(collator) = collator else {
            // Refused, not PHP: the POSIX collation.
            assert!(locale.ends_with("_POSIX") || locale.is_empty(), "{locale}");
            assert_eq!(collator.err(), Some(CollatorError::PosixUnsupported));
            continue;
        };
        for (name, keys) in case["orders"].as_object().expect("orders") {
            let list = lists[name].as_object().expect("list");
            let mut entries: Vec<(&str, String)> = list
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str().expect("value").to_owned()))
                .collect();
            collator.asort(&mut entries).expect("asort");
            // PHP's integer keys come back as JSON numbers.
            let expected: Vec<String> = keys
                .as_array()
                .expect("keys")
                .iter()
                .map(|k| match k {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect();
            compared += 1;
            let got: Vec<&str> = entries.iter().map(|(k, _)| *k).collect();
            if got == expected {
                exact += 1;
                continue;
            }
            // PHP's sort is not stable: only values the collator calls
            // equal may come in another order.
            for (at, ((_, ours), theirs)) in entries.iter().zip(&expected).enumerate() {
                let theirs = list[theirs.as_str()].as_str().expect("value");
                if collator.compare_regular(ours, theirs) != Ordering::Equal {
                    failures.push(format!("{locale} {name} at {at}: {ours:?}, PHP {theirs:?}"));
                    break;
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {compared} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    // Lists whose equal values PHP happened to leave in another order.
    assert_eq!(compared - exact, 83, "lists with ties ordered differently");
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
