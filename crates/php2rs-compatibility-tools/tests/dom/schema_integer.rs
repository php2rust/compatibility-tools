//! `xs:integer` and `xs:int` vectors recorded from PHP 8.4.27 and libxml;
//! `xs:nonNegativeInteger` vectors from PHP 8.5.14.
//! Upstream: none
use php2rs_compatibility_tools::dom::{LoadOptions, Schema, load_xml};
use serde_json::{Value, json};

#[test]
fn integer_values_match_php() {
    assert_cases(include_str!("data/schema_integer.json"));
}

#[test]
fn int_values_match_php() {
    assert_cases(include_str!("data/schema_int.json"));
}

#[test]
fn non_negative_integer_values_match_php() {
    assert_cases(include_str!("data/schema_non_negative_integer.json"));
}

fn assert_cases(data: &str) {
    let data: Value = serde_json::from_str(data).unwrap();
    for case in data["cases"].as_array().unwrap() {
        let schema =
            Schema::parse(case["schema"].as_str().unwrap().as_bytes(), &mut |_| None).unwrap();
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
