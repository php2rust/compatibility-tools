//! `htmlspecialchars()` with a false `$double_encode`, recorded from PHP
//! 8.5.14 (`oracle/recorders/php_value_htmlspecialchars_once.php`).
//! Upstream: none

use php2rs_compatibility_tools::value::base64;
use php2rs_compatibility_tools::value::html::{
    Doctype, InvalidUtf8, Quotes, htmlspecialchars_once_with,
};
use serde_json::Value;

#[test]
fn references_stay_as_in_php() {
    let cases: Value =
        serde_json::from_str(include_str!("data/htmlspecialchars_once.json")).unwrap();
    for case in cases.as_array().unwrap() {
        let flags = case[1].as_i64().unwrap();
        let bytes = |index: usize| base64::decode(case[index].as_str().unwrap().as_bytes());
        let quotes = match flags & 3 {
            0 => Quotes::None,
            2 => Quotes::Double,
            _ => Quotes::Both,
        };
        let invalid = if flags & 8 == 0 {
            InvalidUtf8::Empty
        } else {
            InvalidUtf8::Substitute
        };
        let doctype = if flags & 0x30 == 0 {
            Doctype::Html401
        } else {
            Doctype::Other
        };
        let found = htmlspecialchars_once_with(&bytes(0), quotes, invalid, doctype);
        assert_eq!(
            String::from_utf8_lossy(&found),
            String::from_utf8_lossy(&bytes(2)),
            "{case}"
        );
    }
}
