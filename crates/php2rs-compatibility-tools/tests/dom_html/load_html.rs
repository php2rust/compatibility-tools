//! `loadHTML()` then `saveHTML()` against PHP 8.4.27 on libxml2 2.9.14
//! (`data/load_html.json`, `scripts/record.sh dom-html`): every recorded
//! input, loaded as lorenzo/pinky loads it (`mb_encode_numericentity()`,
//! all ASCII) and as league/html-to-markdown loads it (`<?xml
//! encoding="UTF-8">` first), saved with and without `formatOutput`; its
//! document element saved alone (`saveHTML($documentElement)`), and the
//! document saved once that element is removed (`removeChild()`), as
//! tijsverkoyen/css-to-inline-styles writes its result.
//!
//! Upstream: none

use php2rs_compatibility_tools::dom_html::{
    LoadError, SaveError, load_html, save_html, save_html_node,
};
use php2rs_compatibility_tools::value::base64;
use serde_json::Value as Json;

fn data() -> Json {
    serde_json::from_str(include_str!("data/load_html.json")).unwrap()
}

fn bytes(json: &Json) -> Vec<u8> {
    base64::decode_strict(json.as_str().expect("base64").as_bytes()).expect("base64")
}

fn show(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Each case's differences from PHP.
fn differences(cases: &Json, mode: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for (i, case) in cases[mode].as_array().unwrap().iter().enumerate() {
        let source = bytes(&case["source"]);
        if let Some(error) = case.get("error") {
            if error.as_str() != Some(&*format!("ValueError: {}", LoadError::MESSAGE))
                || load_html(&source).is_ok()
            {
                failures.push(format!("{mode} #{i}: expected {error}"));
            }
            continue;
        }
        let doc = match load_html(&source) {
            Ok(doc) => doc,
            Err(e) => {
                failures.push(format!("{mode} #{i}: {e}\n  source: {:?}", show(&source)));
                continue;
            }
        };
        for (what, format) in [("format", true), ("plain", false)] {
            let expected = bytes(&case[what]);
            let got = save_html(&doc, format).unwrap();
            if got != expected {
                failures.push(format!(
                    "{mode} #{i} {what}\n  source:   {:?}\n  expected: {:?}\n  got:      {:?}",
                    show(&source),
                    show(&expected),
                    show(&got)
                ));
            }
        }
        let mut doc = doc;
        let element = doc.document_element();
        if case["element"].is_null() {
            if element.is_some() {
                failures.push(format!("{mode} #{i}: expected no document element"));
            }
            continue;
        }
        let Some(element) = element else {
            failures.push(format!("{mode} #{i}: no document element"));
            continue;
        };
        let mut got = vec![
            ("element", save_html_node(&doc, element, true)),
            ("element_plain", save_html_node(&doc, element, false)),
        ];
        assert!(doc.remove_child(0, element));
        got.push(("without_element", save_html(&doc, true).unwrap()));
        for (what, got) in got {
            let expected = bytes(&case[what]);
            if got != expected {
                failures.push(format!(
                    "{mode} #{i} {what}
  source:   {:?}
  expected: {:?}
  got:      {:?}",
                    show(&source),
                    show(&expected),
                    show(&got)
                ));
            }
        }
    }
    failures
}

#[test]
fn ascii_inputs_load_and_save_as_in_php() {
    let failures = differences(&data(), "ascii");
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn utf8_inputs_load_and_save_as_in_php() {
    let failures = differences(&data(), "utf8");
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn an_empty_string_is_refused_with_the_value_error() {
    let data = data();
    assert_eq!(Err(LoadError::Empty), load_html(b"").map(|_| ()));
    assert_eq!(
        data["empty"]["error"].as_str().unwrap(),
        format!("ValueError: {}", LoadError::MESSAGE)
    );
}

#[test]
fn non_ascii_without_a_utf8_signal_is_refused() {
    assert_eq!(
        Err(LoadError::Refused),
        load_html(b"<p>\xc3\xa9</p>").map(|_| ())
    );
}

#[test]
fn the_recording_is_from_libxml_2_9_14() {
    assert_eq!("2.9.14", data()["libxml"].as_str().unwrap());
}

#[test]
fn a_meta_charset_iconv_would_decode_is_refused_in_front_of_non_ascii() {
    let meta = b"<?xml encoding=\"UTF-8\"><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\">";
    let mut source = meta.to_vec();
    source.extend_from_slice(b"<p>\xc3\xa9</p>");
    assert_eq!(Err(LoadError::Refused), load_html(&source).map(|_| ()));
    let mut ascii = meta.to_vec();
    ascii.extend_from_slice(b"<p>e</p>");
    assert!(load_html(&ascii).is_ok());
}

#[test]
fn save_html_refuses_a_meta_charset_iconv_would_convert_to() {
    let doc = load_html(
        b"<meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\"><p>e</p>",
    )
    .unwrap();
    assert_eq!(Err(SaveError), save_html(&doc, false));
}

/// PHP 8.3.6 and 8.4.27 on libxml2 2.9.14.
#[test]
fn the_first_doctype_is_kept() {
    let doc = load_html(b"<!DOCTYPE html SYSTEM \"a\"><p>x<!DOCTYPE html PUBLIC \"c\" \"d\"></p>")
        .unwrap();
    assert_eq!(
        "<!DOCTYPE html SYSTEM \"a\">\n<html><body><p>x&lt;/p&gt;</p></body></html>\n",
        String::from_utf8(save_html(&doc, false).unwrap()).unwrap()
    );
}
