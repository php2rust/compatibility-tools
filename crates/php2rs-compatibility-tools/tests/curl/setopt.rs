//! `curl_setopt()` with values of every type for every option.

#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::collections::BTreeMap;
use std::fs;

use php2rs_compatibility_tools::curl::constants::CURLOPT_PORT;
use php2rs_compatibility_tools::curl::{
    CurlHandle, CurlMultiHandle, curl_errno, curl_init, curl_multi_init, curl_setopt,
    curl_share_init,
};
use php2rs_compatibility_tools::value::object::{Closure, StdClass, StringableObject};
use php2rs_compatibility_tools::value::stream::{fclose, fopen};
use php2rs_compatibility_tools::value::{PhpArray, Value, error_handler};
use serde::Deserialize;
use serde_json::{Value as Json, json};

/// What PHP gave (`oracle/recorders/php_curl_setopt.php`).
#[derive(Deserialize)]
struct Recorded {
    /// The numbers that the resources and handles had, by kind.
    numbers: BTreeMap<String, i64>,
    groups: Vec<Group>,
}

/// Options with the same answers.
#[derive(Deserialize)]
struct Group {
    options: BTreeMap<String, i64>,
    /// By the kind of the value.
    answers: BTreeMap<String, Json>,
}

/// The values of the recorder, but for the numbers.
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
        ("multi handle", curl_multi_init().unwrap().to_value()),
        ("share handle", curl_share_init().unwrap().to_value()),
    ]
}

/// `(int) $value` of a resource or a handle.
fn number(value: &Value) -> Option<Value> {
    let number = match value {
        Value::Resource(stream) => stream.id(),
        _ => CurlHandle::from_value(value)
            .map(|handle| handle.id())
            .or_else(|| CurlMultiHandle::from_value(value).map(|handle| handle.id()))?,
    };
    Some(Value::Int(number))
}

/// Sets the option on a new handle whose `curl_errno()` is 43.
fn answer(option: i64, value: &Value) -> Json {
    let handle = curl_init(None).unwrap();
    assert!(!curl_setopt(&handle, CURLOPT_PORT, &Value::Int(-1)).unwrap());
    let (result, errors) = error_handler::collect(|| curl_setopt(&handle, option, value));
    let mut answer = match result {
        Ok(is_set) => vec![json!(is_set)],
        Err(thrown) => vec![json!(thrown.class), json!(thrown.message.to_string_lossy())],
    };
    answer.push(json!(curl_errno(&handle)));
    if !errors.is_empty() {
        let errors = errors.iter().map(|error| {
            let message = error.message.to_string_lossy();
            json!([error.level.constant(), message])
        });
        answer.push(errors.collect());
    }
    Json::Array(answer)
}

/// The options that libcurl has with OpenSSL (the recorded PHP), but not
/// with Schannel, and `CURLOPT_TCP_FASTOPEN`, which it has not on Windows.
const NOT_ON_WINDOWS: [&str; 15] = [
    "CURLOPT_CAPATH",
    "CURLOPT_CRLFILE",
    "CURLOPT_DOH_SSL_VERIFYSTATUS",
    "CURLOPT_ISSUERCERT",
    "CURLOPT_ISSUERCERT_BLOB",
    "CURLOPT_PROXY_CAPATH",
    "CURLOPT_PROXY_CRLFILE",
    "CURLOPT_PROXY_ISSUERCERT",
    "CURLOPT_PROXY_ISSUERCERT_BLOB",
    "CURLOPT_PROXY_TLS13_CIPHERS",
    "CURLOPT_SSLENGINE_DEFAULT",
    "CURLOPT_SSL_EC_CURVES",
    "CURLOPT_SSL_VERIFYSTATUS",
    "CURLOPT_TCP_FASTOPEN",
    "CURLOPT_TLS13_CIPHERS",
];

/// The options that libcurl has with SSPI, which the recorded one has not.
const ONLY_ON_WINDOWS: [&str; 2] = ["CURLOPT_GSSAPI_DELEGATION", "CURLOPT_SOCKS5_GSSAPI_NEC"];

/// The recorded answer as libcurl gives it on Windows.
fn on_windows(name: &str, option: i64, kind: &str, mut recorded: Json) -> Json {
    let code = recorded[0].as_str().map_or(1, |_| 2);
    if NOT_ON_WINDOWS.contains(&name) {
        // An exception before the call of libcurl leaves the earlier 43
        if code == 1 {
            recorded[0] = json!(false);
        }
        if code == 1 || recorded[code] != 43 {
            recorded[code] = json!(4);
        }
    } else if name == "CURLOPT_SSLENGINE" {
        // "Not found" is "not built in" there; no engine is no error
        if recorded[code] == 53 {
            recorded[code] = json!(4);
        }
    } else if ONLY_ON_WINDOWS.contains(&name) {
        recorded[0] = json!(true);
        recorded[code] = json!(0);
    } else if kind == "big" && (1..10_000).contains(&option) {
        // A long has 32 bits, so PHP passes 0
        return answer(option, &Value::Int(0));
    } else if kind == "negative" && name == "CURLOPT_ADDRESS_SCOPE" {
        // -1 is more than an unsigned int only as a long of 64 bits
        return json!([true, 0]);
    }
    recorded
}

/// The values that give PHP a multipart/form-data body.
const MULTIPART: [&str; 3] = ["array", "array with a null byte", "nested array"];

/// What libcurl writes when a handle with `CURLOPT_HSTS` closes and its
/// cache is empty.
const EMPTY_HSTS_CACHE: &str = "# Your HSTS cache. https://curl.se/docs/hsts.html\n\
                                # This file was generated by libcurl! Edit at your own risk.\n";

/// Removes the HSTS caches that the handles of the test left: each value
/// that is a text for `CURLOPT_HSTS` names a file in the current
/// directory, as it does in PHP.
fn remove_hsts_caches() {
    for entry in fs::read_dir(".").unwrap().flatten() {
        let path = entry.path();
        let is_cache = fs::read_to_string(&path)
            .is_ok_and(|content| content.replace('\r', "") == EMPTY_HSTS_CACHE);
        if is_cache {
            fs::remove_file(path).unwrap();
        }
    }
}

#[test]
fn every_type_for_every_option() {
    let recorded: Recorded = serde_json::from_str(include_str!("data/setopt.json")).unwrap();
    let numbers = recorded.numbers.iter();
    let numbers = numbers.map(|(kind, number)| (kind.as_str(), Value::Int(*number)));
    let values: Vec<_> = values().into_iter().chain(numbers).collect();
    let mut wrong = Vec::new();
    for Group { options, answers } in &recorded.groups {
        assert_eq!(answers.len(), values.len());
        for (kind, value) in &values {
            // Where PHP took a resource or a handle as its number, so does
            // this crate, but the number is another one
            let numbered = answers.get(&format!("number of the {kind}"));
            let is_number = numbered == Some(&answers[*kind]);
            let number = number(value).filter(|_| is_number);
            for (name, option) in options {
                // php2rs_compatibility_tools::curl refuses multipart/form-data
                if name == "CURLOPT_POSTFIELDS" && MULTIPART.contains(kind) {
                    continue;
                }
                let is = answer(*option, value);
                let should = number.as_ref().map_or_else(
                    || {
                        let recorded = answers[*kind].clone();
                        if cfg!(windows) {
                            on_windows(name, *option, kind, recorded)
                        } else {
                            recorded
                        }
                    },
                    |number| answer(*option, number),
                );
                if is != should {
                    wrong.push(format!("{name} {kind}: {is}, PHP: {should}"));
                }
            }
        }
    }
    remove_hsts_caches();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
