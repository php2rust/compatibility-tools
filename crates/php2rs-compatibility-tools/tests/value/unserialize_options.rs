//! `unserialize()` with its options (`allowed_classes` true or a list,
//! `max_depth`), `unserialize_callback_func`, an autoloader that throws,
//! constructors that throw (typed properties, `__wakeup()`), and PHP's
//! warnings with their offsets, against PHP 8.4.27's results recorded by
//! `oracle/recorders/php_value_unserialize_options.php`
//! (`scripts/record.sh value-unserialize-options`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![expect(
    clippy::disallowed_types,
    reason = "a class table's constructor is a shared closure that returns a shared object"
)]

use std::cell::RefCell;
use std::sync::Arc;

use php2rs_compatibility_tools::value::array::Key;
use php2rs_compatibility_tools::value::constants::Registry;
use php2rs_compatibility_tools::value::object::{EnumCase, GenericObject};
use php2rs_compatibility_tools::value::serialize::{
    Classes, Unfinished, Unserializer, declare_class,
};
use php2rs_compatibility_tools::value::{
    PhpArray, PhpObject, Thrown, Value, base64, error_handler, php_array,
};
use rstest::rstest;
use serde_json::{Value as Json, json};

const DATA: &str = include_str!("data/unserialize_options.json");

/// The recorder's classes, by name: `Known` (two defaults), `Typed`
/// (`string $s`, `?Known $known`) and `Wakes` (`__wakeup()` throws unless
/// `ok`).
fn define(classes: &mut Classes, class: &str) {
    match class {
        "Known" => {
            classes
                .allow_with_defaults("Known", php_array!["a" => "default a", "b" => "default b"]);
        }
        "Typed" => {
            classes.allow_with_try(
                "Typed",
                Arc::new(|properties: PhpArray| {
                    let mut object = php_array!["s" => "", "known" => Value::Null];
                    for (key, value) in properties.iter() {
                        let name = String::from_utf8_lossy(&key_bytes(key)).into_owned();
                        let refused = match (name.as_str(), value) {
                            ("s", Value::Bool(true)) => Some(("true", "string")),
                            ("known", Value::Object(o)) if o.class() != "Known" => {
                                Some((o.class(), "?Known"))
                            }
                            _ => None,
                        };
                        if let Some((given, declared)) = refused {
                            return Err(Thrown::new(
                                "TypeError",
                                format!(
                                    "Cannot assign {given} to property Typed::${name} of type {declared}"
                                ),
                                0,
                            ));
                        }
                        object.insert(key.clone(), value.clone());
                    }
                    Ok(Arc::new(GenericObject::new("Typed", object)) as _)
                }),
            );
        }
        "Wakes" => {
            classes.allow_with_try(
                "Wakes",
                Arc::new(|properties: PhpArray| {
                    let mut object = php_array!["ok" => false];
                    for (key, value) in properties.iter() {
                        object.insert(key.clone(), value.clone());
                    }
                    if object.get(&"ok".into()) != Some(&Value::Bool(true)) {
                        return Err(Thrown::new(
                            "BadMethodCallException",
                            "Cannot unserialize Wakes",
                            0,
                        ));
                    }
                    Ok(Arc::new(GenericObject::new("Wakes", object)) as _)
                }),
            );
        }
        _ => {}
    }
}

/// A key's bytes, as `strval()` gives them.
fn key_bytes(key: &Key) -> Vec<u8> {
    match key {
        Key::Int(i) => i.to_string().into_bytes(),
        Key::Str(s) => s.as_bytes().to_vec(),
    }
}

/// What the recorder describes: a value as `[type, ...]`.
fn describe(value: &Value, deep: bool) -> Json {
    if deep {
        let mut depth = 0;
        let mut value = value.clone();
        loop {
            let members = match &value {
                Value::Array(a) => a.clone(),
                Value::Object(o) => o.properties(),
                _ => break,
            };
            depth += 1;
            value = members
                .iter()
                .next()
                .map_or(Value::Null, |(_, v)| v.clone());
        }
        return json!(["depth", depth]);
    }
    match value {
        Value::Null => json!(["null"]),
        Value::Bool(b) => json!(["bool", b]),
        Value::Int(i) => json!(["int", i]),
        Value::Float(f) if f.is_finite() => json!(["float", f]),
        Value::Float(f) if f.is_nan() => json!(["float", "NAN"]),
        Value::Float(f) => json!(["float", if *f > 0.0 { "INF" } else { "-INF" }]),
        Value::String(s) => json!(["string", base64::encode(s.as_bytes())]),
        Value::Array(a) => json!([
            "array",
            a.iter()
                .map(|(k, v)| json!([String::from_utf8_lossy(&key_bytes(k)), describe(v, false)]))
                .collect::<Vec<_>>()
        ]),
        Value::Object(o) => {
            if let Some(case) = o.downcast_ref::<EnumCase>() {
                return json!(["enum", case.class(), case.name()]);
            }
            json!([
                "object",
                o.class(),
                o.properties()
                    .iter()
                    .map(|(k, v)| json!([base64::encode(&key_bytes(k)), describe(v, false)]))
                    .collect::<Vec<_>>()
            ])
        }
        Value::Resource(_) => json!(["resource"]),
    }
}

/// `['self', class, true]` when the property `name` of the object (or the
/// first element of that array) stands for the object itself.
fn found_again(value: &Value, name: &str) -> Json {
    let Value::Object(object) = value else {
        return json!(["not an object"]);
    };
    let inner = match object.properties().get(&name.into()).cloned() {
        Some(Value::Array(array)) => array.iter().next().map(|(_, v)| v.clone()),
        other => other,
    };
    let same = matches!(&inner, Some(Value::Object(o))
        if o.downcast_ref::<Unfinished>().is_some() && o.class() == object.class());
    json!(["self", object.class(), same])
}

/// The input of a case: recorded, or built from its nesting.
fn input(case: &Json) -> Vec<u8> {
    if let Some(data) = case["data"].as_str() {
        return base64::decode_strict(data.as_bytes()).unwrap();
    }
    let nest = case["nest"].as_array().unwrap();
    let depth = usize::try_from(nest[2].as_u64().unwrap()).unwrap();
    let mut out = nest[0].as_str().unwrap().repeat(depth);
    out.push_str(nest[3].as_str().unwrap());
    out.push_str(&nest[1].as_str().unwrap().repeat(depth));
    out.into_bytes()
}

#[test]
fn unserialize_matches_php_with_its_options() {
    let document: Json = serde_json::from_str(DATA).unwrap();
    let mut constants = Registry::with_core();
    constants.define_enum("Suit", vec![EnumCase::new("Suit", "Hearts", None)]);
    let cases = document["cases"].as_array().unwrap();
    assert!(cases.len() > 100);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let data = input(case);

        let mut classes = Classes::new();
        let allow_all = case["allowed"] == json!(true);
        for class in ["Known", "Typed", "Wakes"] {
            let listed = case["allowed"].as_array().is_some_and(|list| {
                list.iter()
                    .any(|c| c.as_str().unwrap().eq_ignore_ascii_case(class))
            });
            if allow_all || listed {
                define(&mut classes, class);
            }
        }

        let autoloaded = RefCell::new(Vec::new());
        let called = RefCell::new(Vec::new());
        let autoload_throws = case["autoload_throws"] == json!(true);
        let autoload = |class: &str| {
            autoloaded.borrow_mut().push(class.to_owned());
            if autoload_throws {
                return Err(Thrown::new(
                    "LogicException",
                    "Autoloading is not allowed.",
                    0,
                ));
            }
            Ok(())
        };
        let callback = |class: &str| {
            called.borrow_mut().push(class.to_owned());
            if case["callback"] == json!("Callback::throws") {
                return Err(Thrown::new(
                    "InvalidArgumentException",
                    format!("Message class \"{class}\" not found during decoding."),
                    0,
                ));
            }
            Ok(())
        };

        let mut unserializer = Unserializer::new(&classes, &constants).autoload(&autoload);
        if allow_all {
            unserializer = unserializer.allow_all();
        }
        if let Some(depth) = case["max_depth"].as_u64() {
            unserializer = unserializer.max_depth(usize::try_from(depth).unwrap());
        }
        if let Some(function) = case["callback"].as_str() {
            unserializer = unserializer.callback(function, &callback);
        }

        let (result, errors) = error_handler::collect(|| unserializer.unserialize(&data));
        let (result, exception) = match result {
            Ok(Some(value)) if case["self"].is_string() => (
                found_again(&value, case["self"].as_str().unwrap()),
                Json::Null,
            ),
            Ok(Some(value)) => (describe(&value, case["nest"].is_array()), Json::Null),
            Ok(None) => (json!(["bool", false]), Json::Null),
            Err(thrown) => (
                Json::Null,
                json!([thrown.class, thrown.message.to_string()]),
            ),
        };
        let warnings: Vec<Json> = errors
            .iter()
            .map(|e| json!([e.level.constant(), e.message.to_string()]))
            .collect();

        assert_eq!(result, case["result"], "{name}: result");
        assert_eq!(json!(warnings), case["warnings"], "{name}: warnings");
        assert_eq!(exception, case["exception"], "{name}: exception");
        assert_eq!(
            json!(*autoloaded.borrow()),
            case["autoloaded"],
            "{name}: autoloaded"
        );
        assert_eq!(
            json!(*called.borrow()),
            case["callback_calls"],
            "{name}: callback calls"
        );
    }
}

/// A class that another crate declares is found as with PHP's autoloader:
/// only where all classes are allowed.
#[rstest]
#[case::all_classes(true, "Declared\\ByACrate")]
#[case::a_list_without_it(false, "__PHP_Incomplete_Class")]
fn a_declared_class_is_found(#[case] allow_all: bool, #[case] expected: &str) {
    declare_class(
        "Declared\\ByACrate",
        Arc::new(|properties| {
            Ok(Arc::new(GenericObject::new(
                "Declared\\ByACrate",
                properties,
            )))
        }),
    );
    let (classes, constants) = (Classes::new(), Registry::empty());
    let mut reader = Unserializer::new(&classes, &constants);
    if allow_all {
        reader = reader.allow_all();
    }
    let value = reader.unserialize(b"O:17:\"declared\\ByACrate\":0:{}");
    let Ok(Some(Value::Object(object))) = value else {
        panic!("no object");
    };
    assert_eq!(object.class(), expected);
}
