//! XML Schema token vectors recorded by PHP 8.4.27 and libxml.
//! Upstream: none
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "recorded test vectors"
)]

use php2rust_dom::{LoadOptions, Schema, load_xml};
use serde_json::{Value, json};

#[test]
fn token_enumeration_matches_php() {
    let data: Value = serde_json::from_str(include_str!("data/schema_token.json")).unwrap();
    for case in data["cases"].as_array().unwrap() {
        let schema_text = case["schema"]
            .as_str()
            .unwrap_or_else(|| data["schema"].as_str().unwrap());
        let schema = Schema::parse(schema_text.as_bytes(), &mut |_| None).unwrap();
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
