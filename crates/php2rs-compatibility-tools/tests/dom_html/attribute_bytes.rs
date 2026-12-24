//! Attribute values that are not UTF-8, set as `DOMElement::setAttribute()`
//! sets them, then saved, against PHP 8.4.27 on libxml2 2.9.14
//! (`data/attribute_bytes.json`, `scripts/record.sh dom-html-bytes`): each
//! value as `title` and as `href` (URI-escaped) on the `<p>` of a document
//! under each kind of `Content-Type` meta (libxml's output encoders), the
//! document, its document element and the `<p>` saved with and without
//! `formatOutput`.
//!
//! Upstream: none

use php2rs_compatibility_tools::dom_html::{Attribute, load_html, save_html, save_html_node};
use php2rs_compatibility_tools::value::base64;
use serde_json::Value as Json;

fn bytes(json: &Json) -> Vec<u8> {
    base64::decode_strict(json.as_str().expect("base64").as_bytes()).expect("base64")
}

fn meta(name: &str) -> &'static str {
    match name {
        "none" => "",
        "utf-8" => r#"<meta http-equiv="Content-Type" content="text/html; charset=utf-8">"#,
        "iso-8859-1" => {
            r#"<meta http-equiv="Content-Type" content="text/html; charset=iso-8859-1">"#
        }
        "us-ascii" => r#"<meta http-equiv="Content-Type" content="text/html; charset=us-ascii">"#,
        "meta charset" => r#"<meta charset="utf-8">"#,
        _ => panic!("unknown meta {name}"),
    }
}

#[test]
fn attribute_bytes_match_php() {
    let cases: Json = serde_json::from_str(include_str!("data/attribute_bytes.json")).unwrap();
    let mut failures = Vec::new();
    for case in cases.as_array().unwrap() {
        let value = bytes(&case["value"]);
        let meta_name = case["meta"].as_str().unwrap();
        let name = case["name"].as_str().unwrap();
        let source = format!(
            "<html><head>{}</head><body><p>x</p></body></html>",
            meta(meta_name)
        );
        let mut doc = load_html(source.as_bytes()).unwrap();
        let p = (0..doc.nodes.len())
            .find(|&id| doc.name(id) == Some("p"))
            .unwrap();
        let html = doc
            .children(0)
            .iter()
            .copied()
            .find(|&id| doc.name(id) == Some("html"))
            .unwrap();
        doc.set_attribute(
            p,
            Attribute {
                name: name.to_owned(),
                value: Some(value.clone()),
            },
        );
        for (key, format) in [("plain", false), ("format", true)] {
            let saved = [
                ("document", save_html(&doc, format).unwrap()),
                ("element", save_html_node(&doc, html, format)),
                ("p", save_html_node(&doc, p, format)),
            ];
            for (what, got) in saved {
                let expected = bytes(&case[format!("{what}_{key}")]);
                if got != expected {
                    failures.push(format!(
                        "{value:?} {meta_name} {name} {what}_{key}\n  expected: {:?}\n  got:      {:?}",
                        String::from_utf8_lossy(&expected),
                        String::from_utf8_lossy(&got)
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
