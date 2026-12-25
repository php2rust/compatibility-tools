//! `serialize()` of objects of the built-in classes that refuse it, against
//! PHP 8.4.27's output recorded by
//! `oracle/recorders/php_value_serialize_refused.php` (`scripts/record.sh
//! value-serialize-refused`): `try_serialize()` gives PHP's exception, for
//! the object itself or one inside a property, an array or the array of
//! `__serialize()`; a DOM subclass with `__serialize()` is written.
//!
//! The stand-ins are objects of the recorder's classes, with the parents
//! PHP gives them.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]

use php2rs_compatibility_tools::value::object::GenericObject;
use php2rs_compatibility_tools::value::serialize::try_serialize;
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Thrown, Value, base64, php_array};
use rstest::rstest;
use serde_json::Value as Json;

/// An object of a built-in class (or a subclass of one): `class` and the
/// classes it is an instance of.
#[derive(Debug)]
struct Builtin {
    class: &'static str,
    parents: &'static [&'static str],
    magic: Option<PhpArray>,
}

impl PhpObject for Builtin {
    fn class(&self) -> &str {
        self.class
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn instance_of(&self, class: &str) -> bool {
        self.parents.iter().any(|p| p.eq_ignore_ascii_case(class))
    }

    fn magic_serialize(&self) -> Option<PhpArray> {
        self.magic.clone()
    }
}

fn builtin(class: &'static str, parents: &'static [&'static str]) -> Value {
    Value::new_object(Builtin {
        class,
        parents,
        magic: None,
    })
}

fn file() -> Value {
    builtin("SplFileInfo", &[])
}

/// The value the recorder serializes for the case `name`.
fn value(name: &str) -> Value {
    match name {
        "closure" => builtin("Closure", &[]),
        "generator" => builtin("Generator", &["Iterator", "Traversable"]),
        "weak_map" => builtin("WeakMap", &["ArrayAccess", "Countable"]),
        "weak_reference" => builtin("WeakReference", &[]),
        "fiber" => builtin("Fiber", &[]),
        "spl_file_info" => file(),
        "spl_file_info_subclass" => builtin("MyFileInfo", &["SplFileInfo"]),
        "spl_file_object" => builtin("SplFileObject", &["SplFileInfo"]),
        "spl_temp_file_object" => builtin("SplTempFileObject", &["SplFileObject", "SplFileInfo"]),
        "directory_iterator" => builtin("DirectoryIterator", &["SplFileInfo"]),
        "reflection_class" => builtin("ReflectionClass", &["Reflector"]),
        "simple_xml_element" => builtin("SimpleXMLElement", &[]),
        "pdo" => builtin("PDO", &[]),
        "dom_document" => builtin("DOMDocument", &["DOMNode"]),
        "dom_subclass" => builtin("PlainDocument", &["DOMDocument", "DOMNode"]),
        "dom_subclass_with_methods" => Value::new_object(Builtin {
            class: "SerializedDocument",
            parents: &["DOMDocument", "DOMNode"],
            magic: Some(php_array!["v" => 1]),
        }),
        "xpath" => builtin("DOMXPath", &[]),
        "in_a_property" => Value::new_object(GenericObject::new(
            "User",
            php_array!["name" => "u", "file" => file()],
        )),
        "in_an_array" => Value::Array(PhpArray::list([
            Value::from("ok"),
            Value::Array(php_array!["f" => file()]),
        ])),
        "in_magic_serialize" => Value::new_object(Builtin {
            class: "Holder",
            parents: &[],
            magic: Some(php_array!["file" => file()]),
        }),
        "serializable" => Value::new_object(GenericObject::new(
            "User",
            php_array!["name" => "u", "file" => "f"],
        )),
        other => panic!("no Rust value for the case {other}"),
    }
}

fn recorded(name: &str) -> Json {
    let data: Json = serde_json::from_str(include_str!("data/serialize_refused.json")).unwrap();
    data["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .cloned()
        .unwrap_or_else(|| panic!("no recorded case {name}"))
}

/// What `try_serialize()` gives, in the recorder's form.
fn actual(name: &str) -> Json {
    match try_serialize(&value(name)) {
        Ok(serialized) => serde_json::json!({
            "name": name,
            "serialized": base64::encode(serialized.as_bytes()),
        }),
        Err(thrown) => serde_json::json!({
            "name": name,
            "thrown": [thrown.class, thrown.message.to_string_lossy()],
        }),
    }
}

#[rstest]
#[case::closure("closure")]
#[case::generator("generator")]
#[case::weak_map("weak_map")]
#[case::weak_reference("weak_reference")]
#[case::fiber("fiber")]
#[case::spl_file_info("spl_file_info")]
#[case::spl_file_info_subclass("spl_file_info_subclass")]
#[case::spl_file_object("spl_file_object")]
#[case::spl_temp_file_object("spl_temp_file_object")]
#[case::directory_iterator("directory_iterator")]
#[case::reflection_class("reflection_class")]
#[case::simple_xml_element("simple_xml_element")]
#[case::pdo("pdo")]
#[case::dom_document("dom_document")]
#[case::dom_subclass("dom_subclass")]
#[case::dom_subclass_with_methods("dom_subclass_with_methods")]
#[case::xpath("xpath")]
#[case::in_a_property("in_a_property")]
#[case::in_an_array("in_an_array")]
#[case::in_magic_serialize("in_magic_serialize")]
#[case::serializable("serializable")]
fn try_serialize_refuses_as_php(#[case] name: &str) {
    assert_eq!(recorded(name), actual(name));
}

#[test]
fn every_recorded_case_is_tested() {
    let data: Json = serde_json::from_str(include_str!("data/serialize_refused.json")).unwrap();
    assert_eq!(21, data["cases"].as_array().unwrap().len());
}

/// A class whose `__serialize()` throws, as Guzzle's promises do.
#[derive(Debug)]
struct Refusing;

impl PhpObject for Refusing {
    fn class(&self) -> &'static str {
        "Refusing"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn serialize_exception(&self) -> Option<Thrown> {
        let message = "Refusing should never be serialized";
        Some(Thrown::new("LogicException", message, 0))
    }
}

#[test]
fn try_serialize_passes_on_the_exception_of_magic_serialize() {
    let object = Value::new_object(Refusing);
    for value in [object.clone(), Value::Array(PhpArray::list([object]))] {
        let thrown = try_serialize(&value).unwrap_err();
        assert_eq!(
            (
                "LogicException",
                b"Refusing should never be serialized".as_slice()
            ),
            (thrown.class.as_str(), thrown.message.as_bytes())
        );
    }
}
