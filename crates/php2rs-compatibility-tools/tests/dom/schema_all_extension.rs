//! `xs:all` and complexContent extensions with content or attributes,
//! recorded from PHP 8.4.27 (`oracle/recorders/php_dom_schema_all_extension.php`).
//! Upstream: none

use php2rs_compatibility_tools::dom::{LoadOptions, Schema, SchemaError, load_xml};
use serde_json::{Value, json};

#[test]
fn all_and_extension_match_php() {
    let data: Value = serde_json::from_str(include_str!("data/schema_all_extension.json")).unwrap();
    let sources: Vec<&str> = data["schemas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| source.as_str().unwrap())
        .collect();
    let schemas: Vec<Schema> = sources
        .iter()
        .map(|source| Schema::parse(source.as_bytes(), &mut |_| None).unwrap())
        .collect();
    let cases = data["cases"].as_array().unwrap();
    assert!(cases.len() > 2_000, "{} cases", cases.len());
    let mut failures = Vec::new();
    for case in cases {
        let index = usize::try_from(case[0].as_u64().unwrap()).unwrap();
        let xml = case[1].as_str().unwrap();
        let document = load_xml(xml.as_bytes(), LoadOptions::default())
            .unwrap()
            .document
            .unwrap();
        let result = schemas[index].validate(&document, None).unwrap();
        let errors: Vec<Value> = result
            .errors
            .iter()
            .map(|error| json!([error.code, error.message.trim()]))
            .collect();
        if json!(result.valid) != case[2] || json!(errors) != case[3] {
            failures.push(format!(
                "{}\n{xml}\nPHP {} {}\nRust {} {errors:?}",
                sources[index], case[2], case[3], result.valid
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
fn other_uses_are_refused() {
    let element = r#"<xs:element name="a" type="xs:string"/>"#;
    let all = format!("<xs:all>{element}</xs:all>");
    let sequence = format!("<xs:sequence>{element}</xs:sequence>");
    let derived = |base: &str, extension: &str| {
        format!(
            r#"<xs:complexType name="base">{base}</xs:complexType><xs:element name="r"><xs:complexType><xs:complexContent><xs:extension base="base">{extension}</xs:extension></xs:complexContent></xs:complexType></xs:element>"#
        )
    };
    for body in [
        derived(&all, &sequence),
        derived(&sequence, &all),
        format!(
            r#"<xs:element name="r"><xs:complexType><xs:sequence>{all}</xs:sequence></xs:complexType></xs:element>"#
        ),
        format!(
            r#"<xs:element name="r"><xs:complexType><xs:all>{sequence}</xs:all></xs:complexType></xs:element>"#
        ),
    ] {
        let source =
            format!(r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">{body}</xs:schema>"#);
        assert!(
            matches!(
                Schema::parse(source.as_bytes(), &mut |_| None),
                Err(SchemaError::Refused(_))
            ),
            "{source}"
        );
    }
}
