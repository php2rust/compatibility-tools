//! The methods of `ArrayIterator` and `ArrayObject` by name, in order on one
//! object, against PHP, recorded by
//! `oracle/recorders/php_value_array_iterator.php` (`scripts/record.sh
//! value-array-iterator`).
//!
//! Upstream: none

use php2rs_compatibility_tools::value::object::{ArrayIterator, ArrayObject};
use php2rs_compatibility_tools::value::{PhpObject, Value, vectors};
use rstest::rstest;
use serde_json::{Value as Json, json};

#[rstest]
#[case::a_loop("a loop")]
#[case::seek("seek")]
#[case::unset_current("unset the current entry")]
#[case::unset_earlier("unset an earlier entry")]
#[case::unset_later("unset a later entry")]
#[case::unset_last("unset the last entry")]
#[case::change_current("change the current entry")]
#[case::append("append at the end")]
#[case::object("an object")]
#[case::exchange("exchange the array")]
fn the_calls_give_what_php_gives(#[case] name: &str) -> Result<(), vectors::Error> {
    let data: Json = serde_json::from_str(include_str!("data/array_iterator.json"))?;
    let Value::Array(array) = vectors::decode(&data["array"])? else {
        return Err("the recorded array".into());
    };
    let cases = data["cases"].as_array().ok_or("cases")?;
    let case = cases.iter().find(|case| case["name"] == name);
    let case = case.ok_or("a recorded case")?;
    let object: Box<dyn PhpObject> = if case["class"] == "ArrayObject" {
        Box::new(ArrayObject::new(array))
    } else {
        Box::new(ArrayIterator::new(array))
    };
    for (index, call) in case["calls"].as_array().ok_or("calls")?.iter().enumerate() {
        let method = call["method"].as_str().ok_or("a method")?;
        let arguments = call["arguments"].as_array().ok_or("arguments")?;
        let arguments: Vec<_> = arguments
            .iter()
            .map(vectors::decode)
            .collect::<Result<_, _>>()?;
        let made = object.call_method(method, &arguments).ok_or(method)?;
        let made = made.map_err(|thrown| json!([thrown.class, thrown.message.to_string_lossy()]));
        let recorded = match &call["throws"] {
            Json::Null => Ok(vectors::decode(&call["returns"])?),
            thrown => Err(thrown.clone()),
        };
        assert_eq!(made, recorded, "call {index}: {method}()");
    }
    let copy = object.call_method("getArrayCopy", &[]).ok_or("a copy")??;
    assert_eq!(copy, vectors::decode(&case["copy"])?);
    Ok(())
}
