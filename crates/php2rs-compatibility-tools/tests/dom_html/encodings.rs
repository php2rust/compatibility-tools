//! The charset of a `<meta>` (`data/encodings.json`,
//! `scripts/record.sh dom-html-encodings`).
//!
//! Upstream: none

use php2rs_compatibility_tools::dom_html::{Kind, LoadError, Loaded, load_html, load_html_with};
use php2rs_compatibility_tools::value::base64;
use serde_json::Value as Json;

fn data() -> Json {
    serde_json::from_str(include_str!("data/encodings.json")).unwrap()
}

fn bytes(json: &Json) -> Vec<u8> {
    base64::decode_strict(json.as_str().expect("base64").as_bytes()).expect("base64")
}

fn source(charset: &str, bytes: &[u8]) -> Vec<u8> {
    let mut source =
        format!("<?xml encoding=\"UTF-8\"><meta charset=\"{charset}\"><p>").into_bytes();
    source.extend_from_slice(bytes);
    source.extend_from_slice(b"</p>");
    source
}

fn text(loaded: &Loaded) -> Option<String> {
    let texts = loaded
        .document
        .nodes
        .iter()
        .filter_map(|node| match &node.kind {
            Kind::Text(text) => Some(text.as_str()),
            _ => None,
        });
    (!loaded.is_undecodable).then(|| texts.collect())
}

/// iconv lets these single bytes through, or PHP's text is not UTF-8.
const LENIENT: &[&str] = &["gb18030", "shift_jis", "windows-31j", "gb2312"];

#[test]
fn each_byte_is_read_as_in_php() {
    let mut failures = Vec::new();
    for (charset, texts) in data()["bytes"].as_object().unwrap() {
        for (byte, expected) in (0x80..=0xff_u8).zip(texts.as_array().unwrap()) {
            let expected = (!expected.is_null())
                .then(|| String::from_utf8_lossy(&bytes(expected)).into_owned());
            let got = text(&load_html_with(&source(charset, &[b'a', byte, b'b']), false).unwrap());
            if got != expected && !(LENIENT.contains(&&**charset) && got.is_none()) {
                failures.push(format!("{charset} {byte:#x}: {expected:?}, got {got:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn words_are_read_as_in_php() {
    for case in data()["words"].as_array().unwrap() {
        let charset = case["charset"].as_str().unwrap();
        let loaded = load_html_with(&source(charset, &bytes(&case["bytes"])), false).unwrap();
        let expected = String::from_utf8(bytes(&case["text"])).unwrap();
        assert_eq!(Some(expected), text(&loaded), "{charset}");
        assert_eq!(case["encoding"].as_str(), loaded.encoding.as_deref());
    }
}

#[test]
fn a_declared_charset_can_be_ignored() {
    let source = source("windows-1251", "\u{E9}".as_bytes());
    let loaded = load_html_with(&source, true).unwrap();
    assert_eq!(Some("\u{E9}".to_owned()), text(&loaded));
    assert_eq!(None, loaded.encoding);
    let loaded = load_html_with(&source, false).unwrap();
    assert_eq!(Some("\u{413}\u{A9}".to_owned()), text(&loaded));
}

#[test]
fn load_html_refuses_what_the_charset_does_not_have() {
    let source = source("windows-1252", b"\x81");
    assert_eq!(Err(LoadError::Refused), load_html(&source).map(|_| ()));
    assert!(load_html_with(&source, false).unwrap().is_undecodable);
}
