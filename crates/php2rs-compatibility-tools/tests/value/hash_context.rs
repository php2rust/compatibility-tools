//! `hash_init('md5')`, `hash_update()`, `hash_final()`, `hash_copy()` and
//! `HashContext::__serialize()` / `__unserialize()` against PHP 8.4's
//! answers recorded by `oracle/recorders/php_value_hash_context.php`
//! (`scripts/record.sh value-hash-context`): 11 lists of chunks, the state
//! after each update, the digests, and the errors of a finalized context
//! and of another algorithm.
//!
//! Upstream: none

use php2rs_compatibility_tools::value::hash_context::HashContext;
use php2rs_compatibility_tools::value::vectors::Error;
use php2rs_compatibility_tools::value::{PhpArray, Thrown, Value};
use serde_json::{Value as Json, json};

fn data() -> Result<Json, Error> {
    Ok(serde_json::from_str(include_str!(
        "data/hash_context.json"
    ))?)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn unhex(text: &str) -> Result<Vec<u8>, Error> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).map_err(|e| e.to_string().into()))
        .collect()
}

/// The state as the recorder writes it: the buffer in hexadecimal.
fn state(context: &HashContext) -> Result<Json, Error> {
    let serialized = context.serialize().map_err(|e| e.message.to_string())?;
    let mut out = Vec::new();
    for value in serialized.values() {
        out.push(match value {
            Value::Array(a) if a.len() == 23 => Json::Array(
                a.values()
                    .map(|v| match v {
                        Value::Int(n) => json!(n),
                        Value::String(s) => json!(hex(s.as_bytes())),
                        _ => Json::Null,
                    })
                    .collect(),
            ),
            Value::Array(_) => json!([]),
            Value::Int(n) => json!(n),
            Value::String(s) => json!(s.to_string_lossy()),
            _ => Json::Null,
        });
    }
    Ok(Json::Array(out))
}

fn thrown(result: Result<impl Sized, Thrown>) -> Json {
    match result {
        Ok(_) => json!(["returns"]),
        Err(e) => json!([e.class, e.message.to_string_lossy()]),
    }
}

#[test]
fn recorded_updates_and_digests() -> Result<(), Error> {
    let data = data()?;
    let cases = data["cases"].as_array().ok_or("cases")?;
    assert_eq!(11, cases.len());
    for case in cases {
        let context = HashContext::init("md5").map_err(|e| e.message.to_string())?;
        let states = case["states"].as_array().ok_or("states")?;
        assert_eq!(state(&context)?, states[0]);
        for (chunk, expected) in case["chunks"]
            .as_array()
            .ok_or("chunks")?
            .iter()
            .zip(&states[1..])
        {
            let chunk = unhex(chunk.as_str().ok_or("chunk")?)?;
            context.update(&chunk).map_err(|e| e.message.to_string())?;
            assert_eq!(state(&context)?, *expected, "{case}");
        }
        let copy = context.copy().map_err(|e| e.message.to_string())?;
        // __unserialize() of the state gives the same digest
        let serialized = context.serialize().map_err(|e| e.message.to_string())?;
        let restored = HashContext::unserialize(&serialized).ok_or("unserialize")?;
        assert_eq!(
            json!(context.finalize().map_err(|e| e.message.to_string())?),
            case["final"]
        );
        assert_eq!(
            json!(copy.finalize().map_err(|e| e.message.to_string())?),
            case["copy_final"]
        );
        assert_eq!(
            json!(restored.finalize().map_err(|e| e.message.to_string())?),
            case["final"]
        );
    }
    Ok(())
}

#[test]
fn recorded_errors() -> Result<(), Error> {
    let data = data()?;
    let context = HashContext::init("md5").map_err(|e| e.message.to_string())?;
    let _ = context.finalize();
    let finalized = &data["finalized"];
    assert_eq!(thrown(context.update(b"x")), finalized["update"]);
    assert_eq!(thrown(context.finalize()), finalized["final"]);
    assert_eq!(thrown(context.copy()), finalized["copy"]);
    assert_eq!(thrown(context.serialize()), finalized["serialize"]);
    assert_eq!(thrown(HashContext::init("nope")), data["unknown_algo"]);
    assert!(HashContext::unserialize(&PhpArray::new()).is_none());
    Ok(())
}
