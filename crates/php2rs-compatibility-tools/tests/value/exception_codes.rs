//! `getCode()` of exceptions, recorded from PHP 8.4.27
//! (`oracle/recorders/php_value_exception_codes.php`).
//!
//! Upstream: none

#![allow(clippy::unwrap_used, reason = "a panic is a test failure")]

use php2rs_compatibility_tools::value::value::new_object;
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Thrown, Value};
use serde_json::Value as Json;

/// An exception whose `getCode()` gives a value of any type.
#[derive(Debug)]
struct Exception {
    class: String,
    code: Value,
}

impl PhpObject for Exception {
    fn class(&self) -> &str {
        &self.class
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn call_method(&self, name: &str, _: &[Value]) -> Option<Result<Value, Thrown>> {
        (name == "getCode").then(|| Ok(self.code.clone()))
    }
}

#[test]
fn codes_are_ints_or_texts() {
    let recorded: Vec<(String, Json)> =
        serde_json::from_str(include_str!("data/exception_codes.json")).unwrap();
    for (class, code) in recorded {
        let code = match &code {
            Json::String(text) => Value::from(text.as_str()),
            number => Value::from(number.as_i64().unwrap()),
        };
        let thrown = Thrown::new(class.as_str(), "", 0).with_code(code.clone());
        assert!(thrown.get_code().identical(&code), "{class}");
        assert_eq!(
            thrown.code,
            if let Value::Int(int) = code { int } else { 0 }
        );
        let object = Exception {
            class,
            code: code.clone(),
        };
        let caught = Thrown::from_object(new_object(object));
        assert!(caught.get_code().identical(&code), "{caught}");
        assert_eq!(caught, thrown);
    }
}

#[test]
fn the_last_code_counts() {
    let thrown = Thrown::new("PDOException", "", 7).with_code("HY000");
    assert_eq!(thrown.code, 0);
    assert_eq!(thrown.with_code(5), Thrown::new("PDOException", "", 5));
}
