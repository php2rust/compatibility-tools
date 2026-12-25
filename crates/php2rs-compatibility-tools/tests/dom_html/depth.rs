//! Where `loadHTML()` stops in a deeply nested document, against PHP
//! 8.4.27 on libxml2 2.9.14 (`data/depth.json`, `scripts/record.sh
//! dom-html-depth`): libxml refuses an element below more than 256 open
//! elements and reads nothing after its start tag. Each recorded document
//! is loaded and saved with and without `formatOutput`.
//!
//! Upstream: none

use std::thread;

use php2rs_compatibility_tools::dom_html::{load_html, save_html};
use php2rs_compatibility_tools::value::base64;
use serde_json::Value as Json;

fn data() -> Json {
    serde_json::from_str(include_str!("data/depth.json")).unwrap()
}

fn bytes(json: &Json) -> Vec<u8> {
    base64::decode_strict(json.as_str().expect("base64").as_bytes()).expect("base64")
}

/// Where two results differ: the documents are too long to print.
fn difference(expected: &[u8], got: &[u8]) -> Option<String> {
    if expected == got {
        return None;
    }
    let at = expected
        .iter()
        .zip(got)
        .position(|(e, g)| e != g)
        .unwrap_or_else(|| expected.len().min(got.len()));
    let from = at.saturating_sub(30);
    let show = |b: &[u8]| String::from_utf8_lossy(&b[from..b.len().min(at + 30)]).into_owned();
    Some(format!(
        "{} bytes expected, {} bytes got, different at byte {at}\n  expected: {:?}\n  got:      {:?}",
        expected.len(),
        got.len(),
        show(expected),
        show(got)
    ))
}

#[test]
fn deeply_nested_documents_stop_where_php_stops() {
    let data = data();
    let mut failures = Vec::new();
    for case in data["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let doc = load_html(&bytes(&case["source"])).unwrap();
        for (what, format) in [("plain", false), ("format", true)] {
            let got = save_html(&doc, format).unwrap();
            if let Some(difference) = difference(&bytes(&case[what]), &got) {
                failures.push(format!("{name}, {what}: {difference}"));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn the_recording_has_documents_on_each_side_of_the_limit() {
    let data = data();
    let stopped = |wanted: bool| {
        data["cases"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|case| case["stopped"].as_bool() == Some(wanted))
            .count()
    };
    assert_eq!("2.9.14", data["libxml"].as_str().unwrap());
    assert_eq!((22, 13), (stopped(true), stopped(false)));
}

/// 100,000 open elements, each kind PHP's callers meet, on the stack of a
/// request's thread (2 MiB): the result is the one of 256 open elements.
#[test]
fn a_hostile_depth_gives_the_document_of_the_limit() {
    let handle = thread::Builder::new()
        .stack_size(2 * 1024 * 1024)
        .spawn(|| {
            let mut failures = Vec::new();
            for tags in ["<div>", "<b>", "<blockquote>", "<ul><li>", "<em>x"] {
                let limit = load_html(tags.repeat(256).as_bytes()).unwrap();
                let hostile = load_html(tags.repeat(100_000).as_bytes()).unwrap();
                for format in [false, true] {
                    if save_html(&limit, format) != save_html(&hostile, format) {
                        failures.push(format!("{tags}, formatOutput {format}"));
                    }
                }
            }
            failures
        })
        .unwrap();
    assert_eq!(Vec::<String>::new(), handle.join().unwrap());
}
