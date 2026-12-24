//! Runs the scripts of `oracle/recorders/php_curl_cases.json` and describes
//! their steps, as `oracle/recorders/php_curl.php` does in PHP.

#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{iter, mem};

use php2rs_compatibility_tools::curl;
use php2rs_compatibility_tools::curl::{CurlHandle, CurlMultiHandle, CurlShareHandle};
use php2rs_compatibility_tools::value::numeric::{float_cast, int_cast};
use php2rs_compatibility_tools::value::object::{StdClass, StringableObject};
use php2rs_compatibility_tools::value::{
    Key, PhpArray, PhpObject, PhpString, Thrown, Value, base64, error_handler, ops, stream,
};
use serde_json::{Map, Value as Json, json};

use crate::constants::CONSTANTS;

/// What a script has at hand: PHP runs it on one thread.
#[derive(Default)]
struct Script {
    /// The server's, which the outcomes do not show.
    port: Cell<Option<u16>>,
    variables: RefCell<BTreeMap<String, Value>>,
    log: RefCell<Vec<Json>>,
}

thread_local! {
    static SCRIPT: Script = Script::default();
}

/// Runs a script: the outcome of each step.
pub fn run(port: u16, steps: &[Json]) -> Vec<Json> {
    SCRIPT.with(|script| script.port.set(Some(port)));
    let outcomes = steps.iter().map(step).collect();
    // Dropped when the variables are free again: a handle may call back
    let variables = SCRIPT.with(|script| script.variables.take());
    drop(variables);
    outcomes
}

/// `strlen($data)`.
fn byte_count(data: &Value) -> Value {
    let length = data.as_string().unwrap().len();
    Value::Int(i64::try_from(length).unwrap())
}

/// An object with a callback that a script describes.
#[derive(Debug)]
struct Callback {
    does: Json,
    calls: AtomicUsize,
}

impl Callback {
    fn call(&self, arguments: &[Value]) -> Result<Value, Thrown> {
        let call = self.calls.fetch_add(1, Ordering::Relaxed);
        let log = |entry: Json| SCRIPT.with(|script| script.log.borrow_mut().push(entry));
        if self.does["silent"] != true {
            log(arguments.iter().map(describe).collect());
        }
        if call == 0 {
            for inner in self.does["steps"].as_array().into_iter().flatten() {
                log(step(inner));
            }
        }
        if let Some(message) = self.does["throws"].as_str() {
            let message = format!("{message}{call}");
            return Err(Thrown::new("RuntimeException", message, 0));
        }
        if let Some(each) = self.does["each"].as_array() {
            return Ok(each.get(call).map_or(Value::Null, value));
        }
        let last = arguments.last().unwrap();
        if let Some(more) = self.does["repeat"].as_i64() {
            let length = usize::try_from(int_cast(last) + more).unwrap();
            return Ok(Value::from("z".repeat(length)));
        }
        Ok(self
            .does
            .get("returns")
            .map_or_else(|| byte_count(last), value))
    }
}

impl PhpObject for Callback {
    fn class(&self) -> &'static str {
        "Callback"
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn methods(&self) -> Vec<String> {
        vec!["__invoke".to_owned(), "other".to_owned()]
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        ["__invoke", "other"]
            .contains(&name)
            .then(|| self.call(arguments))
    }
}

/// Runs `["variable=function", argument...]`.
fn step(step: &Json) -> Json {
    let step = step.as_array().unwrap();
    let head = step[0].as_str().unwrap();
    let (variable, function) = head.split_once('=').unwrap_or(("", head));

    let log = SCRIPT.with(|script| script.log.take());
    let mut out = None;
    let (result, errors) = error_handler::collect(|| {
        let arguments: Vec<_> = step[1..].iter().map(value).collect();
        if function == "unset" {
            let name = &step[1].as_str().unwrap()[1..];
            let removed = SCRIPT.with(|script| script.variables.borrow_mut().remove(name));
            drop((arguments, removed));
            return Ok(Value::Null);
        }
        call(function, &arguments, &mut out)
    });
    let log = SCRIPT.with(|script| script.log.replace(log));

    let mut outcome = Map::new();
    match result {
        Ok(result) => {
            if !variable.is_empty() {
                let variable = variable.to_owned();
                let replaced = SCRIPT.with(|script| {
                    let mut variables = script.variables.borrow_mut();
                    variables.insert(variable, result.clone())
                });
                drop(replaced);
            }
            outcome.insert("result".to_owned(), describe(&result));
        }
        Err(thrown) => {
            outcome.insert("throws".to_owned(), describe_thrown(&thrown));
        }
    }
    if ["curl_multi_exec", "curl_multi_info_read"].contains(&function) {
        outcome.insert("out".to_owned(), json!(out));
    }
    if !log.is_empty() {
        outcome.insert("log".to_owned(), log.into());
    }
    if !errors.is_empty() {
        let errors = errors.iter().map(|error| {
            let message = mask(&error.message.to_string_lossy());
            json!([error.level.constant(), message])
        });
        outcome.insert("errors".to_owned(), errors.collect());
    }
    outcome.into()
}

fn or_false(result: Option<impl Into<Value>>) -> Value {
    result.map_or(Value::Bool(false), Into::into)
}

/// Calls a function of the script; `out` is its argument by reference.
fn call(function: &str, arguments: &[Value], out: &mut Option<i64>) -> Result<Value, Thrown> {
    let (first, rest) = arguments
        .split_first()
        .map_or((&Value::Null, arguments), |(first, rest)| (first, rest));
    match function {
        "curl_init" => {
            let url = first.as_string();
            return curl::curl_init(url).map(|handle| handle.to_value());
        }
        "curl_multi_init" => return curl::curl_multi_init().map(|handle| handle.to_value()),
        "curl_share_init" => return curl::curl_share_init().map(|handle| handle.to_value()),
        "fopen" => {
            let [name, mode] = [first, &rest[0]].map(|text| text.as_string().unwrap().as_bytes());
            let file = stream::fopen(name, mode).unwrap();
            return Ok(file.map_or(Value::Bool(false), Value::Resource));
        }
        _ => {}
    }
    if let Some(handle) = CurlHandle::from_value(first) {
        call_easy(function, &handle, rest)
    } else if let Some(handle) = CurlMultiHandle::from_value(first) {
        call_multi(function, &handle, rest, out)
    } else if let Some(handle) = CurlShareHandle::from_value(first) {
        Ok(match function {
            "curl_share_setopt" => {
                curl::curl_share_setopt(&handle, int_cast(&rest[0]), &rest[1])?.into()
            }
            "curl_share_errno" => curl::curl_share_errno(&handle).into(),
            "curl_share_close" => {
                curl::curl_share_close(&handle);
                Value::Null
            }
            _ => panic!("{function}"),
        })
    } else {
        let Value::Resource(file) = first else {
            panic!("{function}({first:?})");
        };
        Ok(match function {
            "fwrite" => or_false(stream::fwrite(
                file,
                rest[0].as_string().unwrap().as_bytes(),
            )?),
            "rewind" => stream::rewind(file)?.into(),
            "fclose" => stream::fclose(file)?.into(),
            "contents" => {
                stream::rewind(file)?;
                or_false(stream::stream_get_contents(file, None, -1)?)
            }
            _ => panic!("{function}"),
        })
    }
}

fn call_easy(function: &str, handle: &CurlHandle, rest: &[Value]) -> Result<Value, Thrown> {
    Ok(match function {
        "curl_setopt" => curl::curl_setopt(handle, int_cast(&rest[0]), &rest[1])?.into(),
        "curl_setopt_array" => {
            let Value::Array(options) = &rest[0] else {
                panic!("{rest:?}");
            };
            curl::curl_setopt_array(handle, options)?.into()
        }
        "curl_exec" => curl::curl_exec(handle)?,
        "curl_reset" => curl::curl_reset(handle).map(|()| Value::Null)?,
        "curl_close" => curl::curl_close(handle).map(|()| Value::Null)?,
        "curl_copy_handle" => {
            or_false(curl::curl_copy_handle(handle).map(|handle| handle.to_value()))
        }
        "curl_pause" => curl::curl_pause(handle, int_cast(&rest[0]))?.into(),
        "curl_upkeep" => curl::curl_upkeep(handle)?.into(),
        "curl_escape" => or_false(curl::curl_escape(handle, rest[0].as_string().unwrap())),
        "curl_unescape" => or_false(curl::curl_unescape(handle, rest[0].as_string().unwrap())),
        "curl_getinfo" => curl::curl_getinfo(handle, Some(int_cast(&rest[0]))),
        "curl_multi_getcontent" => {
            curl::curl_multi_getcontent(handle).map_or(Value::Null, Value::String)
        }
        "state" => Value::Array(PhpArray::list([
            curl::curl_errno(handle).into(),
            Value::String(curl::curl_error(handle)),
        ])),
        "info" => {
            let Value::Array(info) = curl::curl_getinfo(handle, None) else {
                panic!("no array");
            };
            hide(info.iter().map(|(key, value)| (key.clone(), value.clone())))
        }
        "each_info" => {
            let infos = CONSTANTS.iter();
            let infos = infos.filter(|(name, _)| name.starts_with("CURLINFO_"));
            hide(infos.map(|(name, info)| {
                let value = curl::curl_getinfo(handle, Some(*info));
                (Key::from(name.as_str()), value)
            }))
        }
        _ => panic!("{function}"),
    })
}

fn call_multi(
    function: &str,
    multi: &CurlMultiHandle,
    rest: &[Value],
    out: &mut Option<i64>,
) -> Result<Value, Thrown> {
    let easy = || CurlHandle::from_value(&rest[0]).unwrap();
    Ok(match function {
        "curl_multi_add_handle" => curl::curl_multi_add_handle(multi, &easy())?.into(),
        "curl_multi_remove_handle" => curl::curl_multi_remove_handle(multi, &easy())?.into(),
        "curl_multi_errno" => curl::curl_multi_errno(multi).into(),
        "curl_multi_close" => curl::curl_multi_close(multi).map(|()| Value::Null)?,
        "curl_multi_select" => curl::curl_multi_select(multi, float_cast(&rest[0]))?.into(),
        "curl_multi_setopt" => curl::curl_multi_setopt(multi, int_cast(&rest[0]), &rest[1])?.into(),
        "curl_multi_exec" => {
            let mut running = 0;
            let code = curl::curl_multi_exec(multi, &mut running);
            *out = Some(running);
            code?.into()
        }
        "curl_multi_info_read" => {
            let mut queued = -1;
            let info = curl::curl_multi_info_read(multi, &mut queued);
            *out = Some(queued).filter(|queued| *queued >= 0);
            info.map_or(Value::Bool(false), Value::Array)
        }
        "run" => run_transfers(multi),
        "infos" => infos(multi),
        _ => panic!("{function}"),
    })
}

/// Runs the transfers of a multi handle to their end.
fn run_transfers(multi: &CurlMultiHandle) -> Value {
    let mut thrown = Vec::new();
    loop {
        let mut running = 0;
        let code = curl::curl_multi_exec(multi, &mut running);
        let code = code.and_then(|code| curl::curl_multi_select(multi, 0.02).map(|_| code));
        let code = code.map_or_else(
            |e| {
                let entry = [Value::String(e.message), running.into()];
                thrown.push(Value::Array(PhpArray::list(entry)));
                Value::Null
            },
            Value::Int,
        );
        if running == 0 {
            let thrown = Value::Array(PhpArray::list(thrown));
            return Value::Array(PhpArray::list([code, thrown]));
        }
    }
}

/// All messages of a multi handle, by the name of their handle.
fn infos(multi: &CurlMultiHandle) -> Value {
    let mut queued = 0;
    let mut all_queued = Vec::new();
    let mut infos: Vec<_> = iter::from_fn(|| {
        let info = curl::curl_multi_info_read(multi, &mut queued)?;
        all_queued.push(Value::Int(queued));
        let [msg, result, handle] =
            ["msg", "result", "handle"].map(|key| info.get(&Key::from(key)));
        let numbers = [msg, result].map(|number| number.unwrap().clone());
        Some((name_of(handle.unwrap()), numbers))
    })
    .collect();
    infos.sort_by(|(a, _), (b, _)| a.cmp(b));
    let infos = infos.into_iter().map(|(name, [msg, result])| {
        Value::Array(PhpArray::list([name.unwrap().into(), msg, result]))
    });
    let infos = Value::Array(PhpArray::list(infos));
    let all_queued = Value::Array(PhpArray::list(all_queued));
    Value::Array(PhpArray::list([infos, all_queued]))
}

/// Hides the times, ports and paths.
fn hide(infos: impl Iterator<Item = (Key, Value)>) -> Value {
    let hidden = ["time", "speed", "port", "socket", "cainfo", "capath"];
    let mut shown = PhpArray::new();
    for (key, value) in infos {
        let Key::Str(name) = &key else {
            panic!("{key:?}");
        };
        let name = name.to_string_lossy().to_ascii_lowercase();
        let is_hidden = name.ends_with("_id") || hidden.iter().any(|part| name.contains(part));
        let value = if is_hidden {
            Value::from(debug_type(&value))
        } else {
            value
        };
        shown.insert(key, value);
    }
    Value::Array(shown)
}

/// `get_debug_type()`.
fn debug_type(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(_) => "bool".to_owned(),
        Value::Int(_) => "int".to_owned(),
        Value::Float(_) => "float".to_owned(),
        Value::String(_) => "string".to_owned(),
        Value::Array(_) => "array".to_owned(),
        Value::Object(object) => object.class().to_owned(),
        Value::Resource(file) if file.is_open() => "resource (stream)".to_owned(),
        Value::Resource(_) => "resource (closed)".to_owned(),
    }
}

/// The value that a script writes as JSON.
fn value(json: &Json) -> Value {
    let list = |items: &[Json]| Value::Array(PhpArray::list(items.iter().map(value)));
    match json {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::Number(number) => number
            .as_i64()
            .map_or_else(|| Value::Float(number.as_f64().unwrap()), Value::Int),
        Json::String(text) => match text.split_at_checked(1) {
            Some(("$", name)) => SCRIPT.with(|script| script.variables.borrow()[name].clone()),
            Some(("#", name)) => Value::Int(CONSTANTS[name]),
            Some(("@", path)) => {
                let port = SCRIPT.with(|script| script.port.get()).unwrap();
                Value::from(format!("http://127.0.0.1:{port}{path}"))
            }
            _ => Value::from(text.as_str()),
        },
        Json::Array(items) => list(items),
        Json::Object(object) => {
            let (kind, inner) = object.iter().next().unwrap();
            match kind.as_str() {
                "map" => {
                    let mut map = PhpArray::new();
                    for pair in inner.as_array().unwrap() {
                        let key = match value(&pair[0]) {
                            Value::Int(key) => Key::Int(key),
                            key => Key::from(key.as_string().unwrap().clone()),
                        };
                        map.insert(key, value(&pair[1]));
                    }
                    Value::Array(map)
                }
                "callback" => Value::new_object(Callback {
                    does: inner.clone(),
                    calls: AtomicUsize::new(0),
                }),
                "object" => StdClass::object(PhpArray::new()),
                "text" => Value::new_object(StringableObject::new("Text", inner.as_str().unwrap())),
                _ => panic!("{kind}"),
            }
        }
    }
}

/// The variable that holds an object or a resource.
fn name_of(value: &Value) -> Option<String> {
    SCRIPT.with(|script| {
        let variables = script.variables.borrow();
        let mut variables = variables.iter();
        let found = variables.find(|(_, variable)| variable.identical(value));
        found.map(|(name, _)| name.clone())
    })
}

/// A value as JSON.
pub fn describe(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Int(int) => {
            let port = SCRIPT.with(|script| script.port.get());
            if port.is_some_and(|port| i64::from(port) == *int) {
                json!("PORT")
            } else {
                json!(int)
            }
        }
        Value::Float(_) => json!({ "float": ops::to_string(value).unwrap().to_string_lossy() }),
        Value::String(text) => describe_text(text),
        Value::Array(array) => {
            let is_list = array.iter().map(|(key, _)| key).eq(&list_keys(array.len()));
            if is_list {
                array.values().map(describe).collect()
            } else {
                let pairs = array.iter().map(|(key, value)| {
                    let key = match key {
                        Key::Int(key) => json!(key),
                        Key::Str(key) => json!(key.to_string_lossy()),
                    };
                    json!([key, describe(value)])
                });
                json!({ "map": pairs.collect::<Vec<_>>() })
            }
        }
        Value::Object(_) | Value::Resource(_) => {
            let name = name_of(value);
            Json::Object(iter::once((debug_type(value), json!(name))).collect())
        }
    }
}

fn list_keys(length: usize) -> Vec<Key> {
    (0..).map(Key::Int).take(length).collect()
}

fn describe_text(text: &PhpString) -> Json {
    str::from_utf8(text.as_bytes()).map_or_else(
        |_| json!({ "base64": base64::encode(text.as_bytes()) }),
        |text| json!(mask(text)),
    )
}

fn describe_thrown(thrown: &Thrown) -> Json {
    let mut parts = vec![
        json!(thrown.class),
        json!(mask(&thrown.message.to_string_lossy())),
    ];
    parts.extend(thrown.previous.as_deref().map(describe_thrown));
    parts.into()
}

/// Hides the server's port, durations and the port of this end.
fn mask(text: &str) -> String {
    let port = SCRIPT.with(|script| script.port.get());
    let text = port.map_or_else(
        || text.to_owned(),
        |port| text.replace(&port.to_string(), "PORT"),
    );
    let mut masked = String::new();
    let mut number = String::new();
    let mut rest = text.as_str();
    while let Some(c) = rest.chars().next() {
        if c.is_ascii_digit() {
            number.push(c);
        } else {
            let is_duration = [" ms", " milliseconds"].iter().any(|unit| {
                rest.strip_prefix(unit)
                    .is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric()))
            });
            push_number(&mut masked, &mut number, is_duration);
            masked.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    push_number(&mut masked, &mut number, false);
    masked
}

fn push_number(masked: &mut String, number: &mut String, is_duration: bool) {
    let number = mem::take(number);
    if !number.is_empty() && (is_duration || masked.ends_with(" port ")) {
        masked.push('N');
    } else {
        masked.push_str(&number);
    }
}
