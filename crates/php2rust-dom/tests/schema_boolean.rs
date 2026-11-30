//! XML Schema boolean vectors recorded from PHP 8.4.27 and libxml.
//! Upstream: none
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "recorded test vectors"
)]
use php2rust_dom::{LoadOptions, Schema, load_xml};
use serde_json::{Value, json};

#[test]
fn boolean_values_match_php() {
    let data: Value = serde_json::from_str(include_str!("data/schema_boolean.json")).unwrap();
    for case in data["cases"].as_array().unwrap() {
        let parsed = Schema::parse(case["schema"].as_str().unwrap().as_bytes(), &mut |_| None);
        if case["schema"].as_str().unwrap().contains("xs:enumeration") {
            assert!(!case["valid"].as_bool().unwrap());
            assert_eq!(case["errors"][0][0], 3013);
            assert!(matches!(parsed, Err(php2rust_dom::SchemaError::Refused(_))));
            continue;
        }
        let schema = parsed.unwrap();
        let xml = case["xml"].as_str().unwrap();
        let document = load_xml(
            xml.as_bytes(),
            LoadOptions {
                validate_on_parse: true,
            },
        )
        .unwrap()
        .document
        .unwrap();
        let result = schema.validate(&document, None).unwrap();
        let errors: Vec<Value> = result
            .errors
            .iter()
            .map(|error| json!([error.code, error.message.trim()]))
            .collect();
        assert_eq!(result.valid, case["valid"], "{xml}");
        assert_eq!(errors, case["errors"].as_array().unwrap().clone(), "{xml}");
    }
}
