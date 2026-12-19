//! `curl_setopt()` with values of every type for every option.

use std::collections::BTreeMap;

use php2rust_curl::{curl_errno, curl_init, curl_setopt, curl_share_init};
use php2rust_value::object::{Closure, StdClass, StringableObject};
use php2rust_value::stream::{fclose, fopen};
use php2rust_value::{PhpArray, Value, error_handler};
use serde::Deserialize;
use serde_json::{Value as Json, json};

/// Options with the same answers (oracle/recorders/php_curl_setopt.php).
#[derive(Deserialize)]
struct Group {
    options: BTreeMap<String, i64>,
    /// By the kind of the value.
    answers: BTreeMap<String, Json>,
}

/// The values of the recorder.
fn values() -> Vec<(&'static str, Value)> {
    let stream = |name: &[u8], mode: &[u8]| fopen(name, mode).unwrap().unwrap();
    let closed = stream(b"php://temp", b"w+");
    fclose(&closed).unwrap();
    let list = |value: Value| Value::Array(PhpArray::list([value]));
    vec![
        ("null", Value::Null),
        ("true", Value::Bool(true)),
        ("false", Value::Bool(false)),
        ("zero", Value::Int(0)),
        ("one", Value::Int(1)),
        ("five", Value::Int(5)),
        ("negative", Value::Int(-1)),
        ("big", Value::Int(1 << 40)),
        ("float", Value::Float(1.5)),
        ("text", Value::from("abc")),
        ("number", Value::from("7")),
        ("empty text", Value::from("")),
        ("null byte", Value::from("a\0b")),
        ("empty array", Value::Array(PhpArray::new())),
        ("array", list(Value::from("x"))),
        ("array with a null byte", list(Value::from("a\0b"))),
        ("nested array", list(list(Value::Int(1)))),
        ("object", StdClass::object(PhpArray::new())),
        (
            "stringable",
            Value::new_object(StringableObject::new("Text", "text")),
        ),
        ("closure", Closure::object(|_| Value::Int(0))),
        ("stream", Value::Resource(stream(b"php://temp", b"w+"))),
        (
            "read-only stream",
            Value::Resource(stream(b"php://memory", b"r")),
        ),
        ("closed stream", Value::Resource(closed)),
        ("curl handle", curl_init(None).unwrap().to_value()),
        ("share handle", curl_share_init().unwrap().to_value()),
    ]
}

fn answer(option: i64, value: &Value) -> Json {
    let handle = curl_init(None).unwrap();
    let (result, errors) = error_handler::collect(|| curl_setopt(&handle, option, value));
    let mut answer = match result {
        Ok(is_set) => vec![json!(is_set), json!(curl_errno(&handle))],
        Err(thrown) => vec![json!(thrown.class), json!(thrown.message.to_string_lossy())],
    };
    if !errors.is_empty() {
        let errors = errors.iter().map(|error| {
            let message = error.message.to_string_lossy();
            json!([error.level.constant(), message])
        });
        answer.push(errors.collect());
    }
    Json::Array(answer)
}

/// The values that give PHP a multipart/form-data body.
const MULTIPART: [&str; 3] = ["array", "array with a null byte", "nested array"];

#[test]
fn every_type_for_every_option() {
    let groups: Vec<Group> = serde_json::from_str(include_str!("data/setopt.json")).unwrap();
    let mut wrong = Vec::new();
    for (kind, value) in values() {
        for group in &groups {
            for (name, option) in &group.options {
                // The resources are numbered over the process
                if kind.ends_with("stream") && group.answers[kind][0] == true {
                    continue;
                }
                // php2rust-curl refuses multipart/form-data
                if name == "CURLOPT_POSTFIELDS" && MULTIPART.contains(&kind) {
                    continue;
                }
                let (is, should) = (answer(*option, &value), &group.answers[kind]);
                if is != *should {
                    wrong.push(format!("{name} {kind}: {is}, PHP: {should}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
