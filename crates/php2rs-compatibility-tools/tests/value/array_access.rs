//! `ArrayObject` and `ArrayIterator` offsets against PHP 8.4.27, recorded
//! by `oracle/recorders/php_value_array_access.php` (`scripts/record.sh
//! value-array-access`): the `offsetExists()` method counts a null entry,
//! `isset()` does not; `offsetGet()` of a missing key is null.
//!
//! Upstream: none

use std::slice;

use php2rs_compatibility_tools::value::object::{ArrayIterator, ArrayObject};
use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Value, vectors};
use serde_json::Value as Json;

fn object(class: &str, array: PhpArray) -> Box<dyn PhpObject> {
    match class {
        "ArrayObject" => Box::new(ArrayObject::new(array)),
        _ => Box::new(ArrayIterator::new(array)),
    }
}

#[test]
fn offsets_match_php() -> Result<(), vectors::Error> {
    let data: Json = serde_json::from_str(include_str!("data/array_access.json"))?;
    let Value::Array(array) = vectors::decode(&data["array"])? else {
        return Err("the recorded array".into());
    };
    let cases = data["cases"].as_array().ok_or("cases")?;
    assert_eq!(cases.len(), 20);
    let mut failures = Vec::new();
    for case in cases {
        let class = case["class"].as_str().ok_or("class")?;
        let key = vectors::decode(&case["key"])?;
        let object = object(class, array.clone());
        let method = object
            .call_method("offsetExists", slice::from_ref(&key))
            .and_then(Result::ok)
            .map(|exists| exists.is_truthy());
        let isset = object.offset_exists(&key).and_then(Result::ok);
        let get = object
            .call_method("offsetGet", slice::from_ref(&key))
            .and_then(Result::ok);
        let expected = (
            case["offsetExists"].as_bool(),
            case["isset"].as_bool(),
            Some(vectors::decode(&case["offsetGet"])?),
        );
        if (method, isset, get.clone()) != expected {
            failures.push(format!(
                "{class} {key:?}: PHP {expected:?}, Rust {:?}",
                (method, isset, get)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
