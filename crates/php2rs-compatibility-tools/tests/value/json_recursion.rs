//! `json_encode()` of values with reference cycles against PHP 8.4.27's
//! answers recorded by `oracle/recorders/php_value_json_recursion.php`
//! (`scripts/record.sh value-json-recursion`). The values are built here
//! under the recorder's names; a cycle leaks its objects, as nothing
//! collects it.
//!
//! Upstream: none

#![expect(clippy::expect_used, reason = "test code; a panic is a test failure")]

use std::sync::{OnceLock, Weak};

use php2rs_compatibility_tools::value::json::{EncodeFailure, JsonError, encode};
use php2rs_compatibility_tools::value::object::StdClass;
use php2rs_compatibility_tools::value::{
    Object, PhpArray, PhpObject, PhpString, Thrown, Value, php_array, vectors,
};

/// The recorder's `Serializes`: `jsonSerialize()` returns what `returns`
/// makes of the object.
#[derive(Debug)]
struct Serializes {
    this: OnceLock<Weak<dyn PhpObject>>,
    returns: fn(Value) -> Value,
}

impl Serializes {
    fn object(returns: fn(Value) -> Value) -> Value {
        let value = Value::new_object(Self {
            this: OnceLock::new(),
            returns,
        });
        let object = object(&value);
        object
            .downcast_ref::<Self>()
            .expect("the new object")
            .this
            .set(Object::downgrade(object))
            .expect("not set yet");
        value
    }
}

impl PhpObject for Serializes {
    fn class(&self) -> &'static str {
        "Serializes"
    }

    fn properties(&self) -> PhpArray {
        php_array!["n" => 1]
    }

    fn json_serialize(&self) -> Option<Result<Value, Thrown>> {
        let this = self.this.get()?.upgrade()?;
        Some(Ok((self.returns)(Value::Object(this))))
    }
}

fn object(value: &Value) -> &Object {
    value.as_object().expect("an object")
}

/// `$object->$name = $value`.
fn set(on: &Value, name: &str, value: Value) {
    object(on)
        .property_store()
        .expect("a stdClass")
        .set(name, value);
}

fn itself() -> Value {
    let value = StdClass::object(PhpArray::new());
    set(&value, "recursion", value.clone());
    value
}

fn list(values: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(PhpArray::list(values))
}

fn invalid() -> Value {
    Value::String(PhpString::from(vec![0xff]))
}

fn mutual() -> (Value, Value) {
    let a = StdClass::object(php_array!["name" => "a"]);
    let b = StdClass::object(php_array!["name" => "b"]);
    set(&b, "a", a.clone());
    set(&a, "b", b.clone());
    (a, b)
}

fn value(name: &str) -> Value {
    match name {
        "self" => itself(),
        "self in array" => list([itself(), Value::string("after")]),
        "object in its array" => {
            let value = StdClass::object(php_array!["a" => 1]);
            set(
                &value,
                "list",
                list([Value::Int(1), value.clone(), Value::Int(2)]),
            );
            value
        }
        "mutual" => mutual().0,
        "mutual from the other" => {
            let (a, b) = mutual();
            list([b, a])
        }
        "shared, not a cycle" => {
            let shared = StdClass::object(php_array!["v" => 1]);
            let holder = StdClass::object(PhpArray::new());
            set(&holder, "s", shared.clone());
            list([shared.clone(), shared, holder])
        }
        "invalid utf-8 before" => list([invalid(), itself()]),
        "invalid utf-8 after" => list([itself(), invalid()]),
        "inf before" => list([Value::Float(f64::INFINITY), itself()]),
        "inf after" => list([itself(), Value::Float(f64::INFINITY)]),
        "returns itself" => Serializes::object(|this| this),
        "returns itself twice" => {
            let value = Serializes::object(|this| this);
            list([value.clone(), value])
        }
        "returns itself in an array" => Serializes::object(|this| list([this])),
        "returns a cycle" => Serializes::object(|_| itself()),
        other => panic!("no value {other}"),
    }
}

#[test]
fn recursion_matches_php() -> Result<(), vectors::Error> {
    let data: serde_json::Value = serde_json::from_str(include_str!("data/json_recursion.json"))?;
    let cases = data["encode"].as_array().ok_or("encode")?;
    assert_eq!(14 * 6 * 5, cases.len());
    for case in cases {
        let name = case[0].as_str().ok_or("name")?;
        let flags = case[1].as_i64().ok_or("flags")?;
        let depth = usize::try_from(case[2].as_i64().ok_or("depth")?)?;
        let expected = &case[3];
        let got = encode(&value(name), flags, depth);
        let same = match (expected[0].as_str().ok_or("kind")?, &got) {
            ("json", Ok(encoded)) => {
                encoded.json.as_deref().map(str::as_bytes)
                    == Some(&vectors::base64(expected[1].as_str().ok_or("text")?)?[..])
                    && encoded.error.map(JsonError::code)
                        == expected[2].as_i64().filter(|&code| code != 0)
            }
            ("false", Ok(encoded)) => {
                encoded.json.is_none()
                    && encoded
                        .error
                        .is_some_and(|e| expected[1] == e.code() && expected[2] == e.message())
            }
            ("throws", Err(EncodeFailure::Json { error, previous })) => {
                expected[1] == "JsonException"
                    && expected[2] == error.code()
                    && expected[3] == error.message()
                    && previous.is_none()
            }
            _ => false,
        };
        assert!(
            same,
            "{name}, flags {flags}, depth {depth}: PHP {expected}, Rust {got:?}"
        );
    }
    Ok(())
}
