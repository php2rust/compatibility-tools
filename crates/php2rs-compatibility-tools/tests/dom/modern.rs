//! `Dom\XMLDocument` vectors recorded by PHP 8.4.27 and libxml 2.9.14
//! (`scripts/record.sh dom-modern`): the tree, attribute reads, element
//! lists, HTML5 serialization, and the same after removing nodes and
//! attributes.
//! Upstream: none

use php2rs_compatibility_tools::dom;
use php2rs_compatibility_tools::dom::NodeType;
use php2rs_compatibility_tools::dom::modern::{XmlDocument, XmlOptions};
use serde_json::{Value, json};

fn cases() -> Vec<Value> {
    let data: Value = serde_json::from_str(include_str!("data/modern.json")).unwrap();
    data["cases"].as_array().unwrap().clone()
}

/// Standard base64, for the inputs that are not UTF-8.
fn base64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let digits: Vec<u8> = text.bytes().filter(|&c| c != b'=').map(value).collect();
    let mut out = Vec::new();
    for chunk in digits.chunks(4) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &d)| n | u32::from(d) << (18 - 6 * i));
        let bytes = n.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    out
}

fn input(case: &Value) -> Vec<u8> {
    case["xml"].as_str().map_or_else(
        || base64(case["b64"].as_str().unwrap()),
        |xml| xml.as_bytes().to_vec(),
    )
}

fn dump(doc: &XmlDocument, id: dom::NodeId) -> Value {
    let attributes: Vec<Value> = doc
        .attributes(id)
        .iter()
        .map(|a| json!([a.name, a.local_name, a.prefix, a.namespace_uri, a.value]))
        .collect();
    let children: Vec<Value> = doc.children(id).iter().map(|&c| dump(doc, c)).collect();
    let data = match doc.node_type(id) {
        NodeType::Text | NodeType::CData | NodeType::Comment | NodeType::ProcessingInstruction => {
            doc.data(id)
        }
        _ => None,
    };
    json!([
        doc.node_type(id).as_int(),
        doc.node_name(id),
        doc.local_name(id),
        doc.prefix(id),
        doc.namespace_uri(id),
        data,
        attributes,
        children,
    ])
}

/// The recorder's `strip()`: drop CDATA sections, processing
/// instructions, elements named `script` or `x` (any case) and attributes
/// whose name starts with `on` (any case).
fn strip(doc: &mut XmlDocument, id: dom::NodeId) {
    while let Some(index) = doc
        .attributes(id)
        .iter()
        .position(|a| a.name.to_lowercase().starts_with("on"))
    {
        doc.remove_attribute_node(id, index).unwrap();
    }
    let children = doc.children(id).to_vec();
    for &c in &children {
        if matches!(
            doc.node_type(c),
            NodeType::CData | NodeType::ProcessingInstruction
        ) {
            doc.remove_child(id, c).unwrap();
        }
    }
    for &c in &children {
        if doc.node_type(c) != NodeType::Element {
            continue;
        }
        let name = doc.local_name(c).unwrap().to_lowercase();
        if name == "script" || name == "x" {
            doc.remove_child(id, c).unwrap();
        } else {
            strip(doc, c);
        }
    }
}

fn answer(case: &Value) -> Value {
    let options = XmlOptions {
        no_blanks: case["no_blanks"].as_bool().unwrap(),
    };
    let mut doc = match XmlDocument::create_from_string(&input(case), options) {
        Ok(doc) => doc,
        Err(e) => return json!({ "error": [e.class(), e.to_string()] }),
    };
    let mut out = json!({ "tree": dump(&doc, doc.root()) });
    let Some(root) = doc.document_element() else {
        return out;
    };
    let reads: serde_json::Map<String, Value> = [
        "xmlns",
        "xmlns:xlink",
        "id",
        "viewBox",
        "xlink:href",
        "missing",
    ]
    .iter()
    .map(|&n| (n.to_owned(), json!(doc.get_attribute(root, n))))
    .collect();
    out["get_attribute"] = Value::Object(reads);
    let lists: serde_json::Map<String, Value> = ["svg", "g", "s:svg", "*"]
        .iter()
        .map(|&n| {
            let names: Vec<&str> = doc
                .get_elements_by_tag_name(doc.root(), n)
                .into_iter()
                .map(|e| doc.node_name(e))
                .collect();
            (n.to_owned(), json!(names))
        })
        .collect();
    out["elements"] = Value::Object(lists);
    if case.get("text_content").is_some() {
        out["text_content"] = json!(doc.text_content(root));
    }
    out["html"] = json!(doc.save_html(root));
    let children: Vec<String> = doc
        .children(root)
        .iter()
        .map(|&c| doc.save_html(c))
        .collect();
    out["html_children"] = json!(children);
    strip(&mut doc, root);
    out["stripped"] = json!(doc.save_html(root));
    out
}

#[test]
fn create_from_string_matches_php() {
    let mut failures = Vec::new();
    for case in cases() {
        let mut expected = case.clone();
        let fields = expected.as_object_mut().unwrap();
        for key in ["xml", "b64", "no_blanks"] {
            fields.remove(key);
        }
        let actual = answer(&case);
        if actual != expected {
            failures.push(format!(
                "{} (no_blanks {})\n  expected {expected}\n  actual   {actual}",
                case.get("xml").unwrap_or_else(|| &case["b64"]),
                case["no_blanks"],
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The content model of an element decides which blanks are dropped.
#[test]
fn element_declarations_are_refused() {
    let error = XmlDocument::create_from_string(
        b"<!DOCTYPE a [<!ELEMENT a (#PCDATA)>]><a> <b/></a>",
        XmlOptions::default(),
    )
    .unwrap_err();
    assert_eq!(None, error.class());
}

#[test]
fn remove_child_of_another_parent_is_not_found() {
    let mut doc =
        XmlDocument::create_from_string(b"<a><b/><c><d/></c></a>", XmlOptions::default()).unwrap();
    let a = doc.document_element().unwrap();
    let c = doc.children(a)[1];
    let d = doc.children(c)[0];
    assert_eq!(
        "Not Found Error",
        doc.remove_child(a, d).unwrap_err().to_string()
    );
}

#[test]
fn removed_node_keeps_its_subtree() {
    let mut doc =
        XmlDocument::create_from_string(b"<a><b x=\"1\"><c/></b></a>", XmlOptions::default())
            .unwrap();
    let a = doc.document_element().unwrap();
    let b = doc.children(a)[0];
    doc.remove_child(a, b).unwrap();
    assert_eq!(
        (None, "<a></a>", "<b x=\"1\"><c></c></b>"),
        (
            doc.parent(b),
            doc.save_html(a).as_str(),
            doc.save_html(b).as_str()
        ),
    );
}
