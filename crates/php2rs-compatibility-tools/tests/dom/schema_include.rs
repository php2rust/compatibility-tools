//! Schemas that include other schemas, recorded from PHP 8.5.14
//! (`oracle/recorders/php_dom_schema_include.php`).
//! Upstream: none

use php2rs_compatibility_tools::dom::{LoadOptions, Schema, SchemaError, load_xml};
use serde_json::{Value, json};

#[test]
fn includes_match_php() {
    let data: Value = serde_json::from_str(include_str!("data/schema_include.json")).unwrap();
    let mut failures = Vec::new();
    let cases = data["cases"].as_array().unwrap();
    for case in cases {
        let name = case[0].as_str().unwrap();
        let file = |file: &str| {
            let source = data["schemas"][name][file].as_str();
            source.map(|source| source.as_bytes().to_vec())
        };
        let schema = Schema::parse(&file("main.xsd").unwrap(), &mut |path| file(path));
        let xml = case[1].as_str().unwrap();
        let document = load_xml(xml.as_bytes(), LoadOptions::default())
            .unwrap()
            .document
            .unwrap();
        let result = schema.unwrap().validate(&document, None).unwrap();
        let errors: Vec<Value> = result
            .errors
            .iter()
            .map(|error| json!([error.code, error.message.trim()]))
            .collect();
        if json!(result.valid) != case[2] || json!(errors) != case[3] {
            failures.push(format!(
                "{name}\n{xml}\nPHP {} {}\nRust {} {errors:?}",
                case[2], case[3], result.valid
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(5)].join("\n\n")
    );
}

/// What was not recorded is refused, not approximated.
#[test]
fn other_includes_are_refused() {
    let including = br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:a"><xs:include schemaLocation="b.xsd"/></xs:schema>"#;
    for included in [
        None,
        Some("<broken>"),
        Some("<other/>"),
        Some(r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:b"/>"#),
    ] {
        let schema = Schema::parse(including, &mut |_| included.map(Into::into));
        assert!(
            matches!(schema, Err(SchemaError::Refused(_))),
            "{included:?}"
        );
    }
}
