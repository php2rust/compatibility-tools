//! The `encoding` of the XML declaration (`data/charsets.json`,
//! `scripts/record.sh dom-charsets`).
//!
//! Upstream: none

use php2rs_compatibility_tools::dom::{LoadError, LoadOptions, Loaded, load_xml};
use php2rs_compatibility_tools::value::base64;
use serde_json::{Value as Json, json};

fn data() -> Json {
    serde_json::from_str(include_str!("data/charsets.json")).unwrap()
}

fn load(name: &str, bytes: &[u8]) -> Result<Loaded, LoadError> {
    let mut source = format!("<?xml version=\"1.0\" encoding=\"{name}\"?><a>").into_bytes();
    source.extend_from_slice(bytes);
    source.extend_from_slice(b"</a>");
    load_xml(&source, LoadOptions::default())
}

#[test]
fn documents_are_read_as_in_php() {
    let data = data();
    let documents = data["documents"].as_array().unwrap();
    let mut failures = Vec::new();
    for expected in documents {
        let name = expected[0].as_str().unwrap();
        let bytes = base64::decode_strict(expected[1].as_str().unwrap().as_bytes()).unwrap();
        let loaded = load(name, &bytes).unwrap();
        let document = loaded.document.as_ref();
        let errors: Vec<Json> = loaded
            .errors
            .iter()
            .map(|e| json!([e.level.as_int(), e.code, e.message.trim(), e.line, e.column]))
            .collect();
        let got = json!([
            name,
            expected[1],
            document.map(|d| d.text_content(d.document_element().unwrap())),
            document.and_then(|d| d.encoding()),
            errors
        ]);
        if &got != expected {
            failures.push(format!("{expected}\n  got {got}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(documents.len() > 400);
}

#[test]
fn other_charsets_are_refused() {
    for name in [
        "EUC-JP",
        "UTF-7",
        "IBM037",
        "CP1255",
        "windows-949",
        "x-cp01252",
    ] {
        let bytes: &[u8] = if name == "CP1255" { b"\xe9\xc4" } else { b"a" };
        assert!(
            matches!(load(name, bytes), Err(LoadError::Refused(_))),
            "{name}"
        );
    }
}
