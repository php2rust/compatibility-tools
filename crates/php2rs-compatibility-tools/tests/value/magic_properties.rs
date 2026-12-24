//! `PhpObject::try_property()`: a property read as Twig's `getAttribute()`
//! does it (`isset($object->$name) ? $object->$name : null`), with magic
//! `__isset()`/`__get()` that answer or throw, recorded from PHP 8.4.27
//! (`tests/data/magic_properties.json`,
//! `oracle/recorders/php_value_magic_properties.php`).
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use php2rs_compatibility_tools::value::object::StdClass;
use php2rs_compatibility_tools::value::{Key, PhpArray, PhpObject, Thrown, Value};
use rstest::rstest;
use serde_json::{Value as Json, json};

fn s(text: &str) -> Value {
    Value::from(text)
}

/// `Magic`: the public `$declared` and `$nothing` (null), and
/// `__isset()`/`__get()` over `['magic' => 'magic', 'null' => null]`.
#[derive(Debug)]
struct Magic;

impl PhpObject for Magic {
    fn class(&self) -> &'static str {
        "Magic"
    }

    fn properties(&self) -> PhpArray {
        let mut properties = PhpArray::new();
        properties.insert("declared", s("declared"));
        properties.insert("nothing", Value::Null);
        properties
    }

    fn try_property(&self, name: &[u8]) -> Result<Option<Value>, Thrown> {
        Ok(match name {
            b"declared" => Some(s("declared")),
            b"magic" => Some(s("magic")),
            b"null" => Some(Value::Null),
            _ => None,
        })
    }
}

/// `IssetThrows`: `__isset()` throws.
#[derive(Debug)]
struct IssetThrows;

impl PhpObject for IssetThrows {
    fn class(&self) -> &'static str {
        "IssetThrows"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn try_property(&self, _name: &[u8]) -> Result<Option<Value>, Thrown> {
        Err(Thrown::new("Exception", "Hey! Don't try to isset me!", 0))
    }
}

/// `GetThrows`: `__isset()` answers true, `__get()` throws.
#[derive(Debug)]
struct GetThrows;

impl PhpObject for GetThrows {
    fn class(&self) -> &'static str {
        "GetThrows"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn try_property(&self, name: &[u8]) -> Result<Option<Value>, Thrown> {
        Err(Thrown::new(
            "LogicException",
            format!("No \"{}\" here.", String::from_utf8_lossy(name)),
            0,
        ))
    }
}

/// The recorder's outcome: `['set', isset, value]` or `['thrown', class,
/// message]`.
fn outcome(object: &dyn PhpObject, name: &str) -> Json {
    match object.try_property(name.as_bytes()) {
        Ok(None) => json!(["set", false, null]),
        Ok(Some(Value::Null)) => json!(["set", true, null]),
        Ok(Some(Value::String(v))) => json!(["set", true, v.to_string_lossy()]),
        Ok(Some(other)) => panic!("not recorded: {other:?}"),
        Err(e) => json!(["thrown", e.class, e.message.to_string_lossy()]),
    }
}

#[rstest]
#[case::magic("Magic")]
#[case::isset_throws("IssetThrows")]
#[case::get_throws("GetThrows")]
fn property_reads_as_in_php(#[case] class: &str) {
    let cases: Vec<(String, String, Json)> =
        serde_json::from_str(include_str!("data/magic_properties.json")).unwrap();
    let object: &dyn PhpObject = match class {
        "Magic" => &Magic,
        "IssetThrows" => &IssetThrows,
        _ => &GetThrows,
    };
    for (_, name, expected) in cases.iter().filter(|(c, _, _)| c == class) {
        assert_eq!(outcome(object, name), *expected, "{class}->{name}");
    }
}

/// An object that does not override it reads through
/// [`PhpObject::property`], which cannot throw.
#[test]
fn try_property_defaults_to_property() {
    let mut properties = PhpArray::new();
    properties.insert(Key::from_bytes(b"a"), s("A"));
    let object = StdClass::from_array(properties);

    assert_eq!(object.try_property(b"a").unwrap(), Some(s("A")));
    assert_eq!(object.try_property(b"b").unwrap(), None);
}
