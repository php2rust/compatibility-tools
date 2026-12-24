//! The SPL objects of `php2rs_compatibility_tools::value::spl` and the flags of
//! `ArrayObject` / `ArrayIterator` against PHP 8.4.27, recorded by
//! `oracle/recorders/php_value_spl.php` (`scripts/record.sh value-spl`).
//!
//! Upstream: none

use php2rs_compatibility_tools::value::object::{ArrayIterator, ArrayObject, StdClass};
use php2rs_compatibility_tools::value::spl::{SplDoublyLinkedList, SplObjectStorage, WeakMap};
use php2rs_compatibility_tools::value::value::{new_object, same_object};
use php2rs_compatibility_tools::value::{Key, Object, PhpArray, PhpObject, Value, vectors};
use serde_json::Value as Json;

/// A value as `json_encode()` wrote it (lists, maps, scalars).
fn php(json: &Json) -> Value {
    match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(n) => n
            .as_i64()
            .map_or_else(|| Value::Float(n.as_f64().unwrap_or_default()), Value::Int),
        Json::String(s) => Value::from(s.as_str()),
        Json::Array(list) => Value::Array(PhpArray::list(list.iter().map(php))),
        Json::Object(map) => Value::Array(
            map.iter()
                .map(|(k, v)| {
                    let key = match k.parse::<i64>() {
                        Ok(n) if n.to_string() == *k => Key::from(n),
                        _ => Key::from(k.as_str()),
                    };
                    (key, php(v))
                })
                .collect(),
        ),
    }
}

fn data() -> Result<Json, vectors::Error> {
    Ok(serde_json::from_str(include_str!("data/spl.json"))?)
}

fn call(object: &dyn PhpObject, method: &str, arguments: &[Value]) -> Result<Value, String> {
    object
        .call_method(method, arguments)
        .ok_or_else(|| format!("no method {method}"))?
        .map_err(|e| format!("{method} threw {e:?}"))
}

fn sample() -> PhpArray {
    let mut array = PhpArray::new();
    array.insert(0, Value::Int(2));
    array.insert("a", Value::Int(1));
    array
}

fn int(json: &Json, name: &str) -> Result<i64, vectors::Error> {
    Ok(json[name].as_i64().ok_or_else(|| name.to_owned())?)
}

/// What the recorder reads of an `ArrayObject` or `ArrayIterator`.
fn array_like(object: &dyn PhpObject, case: &Json) -> Result<Vec<(Value, Value)>, vectors::Error> {
    let mut checks = vec![
        (call(object, "getFlags", &[])?, php(&case["getFlags"])),
        (Value::Array(object.properties()), php(&case["array"])),
    ];
    if case.get("serialize").is_some() {
        checks.push((call(object, "__serialize", &[])?, php(&case["serialize"])));
        checks.push((call(object, "getArrayCopy", &[])?, php(&case["copy"])));
    }
    if case.get("iteratorClass").is_some() {
        checks.push((
            call(object, "getIteratorClass", &[])?,
            php(&case["iteratorClass"]),
        ));
    }
    Ok(checks)
}

#[test]
fn array_object_flags_match_php() -> Result<(), vectors::Error> {
    let data = data()?;
    let cases = data["array_object"].as_array().ok_or("array_object")?;
    assert_eq!(cases.len(), 8);
    let mut failures = Vec::new();
    for pair in cases.chunks(2) {
        let [made, reset] = pair else {
            return Err("cases in pairs".into());
        };
        let object = ArrayObject::with_flags(sample(), int(made, "flags")?);
        let mut checks = array_like(&object, made)?;
        call(&object, "setFlags", &[Value::Int(0)])?;
        checks.extend(array_like(&object, reset)?);
        for (rust, php) in checks {
            if rust != php {
                failures.push(format!("{made}: PHP {php:?}, Rust {rust:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
fn array_iterator_flags_match_php() -> Result<(), vectors::Error> {
    let data = data()?;
    let cases = data["array_iterator"].as_array().ok_or("array_iterator")?;
    assert_eq!(cases.len(), 4);
    let mut failures = Vec::new();
    for case in cases {
        let object = ArrayIterator::with_flags(sample(), int(case, "flags")?);
        for (rust, php) in array_like(&object, case)? {
            if rust != php {
                failures.push(format!("{case}: PHP {php:?}, Rust {rust:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

fn pairs_value(pairs: Vec<(Value, Value)>) -> Value {
    Value::Array(PhpArray::list(pairs.into_iter().map(|(k, v)| {
        Value::Array(PhpArray::list(<[Value; 2]>::from((k, v))))
    })))
}

#[test]
fn doubly_linked_list_matches_php() -> Result<(), vectors::Error> {
    let data = data()?;
    let cases = data["dllist"].as_array().ok_or("dllist")?;
    assert_eq!(cases.len(), 12);
    let mut failures = Vec::new();
    for case in cases {
        let list = SplDoublyLinkedList::new();
        for value in case["values"].as_array().ok_or("values")? {
            list.push(php(value));
        }
        call(&list, "setIteratorMode", &[Value::Int(int(case, "mode")?)])?;
        let mode = call(&list, "getIteratorMode", &[])?;
        let pairs = pairs_value(list.traverse().ok_or("traverse")??);
        let count = Value::Int(list.php_count().ok_or("count")??);
        let rust = (mode, pairs, count);
        let php = (
            php(&case["getIteratorMode"]),
            php(&case["pairs"]),
            php(&case["count"]),
        );
        if rust != php {
            failures.push(format!("{case}: PHP {php:?}, Rust {rust:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

/// An object as the recorder names it: its position in its list.
fn position(objects: &[Object], value: &Value) -> Value {
    match value {
        Value::Object(o) => objects
            .iter()
            .position(|x| same_object(x, o))
            .map_or(Value::Bool(false), |p| {
                Value::Int(i64::try_from(p).unwrap_or(i64::MAX))
            }),
        other => other.clone(),
    }
}

fn index(json: &Json) -> Result<usize, vectors::Error> {
    Ok(usize::try_from(json.as_i64().ok_or("object position")?)?)
}

#[test]
fn object_storage_matches_php() -> Result<(), vectors::Error> {
    let data = data()?;
    let cases = data["object_storage"].as_array().ok_or("object_storage")?;
    assert_eq!(cases.len(), 3);
    let objects: Vec<Object> = (0..3).map(|_| new_object(StdClass::default())).collect();
    let mut failures = Vec::new();
    for case in cases {
        let storage = SplObjectStorage::new();
        for attach in case["attach"].as_array().ok_or("attach")? {
            let object = objects.get(index(&attach[0])?).ok_or("object")?;
            storage
                .offset_set(Some(&Value::Object(object.clone())), php(&attach[1]))
                .ok_or("offsetSet")??;
        }
        let mut got = Vec::new();
        call(&storage, "rewind", &[])?;
        while call(&storage, "valid", &[])?.is_truthy() {
            got.push(Value::Array(PhpArray::list([
                call(&storage, "key", &[])?,
                position(&objects, &call(&storage, "current", &[])?),
                call(&storage, "getInfo", &[])?,
            ])));
            call(&storage, "next", &[])?;
        }
        call(&storage, "rewind", &[])?;
        let current = if call(&storage, "valid", &[])?.is_truthy() {
            position(&objects, &call(&storage, "current", &[])?)
        } else {
            Value::Null
        };
        let Value::Array(serialized) = call(&storage, "__serialize", &[])? else {
            return Err("__serialize gives an array".into());
        };
        let serialized = Value::Array(
            serialized
                .iter()
                .map(|(k, v)| {
                    let v = match v {
                        Value::Array(flat) => Value::Array(
                            flat.iter()
                                .map(|(k, v)| (k.clone(), position(&objects, v)))
                                .collect(),
                        ),
                        other => other.clone(),
                    };
                    (k.clone(), v)
                })
                .collect(),
        );
        let rust = (
            Value::Int(storage.php_count().ok_or("count")??),
            Value::Array(PhpArray::list(got)),
            current,
            serialized,
        );
        let php = (
            php(&case["count"]),
            php(&case["pairs"]),
            php(&case["current"]),
            php(&case["serialize"]),
        );
        if rust != php {
            failures.push(format!("{case}: PHP {php:?}, Rust {rust:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}

#[test]
fn weak_map_matches_php() -> Result<(), vectors::Error> {
    let data = data()?;
    let case = &data["weak_map"];
    let map = WeakMap::new();
    let a = new_object(StdClass::default());
    let b = new_object(StdClass::default());
    let a_value = Value::Object(a.clone());
    let b_value = Value::Object(b.clone());
    map.offset_set(Some(&a_value), Value::Int(123))
        .ok_or("set")??;
    map.offset_set(Some(&b_value), Value::from("b"))
        .ok_or("set")??;
    map.offset_set(Some(&a_value), Value::Int(124))
        .ok_or("set")??;
    let pairs: Vec<(Value, Value)> = map
        .traverse()
        .ok_or("traverse")??
        .into_iter()
        .map(|(k, v)| {
            let name = match &k {
                Value::Object(o) if same_object(o, &a) => "a",
                _ => "b",
            };
            (Value::from(name), v)
        })
        .collect();
    let before = Value::Int(map.php_count().ok_or("count")??);
    drop(b_value);
    drop(b);
    let after = Value::Int(map.php_count().ok_or("count")??);
    assert_eq!(
        (before, pairs_value(pairs), after),
        (
            php(&case["count"]),
            php(&case["pairs"]),
            php(&case["count_after_unset"]),
        )
    );
    Ok(())
}
