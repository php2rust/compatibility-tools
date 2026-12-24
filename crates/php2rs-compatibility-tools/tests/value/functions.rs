//! The array and string functions and `round()` against PHP 8.4.27
//! (`tests/data/functions.json`, `oracle/recorders/php_value_functions.php`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::sync::LazyLock;

use php2rs_compatibility_tools::value::constants::Registry;
use php2rs_compatibility_tools::value::functions::{
    array_change_key_case, array_merge, array_pop, array_slice, lcfirst, round, strtolower,
    strtoupper, ucfirst, ucwords,
};
use php2rs_compatibility_tools::value::serialize::{Classes, serialize, unserialize};
use php2rs_compatibility_tools::value::url::{bin2hex, hex2bin};
use php2rs_compatibility_tools::value::value::{new_object, spl_object_id};
use php2rs_compatibility_tools::value::{
    Key, KeyCase, PhpArray, PhpObject, PhpString, Thrown, Value, error_handler, numeric, stream,
    string,
};
use serde_json::{Value as Json, json};

static DATA: LazyLock<Json> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/functions.json")).unwrap());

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

fn float(hex: &Json) -> f64 {
    f64::from_be_bytes(bytes(hex).try_into().unwrap())
}

fn unserialized(hex: &Json) -> Value {
    unserialize(&bytes(hex), &Classes::new(), &Registry::empty()).unwrap()
}

/// An argument that is no array of the random calls.
fn argument(json: &Json) -> Value {
    match json["object"].as_str() {
        Some("Text") => Value::new_object(Recorded("Text")),
        Some(_) => Value::new_object(Recorded("stdClass")),
        None => unserialized(&json["serialized"]),
    }
}

/// An array of the random calls, built as the recorder builds it.
fn array(json: &Json) -> PhpArray {
    let mut array = unserialized(&json["array"]).as_array().unwrap().clone();
    let removed = match &json["removed"] {
        Json::Null => return array,
        Json::String(name) => Key::from(name.as_str()),
        number => Key::Int(number.as_i64().unwrap()),
    };
    array.insert(removed.clone(), Value::Int(0));
    array.remove(&removed);
    array
}

/// The recorder's `state()`.
fn state(mut array: PhpArray) -> Json {
    let written = hex(serialize(&Value::Array(array.clone())).as_bytes());
    let next = match array.push(Value::from("next")) {
        Ok(Key::Int(next)) => json!(next),
        Ok(Key::Str(next)) => panic!("{next:?}"),
        Err(error) => json!(error.to_string()),
    };
    json!({"array": written, "next": next})
}

/// The recorder's `call()`.
fn call(f: impl FnOnce() -> Result<Json, Thrown>) -> Json {
    let (result, errors) = error_handler::collect(f);
    let mut outcome = result.unwrap_or_else(|thrown| json!({"thrown": thrown.to_string()}));
    outcome["reported"] = errors
        .iter()
        .map(|error| json!([error.level.constant(), error.message.to_string_lossy()]))
        .collect();
    outcome
}

fn written(value: &Value) -> Json {
    json!({"serialized": hex(serialize(value).as_bytes())})
}

fn key_case(json: &Json) -> KeyCase {
    match json.as_i64().unwrap() {
        0 => KeyCase::Lower,
        _ => KeyCase::Upper,
    }
}

/// A list of which a key far above its length was removed, merged with an
/// empty array: see the README.
fn is_stored_as_hash(inputs: &[Json], arrays: &[PhpArray]) -> bool {
    arrays.len() == 2
        && arrays.iter().any(PhpArray::is_empty)
        && inputs.iter().zip(arrays).any(|(input, array)| {
            input["removed"] == json!(i64::MAX) && !array.is_empty() && array.is_list()
        })
}

#[test]
fn arrays() {
    let mut failures = Vec::new();
    let mut set_apart = 0;
    for case in cases("arrays") {
        let name = case[0].as_str().unwrap();
        let inputs = case[1].as_array().unwrap();
        let arrays: Vec<PhpArray> = inputs.iter().map(array).collect();
        if name == "array_merge" && is_stored_as_hash(inputs, &arrays) {
            set_apart += 1;
            continue;
        }
        let mut values: Vec<Value> = arrays.into_iter().map(Value::Array).collect();
        let arguments = &case[2];
        let got = call(|| {
            Ok(match name {
                "array_slice" => state(array_slice(
                    &values[0],
                    arguments[0].as_i64().unwrap(),
                    arguments[1].as_i64(),
                    arguments[2].as_bool().unwrap(),
                )?),
                "array_merge" => state(array_merge(&values)?),
                "array_change_key_case" => {
                    state(array_change_key_case(&values[0], key_case(&arguments[0]))?)
                }
                "array_pop" => {
                    let popped = match array_pop(&mut values[0])? {
                        Value::Array(_) => Value::from("an array"),
                        other => other,
                    };
                    let mut outcome = if let Value::Float(f) = popped {
                        json!({"float": hex(&f.to_be_bytes())})
                    } else {
                        written(&popped)
                    };
                    outcome["left"] = state(values[0].as_array().unwrap().clone());
                    outcome
                }
                name => panic!("{name}"),
            })
        });
        if got != case[3] {
            failures.push(format!("{case}: {got}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    assert!(set_apart < cases("arrays").len() / 1000, "{set_apart}");
}

#[test]
fn argument_types() {
    for case in cases("arguments") {
        let arguments: Vec<Value> = case[1].as_array().unwrap().iter().map(argument).collect();
        let mut first = arguments[0].clone();
        let got = call(|| {
            Ok(match case[0].as_str().unwrap() {
                "strtoupper" => written(&Value::String(strtoupper(&first)?)),
                "strtolower" => written(&Value::String(strtolower(&first)?)),
                "ucfirst" => written(&Value::String(ucfirst(&first)?)),
                "lcfirst" => written(&Value::String(lcfirst(&first)?)),
                "ucwords" => written(&Value::String(ucwords(&first)?)),
                "gettype" => written(&Value::from(first.gettype())),
                "is_scalar" => written(&Value::Bool(first.is_scalar())),
                "round" => json!({"float": hex(&round(&first, 1)?.to_be_bytes())}),
                "array_slice" => state(array_slice(&first, 0, None, false)?),
                "array_change_key_case" => state(array_change_key_case(&first, KeyCase::Lower)?),
                "array_merge" => state(array_merge(&arguments)?),
                "array_pop" => written(&array_pop(&mut first)?),
                name => panic!("{name}"),
            })
        });
        assert_eq!(got, case[2], "{case}");
    }
}

#[test]
fn word_separators() {
    for case in cases("ucwords") {
        let got = string::ucwords(&bytes(&case[0]), &bytes(&case[1]));
        assert_eq!(got, bytes(&case[2]), "{case}");
    }
}

#[test]
fn resource_types() {
    let resource = stream::fopen(b"php://memory", b"r").unwrap().unwrap();
    let value = Value::Resource(resource.clone());
    let types = || json!([value.gettype(), value.is_scalar()]);
    let open = types();
    assert!(stream::fclose(&resource).unwrap());
    assert_eq!(json!([open, types()]), DATA["resources"]);
}

#[test]
fn object_ids() {
    let [a, b] = [(); 2].map(|()| new_object(Recorded("stdClass")));
    assert_eq!(spl_object_id(&a), spl_object_id(&a.clone()));
    assert_ne!(spl_object_id(&a), spl_object_id(&b));
}

/// Any `$case` but `CASE_LOWER` is `CASE_UPPER`.
#[test]
fn other_key_cases() {
    let array = PhpArray::from_iter([("aB", Value::Int(1))]);
    for case in cases("case") {
        let got = call(|| Ok(state(array.change_key_case(key_case(&case[0])))));
        assert_eq!(got, case[1], "{case}");
    }
}

#[test]
fn rounds() {
    let mut failures = Vec::new();
    for case in cases("round") {
        let num = float(&case[0]);
        let precision = case[1].as_i64().unwrap();
        let expected = float(&case[2]);
        let got = numeric::round(num, precision);
        let is_same = got.to_bits() == expected.to_bits() || (got.is_nan() && expected.is_nan());
        if !is_same {
            failures.push(format!(
                "round({num:?}, {precision}): {got:?}, PHP {expected:?}"
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
    for case in cases("round_int") {
        let num = Value::Int(case[0].as_i64().unwrap());
        let got = round(&num, case[1].as_i64().unwrap()).unwrap();
        assert_eq!(got.to_bits(), float(&case[2]).to_bits(), "{case}");
    }
}
