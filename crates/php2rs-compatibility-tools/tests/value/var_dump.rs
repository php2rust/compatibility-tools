//! `var_dump()` against PHP 8.4.27's output recorded by
//! `oracle/recorders/php_value_var_dump.php` (`scripts/record.sh
//! value-var-dump`): scalars, floats, byte strings, nested arrays and
//! objects, one or more arguments.
//!
//! Upstream: none
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(
    clippy::disallowed_types,
    reason = "an object that holds itself needs a weak reference"
)]

use std::collections::HashMap;
use std::fmt::Write as _;
use std::slice;
use std::sync::{Arc, Weak};

use php2rs_compatibility_tools::value::date_interval::DateInterval;
use php2rs_compatibility_tools::value::datetime::{DateTimeImmutable, Fields, TimeZone};
use php2rs_compatibility_tools::value::hash_context::HashContext;
use php2rs_compatibility_tools::value::object::{
    ArrayIterator, ArrayObject, Closure, EnumCase, GenericObject, StdClass,
};
use php2rs_compatibility_tools::value::spl::{SplDoublyLinkedList, SplObjectStorage, WeakMap};
use php2rs_compatibility_tools::value::value::{Object, PhpObject, new_object};
use php2rs_compatibility_tools::value::var_dump::{Unsupported, var_dump};
use php2rs_compatibility_tools::value::{Key, PhpArray, Value, vectors};
use serde_json::Value as Json;

#[test]
fn var_dump_matches_php() {
    let data: Json = serde_json::from_str(include_str!("data/var_dump.json")).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert!(cases.len() > 40);
    for case in cases {
        let args: Vec<Value> = case["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| vectors::decode(a).unwrap())
            .collect();
        let expected = vectors::base64(case["out"].as_str().unwrap()).unwrap();
        let got = var_dump(&args).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&got),
            String::from_utf8_lossy(&expected),
            "var_dump({args:?})"
        );
        assert_eq!(got, expected);
    }
}

fn array<const N: usize>(pairs: [(&str, Value); N]) -> PhpArray {
    PhpArray::from_iter(pairs.map(|(name, value)| (Key::from(name), value)))
}

fn object(class: &str, properties: PhpArray) -> Value {
    Value::new_object(GenericObject::new(class, properties))
}

#[derive(Debug)]
struct WithDebugInfo;

impl PhpObject for WithDebugInfo {
    fn class(&self) -> &'static str {
        "WithDebugInfo"
    }

    fn properties(&self) -> PhpArray {
        array([("\0WithDebugInfo\0x", 1.into())])
    }

    fn debug_info(&self) -> Option<PhpArray> {
        let mut info = array([
            ("z", 1.into()),
            ("\0WithDebugInfo\0p", 2.into()),
            ("\0*\0q", 3.into()),
        ]);
        info.insert(5, 6.into());
        Some(info)
    }
}

/// `$loop->self = $loop; $loop->list = [$loop, $one, $one];`
#[derive(Debug)]
struct Loop {
    this: Weak<Self>,
    one: Object,
}

impl PhpObject for Loop {
    fn class(&self) -> &'static str {
        "stdClass"
    }

    fn properties(&self) -> PhpArray {
        let this = || Value::Object(self.this.upgrade().unwrap());
        let one = || Value::Object(self.one.clone());
        array([
            ("self", this()),
            ("list", Value::Array(PhpArray::list([this(), one(), one()]))),
        ])
    }
}

/// The text with the numbers of the objects replaced by their order.
fn renumbered(text: &str) -> String {
    let mut seen = HashMap::new();
    let mut parts = text.split(")#");
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (number, rest) = part.split_once(' ').unwrap();
        let next = seen.len() + 1;
        let order = *seen.entry(number.to_owned()).or_insert(next);
        write!(out, ")#{order} {rest}").unwrap();
    }
    out
}

fn objects() -> Vec<(&'static str, Value)> {
    let one = new_object(StdClass::from_array(array([("n", 1.into())])));
    let of_one = || Value::Object(one.clone());
    let hidden = [
        ("\0Hidden\0a", 1.into()),
        ("\0*\0b", Value::Array(PhpArray::list([2.into()]))),
        ("c", Value::Null),
    ];
    let mut child = array(hidden.clone());
    child.insert("\0HiddenChild\0a", "q".into());
    let mut nested = PhpArray::list([of_one(), Value::new_object(StdClass::default())]);
    nested.insert("k", Value::Array(PhpArray::list([of_one()])));
    let mut numbers = PhpArray::list([1.into()]);
    numbers.insert("a", Value::Array(PhpArray::new()));
    let storage = SplObjectStorage::default();
    storage.attach(one.clone(), "data".into());
    let list = SplDoublyLinkedList::default();
    list.push(1.into());
    list.push("b".into());
    let map = WeakMap::new();
    map.set(&one, 5.into());
    let date = DateTimeImmutable::from_fields(
        Fields {
            year: 2024,
            month: 1,
            day: 2,
            hour: 3,
            minute: 4,
            second: 5,
            microsecond: 678_000,
        },
        TimeZone::identifier("Europe/Paris").unwrap(),
    );
    vec![
        ("one", of_one()),
        ("empty", Value::new_object(StdClass::default())),
        ("nested", Value::Array(nested)),
        ("number names", StdClass::object(numbers)),
        (
            "enum",
            Value::Array(PhpArray::list([Value::new_object(EnumCase::new(
                "Suit",
                "Hearts",
                Some("H".into()),
            ))])),
        ),
        ("hidden", object("Hidden", array(hidden))),
        ("hidden child", object("HiddenChild", child)),
        (
            "debug info",
            Value::Array(PhpArray::list([Value::new_object(WithDebugInfo)])),
        ),
        (
            "loop",
            Value::Object(Arc::new_cyclic(|this| Loop {
                this: this.clone(),
                one: one.clone(),
            })),
        ),
        ("storage", Value::new_object(storage)),
        ("list", Value::new_object(list)),
        ("map", Value::new_object(map)),
        (
            "array object",
            Value::new_object(ArrayObject::new(array([("k", 1.into())]))),
        ),
        (
            "array iterator",
            Value::new_object(ArrayIterator::new(PhpArray::list([1.into()]))),
        ),
        ("date", Value::new_object(date)),
        (
            "interval",
            Value::new_object(DateInterval::new(b"P1DT2H").unwrap().unwrap()),
        ),
        ("hash", Value::new_object(HashContext::init("md5").unwrap())),
        (
            "incomplete",
            object(
                "__PHP_Incomplete_Class",
                array([
                    ("__PHP_Incomplete_Class_Name", "Foo".into()),
                    ("a", 1.into()),
                ]),
            ),
        ),
    ]
}

#[test]
fn objects_match_php() {
    let data: Json = serde_json::from_str(include_str!("data/var_dump.json")).unwrap();
    let recorded = data["objects"].as_object().unwrap();
    let objects = objects();
    assert_eq!(objects.len(), recorded.len());
    for (name, value) in &objects {
        let expected = vectors::base64(recorded[*name].as_str().unwrap()).unwrap();
        let actual = String::from_utf8(var_dump(slice::from_ref(value)).unwrap()).unwrap();
        assert_eq!(
            renumbered(&actual),
            renumbered(&String::from_utf8(expected).unwrap()),
            "{name}"
        );
    }
}

#[test]
fn a_closure_is_refused() {
    let closure = Value::new_object(Closure::new(|_| Value::Null));
    assert_eq!(
        var_dump(&[Value::Array(PhpArray::list([closure]))]),
        Err(Unsupported {
            class: "Closure".to_owned()
        })
    );
}
