//! `str_replace()`, the trim functions, `htmlspecialchars()` and `getenv()`
//! against PHP 8.4.27 (`tests/data/text_functions.json`,
//! `oracle/recorders/php_value_text_functions.php`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]
#![allow(
    clippy::disallowed_types,
    reason = "a constructor is shared by every copy of the class table"
)]

use std::env;
use std::process::Command;
use std::sync::{Arc, LazyLock};

use php2rs_compatibility_tools::value::constants::Registry;
use php2rs_compatibility_tools::value::env::{getenv, getenv_all};
use php2rs_compatibility_tools::value::functions::{ltrim, rtrim, str_replace, trim};
use php2rs_compatibility_tools::value::html::{
    Doctype, InvalidUtf8, Quotes, htmlspecialchars_with,
};
use php2rs_compatibility_tools::value::serialize::{Classes, serialize, unserialize};
use php2rs_compatibility_tools::value::url::{bin2hex, hex2bin};
use php2rs_compatibility_tools::value::value::new_object;
use php2rs_compatibility_tools::value::{
    Key, PhpArray, PhpObject, PhpString, Thrown, Value, error_handler,
};
use serde_json::{Value as Json, json};

static DATA: LazyLock<Json> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/text_functions.json")).unwrap());

/// An object of the recorder: `stdClass`, or its `Text` with
/// `__toString()`.
#[derive(Debug)]
struct Recorded(&'static str);

impl PhpObject for Recorded {
    fn class(&self) -> &str {
        self.0
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn to_php_string(&self) -> Option<PhpString> {
        (self.0 == "Text").then(|| PhpString::from("Some Text"))
    }
}

fn cases(name: &str) -> &'static Vec<Json> {
    DATA[name].as_array().unwrap()
}

fn bytes(hex: &Json) -> Vec<u8> {
    hex2bin(hex.as_str().unwrap().as_bytes()).unwrap()
}

fn hex(bytes: &[u8]) -> String {
    String::from_utf8(bin2hex(bytes)).unwrap()
}

/// The recorder's objects.
static CLASSES: LazyLock<Classes> = LazyLock::new(|| {
    let mut classes = Classes::new();
    for class in ["Text", "stdClass"] {
        classes.allow_with(class, Arc::new(move |_| new_object(Recorded(class))));
    }
    classes
});

fn unserialized(hex: &Json) -> Value {
    unserialize(&bytes(hex), &CLASSES, &Registry::empty()).unwrap()
}

fn call(f: impl FnOnce() -> Result<Value, Thrown>) -> Json {
    let (result, errors) = error_handler::collect(f);
    let mut outcome = match result {
        Ok(value) => json!({"result": hex(serialize(&value).as_bytes())}),
        Err(thrown) => json!({"thrown": thrown.to_string()}),
    };
    outcome["reported"] = errors
        .iter()
        .map(|error| json!([error.level.constant(), error.message.to_string_lossy()]))
        .collect();
    outcome
}

fn assert_none_differ(failures: &[String]) {
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}

#[test]
fn str_replaces() {
    let mut failures = Vec::new();
    for case in cases("str_replace") {
        let [search, replace, subject] = [0, 1, 2].map(|i| unserialized(&case[i]));
        let got = call(|| {
            let (result, count) = str_replace(&search, &replace, &subject)?;
            Ok(Value::Array(PhpArray::from_iter([
                (0, result),
                (1, Value::Int(count)),
            ])))
        });
        if got != case[3] {
            failures.push(format!("{case}: {got}"));
        }
    }
    assert_none_differ(&failures);
}

#[test]
fn trims() {
    let mut failures = Vec::new();
    for case in cases("trim") {
        let string = unserialized(&case[1]);
        let characters = (!case[2].is_null()).then(|| unserialized(&case[2]));
        let characters = characters.as_ref();
        let got = call(|| {
            match case[0].as_str().unwrap() {
                "trim" => trim(&string, characters),
                "ltrim" => ltrim(&string, characters),
                _ => rtrim(&string, characters),
            }
            .map(Value::String)
        });
        if got != case[3] {
            failures.push(format!("{case}: {got}"));
        }
    }
    assert_none_differ(&failures);
}

#[test]
fn html_special_characters() {
    let mut failures = Vec::new();
    for case in cases("htmlspecialchars") {
        let quotes = match case[1].as_str().unwrap() {
            "None" => Quotes::None,
            "Double" => Quotes::Double,
            _ => Quotes::Both,
        };
        let invalid = match case[2].as_str().unwrap() {
            "Empty" => InvalidUtf8::Empty,
            "Ignore" => InvalidUtf8::Ignore,
            _ => InvalidUtf8::Substitute,
        };
        let doctype = match case[3].as_str().unwrap() {
            "Html401" => Doctype::Html401,
            _ => Doctype::Other,
        };
        let got = htmlspecialchars_with(&bytes(&case[0]), quotes, invalid, doctype);
        if hex(&got) != case[4] {
            failures.push(format!("{case}: {}", hex(&got)));
        }
    }
    assert_none_differ(&failures);
}

/// Runs [`in_a_given_environment`] in a process that has the recorder's
/// variables only.
#[cfg(unix)]
#[test]
fn environment() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt as _;

    let given = DATA["getenv"]["given"].as_array().unwrap().iter();
    let variables = given.map(|pair| {
        let pair = bytes(pair);
        let equals = pair.iter().position(|byte| *byte == b'=').unwrap();
        let part = |bytes: &[u8]| OsString::from_vec(bytes.to_vec());
        (part(&pair[..equals]), part(&pair[equals + 1..]))
    });
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "text_functions::in_a_given_environment",
        ])
        .env_clear()
        .envs(variables)
        .output()
        .unwrap();
    let written = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{written}");
    assert!(written.contains("1 passed"), "{written}");
}

#[test]
#[ignore = "started by `environment`"]
fn in_a_given_environment() {
    let data = &DATA["getenv"];
    for case in data["names"].as_array().unwrap() {
        let found = getenv(&bytes(&case[0])).map(|value| hex(value.as_bytes()));
        assert_eq!(found.as_deref(), case[1].as_str(), "{case}");
    }
    // The order is that of the process's variables.
    let sorted = |all: PhpArray| {
        let mut all: Vec<(Key, Value)> = all
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        all.sort_by_key(|(key, _)| format!("{key:?}"));
        all
    };
    let Value::Array(expected) = unserialized(&data["all"]) else {
        panic!("{data}");
    };
    let written = |all| serialize(&Value::Array(sorted(all).into_iter().collect()));
    assert_eq!(written(getenv_all()), written(expected));
}
