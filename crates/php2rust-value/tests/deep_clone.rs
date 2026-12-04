//! var-exporter's `DeepCloner` against PHP 8.4.27's answers recorded by
//! `oracle/recorders/php_value_deep_clone.php` (`scripts/record.sh
//! value-deep-clone`): `isStaticValue()`, the copy, new instances for
//! copied objects, shared objects kept shared, and the message for values
//! that cannot be copied.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rust_value::deep_clone::{deep_clone, is_static};
use php2rust_value::object::{
    ArrayIterator, ArrayObject, Closure, EnumCase, GenericObject, StdClass,
};
use php2rust_value::stream::{fclose, fopen};
use php2rust_value::value::{Object, same_object};
use php2rust_value::{PhpArray, Value, serialize};
use serde_json::Value as Json;

fn array(pairs: &[(&str, Value)]) -> PhpArray {
    let mut a = PhpArray::new();
    for (k, v) in pairs {
        a.insert(*k, v.clone());
    }
    a
}

fn list(values: &[Value]) -> Value {
    let mut a = PhpArray::new();
    for v in values {
        a.push(v.clone()).unwrap();
    }
    Value::Array(a)
}

fn hearts() -> Value {
    Value::Object(EnumCase::new("Suit", "Hearts", None).object())
}

fn memory() -> Value {
    Value::Resource(fopen(b"php://memory", b"r").unwrap().unwrap())
}

fn case(name: &str) -> Value {
    match name {
        "int" => Value::Int(1),
        "float" => Value::Float(1.5),
        "string" => Value::from("a:b"),
        "null" => Value::Null,
        "true" => Value::Bool(true),
        "array" => list(&[
            Value::Int(1),
            Value::from("x"),
            list(&[Value::Int(2), Value::Int(3)]),
        ]),
        "enum" => hearts(),
        "array_of_enums" => Value::Array(array(&[
            ("h", hearts()),
            (
                "s",
                Value::Object(EnumCase::new("Suit", "Spades", None).object()),
            ),
        ])),
        "std" => StdClass::object(array(&[
            ("a", Value::Int(1)),
            ("b", list(&[Value::Int(1), Value::Int(2)])),
        ])),
        "std_nested" => StdClass::object(array(&[(
            "child",
            StdClass::object(array(&[("n", Value::from("v"))])),
        )])),
        "shared" => {
            let shared = StdClass::object(array(&[("a", Value::Int(1))]));
            list(&[shared.clone(), shared])
        }
        "array_object" => Value::new_object(ArrayObject::new(array(&[]).tap_list(&[1, 2]))),
        "array_iterator" => {
            Value::new_object(ArrayIterator::new(array(&[("k", Value::from("v"))])))
        }
        "point" => Value::new_object(GenericObject::new(
            "Point",
            array(&[("x", Value::Int(1)), ("y", Value::Int(2))]),
        )),
        "resource" => memory(),
        "closed_resource" => {
            let value = memory();
            if let Value::Resource(r) = &value {
                fclose(r).unwrap();
            }
            value
        }
        "closure" => Closure::object(|_| Value::Null),
        other => panic!("no case {other}"),
    }
}

trait TapList {
    fn tap_list(self, values: &[i64]) -> Self;
}

impl TapList for PhpArray {
    fn tap_list(mut self, values: &[i64]) -> Self {
        for v in values {
            self.push(Value::Int(*v)).unwrap();
        }
        self
    }
}

fn first_object(value: &Value) -> Option<Object> {
    match value {
        Value::Object(o) => Some(o.clone()),
        Value::Array(a) => a.iter().find_map(|(_, v)| first_object(v)),
        _ => None,
    }
}

#[test]
fn deep_clone_matches_php() {
    let data: Json =
        serde_json::from_str(include_str!("data/deep_clone.json")).expect("deep_clone.json");
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 17);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let value = case(name);
        let result = deep_clone(&value);
        if let Some(error) = c.get("error") {
            let err = result.expect_err(name);
            assert_eq!(
                err.to_string(),
                error["message"].as_str().unwrap(),
                "{name}"
            );
            continue;
        }
        let copy = result.unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(is_static(&value), c["static"].as_bool().unwrap(), "{name}");
        let serialized = serialize::serialize(&copy);
        assert!(c["same_serialized"].as_bool().unwrap(), "{name}");
        assert_eq!(serialized, serialize::serialize(&value), "{name}");
        // This crate's serialize() writes a repeated object again instead
        // of PHP's `r:` back-reference (`still_shared` below checks that the
        // copy keeps the two references to one object), and writes
        // ArrayObject and ArrayIterator as their storage instead of their
        // `__serialize()` array; for those the copy is compared with the
        // original above.
        if !["shared", "array_object", "array_iterator"].contains(&name) {
            assert_eq!(
                serialized.as_bytes(),
                c["serialized"].as_str().unwrap().as_bytes(),
                "{name}"
            );
        }
        if let Some(new_instance) = c.get("new_instance").and_then(Json::as_bool) {
            let (a, b) = (first_object(&value).unwrap(), first_object(&copy).unwrap());
            assert_eq!(!same_object(&a, &b), new_instance, "{name}");
        }
        if let Some(still_shared) = c.get("still_shared").and_then(Json::as_bool) {
            let Value::Array(copied) = &copy else {
                panic!("{name}")
            };
            let objects: Vec<_> = copied.iter().filter_map(|(_, v)| first_object(v)).collect();
            assert_eq!(
                same_object(&objects[0], &objects[1]),
                still_shared,
                "{name}"
            );
        }
    }
}
