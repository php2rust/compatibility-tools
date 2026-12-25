//! `serialize()` of values holding one object more than once, against PHP
//! 8.4.27's output recorded by `oracle/recorders/php_value_serialize_refs.php`
//! (`scripts/record.sh value-serialize-refs`): the second occurrence is
//! `r:N;`, N the slot of the first, counting every value written; and
//! `unserialize()` of that output, written again, gives it back (an `r:N;`
//! read takes a slot, as one written does); and an object of a class that
//! does not exist, written with the class name it was read with.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![expect(
    clippy::disallowed_types,
    reason = "a class constructor for unserialize() is an Arc, as Classes takes it"
)]

use std::sync::Arc;

use php2rs_compatibility_tools::value::constants::Registry;
use php2rs_compatibility_tools::value::object::{EnumCase, GenericObject, StdClass};
use php2rs_compatibility_tools::value::serialize::{Classes, Unserializer, serialize, unserialize};
use php2rs_compatibility_tools::value::{
    Object, PhpArray, PhpObject, PhpString, Value, base64, php_array,
};
use serde_json::Value as Json;

/// The recorder's `Legacy implements Serializable`: its payload is its
/// value.
#[derive(Debug)]
struct Legacy(&'static str);

impl PhpObject for Legacy {
    fn class(&self) -> &'static str {
        "Legacy"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn serializable(&self) -> Option<PhpString> {
        Some(PhpString::from(self.0))
    }
}

/// The recorder's `Magic`: `__serialize()` gives its array,
/// `__unserialize()` takes it.
#[derive(Debug)]
struct Magic(PhpArray);

impl PhpObject for Magic {
    fn class(&self) -> &'static str {
        "Magic"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn magic_serialize(&self) -> Option<PhpArray> {
        Some(self.0.clone())
    }
}

fn obj(properties: PhpArray) -> Value {
    StdClass::object(properties)
}

fn list(values: impl IntoIterator<Item = Value>) -> Value {
    Value::Array(PhpArray::list(values))
}

fn case(name: &str) -> Value {
    Value::new_object(EnumCase::new("Suit", name, None))
}

/// The values the recorder serializes, by case name.
fn value(name: &str) -> Value {
    match name {
        "list_twice" => {
            let o = obj(php_array!["a" => 1]);
            list([o.clone(), o])
        }
        "property_twice" => {
            let o = obj(php_array!["a" => 1]);
            obj(php_array!["x" => o.clone(), "y" => o])
        }
        "after_scalars_and_arrays" => {
            // [1, [2, [3, 'x']], 'k' => $o, null, ['in' => $o], 2.5, $o]
            let o = obj(PhpArray::new());
            let mut array = PhpArray::new();
            array.insert(0, Value::from(1));
            array.insert(
                1,
                list([Value::from(2), list([Value::from(3), Value::from("x")])]),
            );
            array.insert("k", o.clone());
            array.insert(2, Value::Null);
            array.insert(3, Value::Array(php_array!["in" => o.clone()]));
            array.insert(4, Value::from(2.5));
            array.insert(5, o);
            Value::Array(array)
        }
        "distinct_equal_objects" => list([obj(php_array!["a" => 1]), obj(php_array!["a" => 1])]),
        "array_twice" => {
            let a = Value::Array(php_array!["x" => 1]);
            list([a.clone(), a, obj(PhpArray::new())])
        }
        "nested_object_then_outer" => {
            let inner = obj(php_array!["v" => "w"]);
            let outer = obj(php_array!["inner" => inner.clone()]);
            list([outer.clone(), inner, outer])
        }
        // Two separate Rust values of one case: a case is one object in PHP.
        "enum_twice" => list([
            case("Hearts"),
            case("Hearts"),
            case("Spades"),
            obj(PhpArray::new()),
        ]),
        "declared_class" => {
            let x = obj(PhpArray::new());
            let p = Value::new_object(GenericObject::new(
                "Point",
                php_array!["x" => x.clone(), "y" => Value::Null],
            ));
            list([p.clone(), x, p])
        }
        "top_level_object" => {
            let o = obj(php_array!["n" => 1]);
            obj(php_array![
                "first" => o.clone(),
                "list" => list([o.clone(), list([o])]),
            ])
        }
        "back_reference_takes_a_slot" => {
            let o = obj(php_array!["o" => 1]);
            let p = obj(php_array!["p" => 2]);
            list([o.clone(), o, p.clone(), p])
        }
        "serializable_twice" => {
            let l = Value::new_object(Legacy("15.98"));
            list([
                obj(php_array!["v" => l.clone()]),
                l,
                Value::new_object(Legacy("")),
            ])
        }
        "magic_serialize" => {
            let o = obj(php_array!["m" => 1]);
            let mut data = PhpArray::new();
            data.insert(0, Value::from("x"));
            data.insert("k", o.clone());
            data.insert(5, Value::Bool(true));
            data.insert(7, list([o.clone()]));
            list([
                Value::new_object(Magic(data)),
                o,
                Value::new_object(Magic(PhpArray::new())),
            ])
        }
        other => panic!("no Rust value for the case {other}"),
    }
}

#[test]
fn serialize_writes_back_references_as_php() {
    let data: Json = serde_json::from_str(include_str!("data/serialize_refs.json")).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(12, cases.len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let expected =
            base64::decode_strict(case["serialized"].as_str().unwrap().as_bytes()).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&expected),
            serialize(&value(name)).to_string_lossy(),
            "{name}"
        );
    }
}

#[test]
fn unserialize_reads_back_references_as_php() {
    let data: Json = serde_json::from_str(include_str!("data/serialize_refs.json")).unwrap();
    let mut classes = Classes::new();
    classes.allow("stdClass").allow("Point").allow_with(
        "Magic",
        Arc::new(|data: PhpArray| -> Object { Arc::new(Magic(data)) }),
    );
    let mut constants = Registry::with_core();
    constants.define_enum(
        "Suit",
        vec![
            EnumCase::new("Suit", "Hearts", None),
            EnumCase::new("Suit", "Spades", None),
        ],
    );
    let unserializer = Unserializer::new(&classes, &constants);
    let mut compared = 0;
    for case in data["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        // No class here reads a `Serializable` payload (see the module)
        if name == "serializable_twice" {
            continue;
        }
        let decode =
            |key: &str| base64::decode_strict(case[key].as_str().unwrap().as_bytes()).unwrap();
        let read = unserializer.unserialize(&decode("serialized")).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&decode("reread")),
            serialize(&read.expect(name)).to_string_lossy(),
            "{name}"
        );
        compared += 1;
    }
    assert_eq!(11, compared);
}

#[test]
fn serialize_writes_incomplete_objects_as_php() {
    let data: Json = serde_json::from_str(include_str!("data/serialize_refs.json")).unwrap();
    let cases = data["incomplete"].as_array().unwrap();
    assert_eq!(4, cases.len());
    let mut classes = Classes::new();
    classes.allow("stdClass");
    let constants = Registry::with_core();
    for case in cases {
        let decode =
            |key: &str| base64::decode_strict(case[key].as_str().unwrap().as_bytes()).unwrap();
        let data = decode("data");
        let read = unserialize(&data, &classes, &constants).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&decode("serialized")),
            serialize(&read).to_string_lossy(),
            "{}",
            String::from_utf8_lossy(&data)
        );
    }
}
