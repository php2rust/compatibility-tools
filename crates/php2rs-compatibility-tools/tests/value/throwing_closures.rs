//! Closures that throw, against PHP 8.4.27's answers recorded by
//! `oracle/recorders/php_value_throwing_closures.php`
//! (`scripts/record.sh value-throwing-closures`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::sync::mpsc;

use php2rs_compatibility_tools::value::filter::{FILTER_CALLBACK, FilterError, filter_var};
use php2rs_compatibility_tools::value::object::Closure;
use php2rs_compatibility_tools::value::reflection::{MethodInfo, ParameterInfo};
use php2rs_compatibility_tools::value::{
    Object, PhpArray, PhpObject, PhpString, Thrown, Value, json,
};
use serde_json::Value as Json;

/// An exception object.
#[derive(Debug)]
struct Exception {
    class: &'static str,
    message: &'static str,
    code: i64,
    previous: Value,
}

impl PhpObject for Exception {
    fn class(&self) -> &str {
        self.class
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let value = match name {
            "getMessage" => Value::from(self.message),
            "getCode" => Value::Int(self.code),
            "getPrevious" => self.previous.clone(),
            _ => return None,
        };
        Some(Ok(value))
    }
}

/// The recorder's `$e`.
fn exception() -> Value {
    let previous = Value::new_object(Exception {
        class: "LogicException",
        message: "before",
        code: 0,
        previous: Value::Null,
    });
    Value::new_object(Exception {
        class: "RangeException",
        message: "from the closure",
        code: 7,
        previous,
    })
}

fn object(exception: &Value) -> Object {
    exception.as_object().unwrap().clone()
}

fn is_same(thrown: &Thrown, exception: &Value) -> bool {
    let object = thrown.object.clone();
    object.is_some_and(|object| Value::Object(object).identical(exception))
}

/// The value, the options, the text that throws, the texts that the closure
/// got, and the result.
type FilterCase = (Json, Json, String, Vec<String>, Json);

fn recording() -> Json {
    serde_json::from_str(include_str!("data/throwing_closures.json")).unwrap()
}

/// A recorded value: JSON, with arrays only.
fn value(json: &Json) -> Value {
    json::decode_assoc(json.to_string().as_bytes(), 512, false).unwrap()
}

#[test]
fn filter_var_ends_at_the_exception() {
    let cases: Vec<FilterCase> = serde_json::from_value(recording()["filter"].take()).unwrap();
    assert_ne!(cases.len(), 0);
    let exception = exception();
    for case in &cases {
        let (input, options, throws_at, texts, result) = case;
        let (sender, got) = mpsc::channel();
        let (at, thrown) = (PhpString::from(throws_at.as_str()), object(&exception));
        let closure = Closure::throwing_object(move |arguments| {
            let text = arguments[0].as_string().unwrap().clone();
            sender.send(text.to_string_lossy().into_owned()).unwrap();
            if text == at {
                return Err(Thrown::from_object(thrown.clone()));
            }
            Ok(Value::string(text.as_bytes().to_ascii_uppercase()))
        });
        let Value::Array(mut options) = value(options) else {
            panic!("options: {case:?}");
        };
        options.insert("options", closure);

        let filtered = filter_var(&value(input), FILTER_CALLBACK, &Value::Array(options));
        assert_eq!(got.try_iter().collect::<Vec<_>>(), *texts, "{case:?}");
        match (filtered, result[0].as_str().unwrap()) {
            (Ok(filtered), "value") => {
                assert!(filtered.identical(&value(&result[1])), "{case:?}");
            }
            (Err(FilterError::Thrown(thrown)), "throws") => {
                let previous = thrown.previous.as_deref().unwrap();
                let described = serde_json::json!([
                    "throws",
                    is_same(&thrown, &exception),
                    thrown.class,
                    thrown.message.to_string_lossy(),
                    thrown.code,
                    previous.class,
                ]);
                assert_eq!(described, *result, "{case:?}");
            }
            (other, _) => panic!("{case:?}: {other:?}"),
        }
    }
}

/// `$closure()` and `$closure->__invoke()`, in any case of the name.
#[test]
fn calls_give_the_same_object() {
    let recording = recording();
    let exception = exception();
    let thrown = object(&exception);
    let closure = Closure::throwing(move |_| Err(Thrown::from_object(thrown.clone())));
    let outcomes = [
        ("call", closure.call(&[])),
        ("__invoke", closure.call_method("__invoke", &[]).unwrap()),
        ("__INVOKE", closure.call_method("__INVOKE", &[]).unwrap()),
    ];
    for (name, outcome) in outcomes {
        let same = is_same(&outcome.unwrap_err(), &exception);
        assert_eq!(recording["same"][name], same, "{name}");
    }
    assert!(closure.call_method("bind", &[]).is_none());

    let thrown = closure.call(&[]).unwrap_err();
    let outer = Thrown::new("DomainException", "from finally", 0).append_previous(thrown);
    let same = is_same(outer.previous.as_deref().unwrap(), &exception);
    assert_eq!(recording["same"]["previous"], same);
}

/// `==` asks what an exception says, not which object it is.
#[test]
fn equality_ignores_the_object() {
    let plain = Thrown::new("RangeException", "from the closure", 7).append_previous(Thrown::new(
        "LogicException",
        "before",
        0,
    ));
    let with_object = Thrown::from_object(object(&exception()));
    assert_eq!(plain, with_object);
    assert!(plain.object.is_none());
    assert_ne!(with_object, Thrown::new("RangeException", "other", 7));
}

/// A closure knows its parameters only when the code that made it gave
/// them; a call stays the same.
#[test]
fn a_closure_gives_its_reflection() {
    let parameter = ParameterInfo::new("steps").typed("int");
    let info = MethodInfo::new("total").parameter(parameter);
    let closure = Closure::new(|arguments| arguments[0].clone()).with_reflection(info.clone());
    let copy = Value::new_object(closure);
    let closure = copy.as_object().unwrap().downcast_ref::<Closure>().unwrap();
    assert_eq!(
        (
            closure.reflection(),
            closure.call(&[Value::Int(2)]).unwrap()
        ),
        (Some(&info), Value::Int(2))
    );
}
