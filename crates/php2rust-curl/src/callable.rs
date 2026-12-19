//! PHP callables as option values.
//!
//! Upstream: none

use std::borrow::Cow;

use php2rust_value::object::Closure;
use php2rust_value::{Key, Object, PhpObject, Thrown, Value};

/// Checks a value as PHP does when an option takes a callback; gives the
/// end of the `TypeError`'s message.
///
/// There is no table of PHP functions and classes here, so every name of one
/// is "not found".
pub fn check(value: &Value) -> Result<(), String> {
    match value {
        Value::Object(object) if is_invokable(&**object) => Ok(()),
        Value::String(name) => Err(missing_function(name.as_bytes())),
        Value::Array(parts) => {
            if parts.len() != 2 {
                return Err("array callback must have exactly two members".to_owned());
            }
            let members = [0, 1].map(|index| parts.get(&Key::Int(index)));
            let [Some(target), Some(method)] = members else {
                return Err("array callback has to contain indices 0 and 1".to_owned());
            };
            check_method(target, method)
        }
        _ => Err("no array or string given".to_owned()),
    }
}

/// Why a function's or static method's name is no callable. The class ends at
/// the last `::`.
fn missing_function(name: &[u8]) -> String {
    let class = name.windows(2).rposition(|pair| pair == b"::");
    match class {
        None => {
            let name = shown(name);
            format!("function \"{name}\" not found or invalid function name")
        }
        Some(0) => "invalid function name".to_owned(),
        Some(end) => missing_class(&name[..end]),
    }
}

fn missing_class(name: &[u8]) -> String {
    format!("class \"{}\" not found", shown(name))
}

/// A name as PHP's messages have it: up to its first null byte.
fn shown(name: &[u8]) -> Cow<'_, str> {
    let name = name.split(|&b| b == 0).next();
    String::from_utf8_lossy(name.unwrap_or_default())
}

fn check_method(target: &Value, method: &Value) -> Result<(), String> {
    let Value::String(method) = method else {
        return Err(match target {
            Value::Object(_) | Value::String(_) => "second array member is not a valid method",
            _ => "first array member is not a valid class name or object",
        }
        .to_owned());
    };
    match target {
        Value::Object(object) => {
            let method = method.to_string_lossy();
            let methods = object.methods();
            // A class that does not describe itself is asked when it is called
            if methods.is_empty() || methods.iter().any(|m| m.eq_ignore_ascii_case(&method)) {
                return Ok(());
            }
            let class = object.class();
            Err(format!("class {class} does not have a method \"{method}\""))
        }
        Value::String(class) => Err(missing_class(class.as_bytes())),
        _ => Err("first array member is not a valid class name or object".to_owned()),
    }
}

fn is_invokable(object: &dyn PhpObject) -> bool {
    object.class() == Closure::CLASS
        || object
            .methods()
            .iter()
            .any(|method| method.eq_ignore_ascii_case("__invoke"))
}

/// Calls a callable that [`check`] accepted.
pub fn call(callable: &Value, arguments: &[Value]) -> Result<Value, Thrown> {
    let (object, method): (&Object, _) = match callable {
        Value::Object(object) => {
            if let Some(closure) = object.downcast_ref::<Closure>() {
                return Ok(closure.call(arguments));
            }
            (object, "__invoke".into())
        }
        Value::Array(parts) => {
            let (Some(Value::Object(object)), Some(Value::String(method))) =
                (parts.get(&Key::Int(0)), parts.get(&Key::Int(1)))
            else {
                return Ok(Value::Null);
            };
            (object, method.to_string_lossy())
        }
        _ => return Ok(Value::Null),
    };
    object
        .call_method(&method, arguments)
        .unwrap_or(Ok(Value::Null))
}
