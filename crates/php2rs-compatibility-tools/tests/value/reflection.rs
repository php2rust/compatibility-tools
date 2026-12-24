//! `reflection`: declared types (canonical strings, coercive checks of
//! arguments, return values and typed properties, and strict typed
//! property writes) and the engine's checks
//! for calls and property access from global scope, recorded from PHP
//! 8.4.27 (`tests/data/reflection.json`,
//! `oracle/recorders/php_value_reflection.php`).
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::slice;
use std::sync::LazyLock;

use php2rs_compatibility_tools::value::datetime::{DateTime, DateTimeImmutable};
use php2rs_compatibility_tools::value::error_handler::{self, Error};
use php2rs_compatibility_tools::value::object::StdClass;
use php2rs_compatibility_tools::value::reflection::{
    ClassInfo, Hooks, MethodInfo, ParameterInfo, PropertyInfo, PropertyKind, PropertyStore, Type,
    Visibility, display_class_name, engine,
};
use php2rs_compatibility_tools::value::value::new_object;
use php2rs_compatibility_tools::value::vectors::decode;
use php2rs_compatibility_tools::value::{Object, PhpArray, PhpObject, Thrown, Value};
use rstest::{fixture, rstest};
use serde_json::{Value as Json, json};

#[fixture]
fn recorded() -> &'static Json {
    static RECORDED: LazyLock<Json> =
        LazyLock::new(|| serde_json::from_str(include_str!("data/reflection.json")).unwrap());
    &RECORDED
}

/// An object of a described class whose methods are the bodies the
/// recorder declares.
#[derive(Debug)]
struct Fixture {
    info: ClassInfo,
    store: PropertyStore,
}

impl Fixture {
    fn object(info: ClassInfo) -> Object {
        let store = PropertyStore::new(&info);
        new_object(Self { info, store })
    }
}

impl PhpObject for Fixture {
    fn class(&self) -> &str {
        &self.info.name
    }

    fn properties(&self) -> PhpArray {
        engine::public_properties(&self.info, &self.store)
    }

    fn class_info(&self) -> Option<&ClassInfo> {
        Some(&self.info)
    }

    fn property_store(&self) -> Option<&PropertyStore> {
        Some(&self.store)
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let first = arguments.first().cloned().unwrap_or_default();
        Some(Ok(match name {
            // Arg<n>::m($value), Ret<n>::m($value): return $value.
            "m" => first,
            "stat" => Value::from("static"),
            // MagicUnset::__get(): 'wrong' === $name ? [1] : 42
            "__get" if self.info.name == "MagicUnset" => {
                self.log(&[Value::from("__get"), first.clone()]);
                if first == Value::from("wrong") {
                    Value::Array(PhpArray::list([Value::Int(1)]))
                } else {
                    Value::Int(42)
                }
            }
            "__get" => {
                self.log(&[Value::from("__get"), first.clone()]);
                let Value::String(name) = &first else {
                    return None;
                };
                Value::from(format!("magic {}", name.to_string_lossy()).as_str())
            }
            "__set" => {
                let value = arguments.get(1).cloned().unwrap_or_default();
                self.log(&[Value::from("__set"), first, value]);
                Value::Null
            }
            _ => Value::Null,
        }))
    }

    fn hook(&self, name: &str, value: Option<Value>) -> Option<Result<Value, Thrown>> {
        match (name, value) {
            // public int $virtual { get => 1; }
            ("virtual", None) => Some(Ok(Value::Int(1))),
            // public int $hooked { set => $this->int = $value; }
            ("hooked", Some(value)) => {
                self.store.set("int", value);
                Some(Ok(Value::Null))
            }
            _ => None,
        }
    }
}

impl Fixture {
    /// `$this->calls[] = $entry`.
    fn log(&self, entry: &[Value]) {
        let Some(Value::Array(mut calls)) = self.store.get("calls") else {
            return;
        };
        calls
            .push(Value::Array(PhpArray::list(entry.iter().cloned())))
            .unwrap();
        self.store.set("calls", Value::Array(calls));
    }
}

fn base() -> ClassInfo {
    ClassInfo::new("Base")
}

fn child() -> ClassInfo {
    ClassInfo::new("Child").extends(&base())
}

/// The recorded input value, with the class PHP gave it.
fn input(entry: &Json) -> Value {
    let value = decode(&entry["value"]).unwrap();
    match (entry["class"].as_str().unwrap(), &value) {
        ("DateTime", Value::Object(o)) => {
            let date = o.downcast_ref::<DateTimeImmutable>().unwrap().clone();
            DateTime::object(date)
        }
        ("Child", _) => Value::Object(Fixture::object(child())),
        _ => value,
    }
}

/// A result as the recorder writes it, for comparison.
fn shape(result: &Result<Value, Thrown>, errors: &[Error]) -> Json {
    let result = match result {
        Ok(value) => describe(value),
        Err(thrown) => json!(["throws", thrown.class, thrown.message.to_string_lossy()]),
    };
    let errors: Vec<Json> = errors
        .iter()
        .map(|e| json!([e.level.constant(), e.message.to_string_lossy()]))
        .collect();
    json!([result, errors])
}

/// A value as the recorder's `typed_value()` writes it, objects by class.
fn describe(value: &Value) -> Json {
    match value {
        Value::Object(o) => json!(["object", display_class_name(o.class())]),
        Value::Float(f) => json!(["float", format!("{:016x}", f.to_bits())]),
        Value::Array(a) => json!([
            "array",
            a.iter()
                .map(|(k, v)| json!([describe(&k.to_value()), describe(v)]))
                .collect::<Vec<_>>()
        ]),
        Value::Null => json!(["null"]),
        Value::Bool(b) => json!(["bool", b]),
        Value::Int(i) => json!(["int", i]),
        Value::String(text) => json!(["string", text.to_string_lossy()]),
        Value::Resource(_) => json!(["resource"]),
    }
}

/// The recorded value in the same shape (objects by class only).
fn recorded_shape(json: &Json) -> Json {
    let [result, errors] = [&json[0], &json[1]];
    let result = if result[0] == "throws" {
        result.clone()
    } else {
        describe(&decode(result).unwrap())
    };
    json!([result, errors])
}

fn run(f: impl FnOnce() -> Result<Value, Thrown>) -> Json {
    let (result, errors) = error_handler::collect(f);
    shape(&result, &errors)
}

#[rstest]
fn canonical_type_strings(recorded: &Json) {
    for entry in recorded["types"].as_array().unwrap() {
        let ty = Type::parse(entry["type"].as_str().unwrap()).unwrap();
        assert_eq!(
            ty.to_string(),
            entry["canonical"].as_str().unwrap(),
            "{}",
            entry["type"]
        );
    }
}

#[rstest]
#[case::argument("argument")]
#[case::return_value("return")]
#[case::property("property")]
#[case::property_strict("property_strict")]
fn coercion(recorded: &Json, #[case] position: &str) {
    for (n, entry) in recorded["types"].as_array().unwrap().iter().enumerate() {
        let declared = entry["type"].as_str().unwrap();
        let (class, object) = match position {
            "argument" => {
                let class = format!("Arg{n}");
                let info = ClassInfo::new(&class).method(
                    MethodInfo::new("m").parameter(ParameterInfo::new("value").typed(declared)),
                );
                (class, Fixture::object(info))
            }
            "return" => {
                let class = format!("Ret{n}");
                let ty = if declared == "self" { "Base" } else { declared };
                let info = ClassInfo::new(&class).method(
                    MethodInfo::new("m")
                        .parameter(ParameterInfo::new("value"))
                        .returns(ty),
                );
                (class, Fixture::object(info))
            }
            _ => {
                if declared == "callable" {
                    continue;
                }
                let class = format!("Prop{n}");
                let ty = if declared == "self" { "Base" } else { declared };
                let info = ClassInfo::new(&class).property(PropertyInfo::new("p").typed(ty));
                (class, Fixture::object(info))
            }
        };
        for case in entry["values"].as_array().unwrap() {
            let value = input(case);
            let actual = run(|| match position {
                "property" => {
                    let object = Fixture::object(object.class_info().unwrap().clone());
                    engine::write_property(&object, "p", value.clone())?;
                    engine::read_property(&object, "p")
                }
                "property_strict" => {
                    let object = Fixture::object(object.class_info().unwrap().clone());
                    engine::write_property_strict(&object, "p", value.clone())?;
                    engine::read_property(&object, "p")
                }
                _ => engine::call(&object, "m", slice::from_ref(&value)),
            });
            assert_eq!(
                actual,
                recorded_shape(&case[position]),
                "{class} ({declared}) {position} with {}",
                case["value"]
            );
        }
    }
}

fn target() -> ClassInfo {
    ClassInfo::new("Target")
        .method(MethodInfo::new("one").parameter(ParameterInfo::new("a")))
        .method(
            MethodInfo::new("two")
                .parameter(ParameterInfo::new("a"))
                .parameter(ParameterInfo::new("b")),
        )
        .method(
            MethodInfo::new("oneOrTwo")
                .parameter(ParameterInfo::new("a"))
                .parameter(ParameterInfo::new("b").optional(Value::Null)),
        )
        .method(
            MethodInfo::new("variadic")
                .parameter(ParameterInfo::new("a"))
                .parameter(ParameterInfo::new("rest").variadic()),
        )
        .method(MethodInfo::new("priv").visibility(Visibility::Private))
        .method(MethodInfo::new("prot").visibility(Visibility::Protected))
        .method(MethodInfo::new("stat").static_())
}

fn props() -> ClassInfo {
    ClassInfo::new("Props")
        .property(PropertyInfo::new("int").typed("int"))
        .property(
            PropertyInfo::new("nullable")
                .typed("?string")
                .default_value(Value::Null),
        )
        .property(PropertyInfo::new("untyped"))
        .property(
            PropertyInfo::new("readonly")
                .typed("int")
                .kind(PropertyKind::Readonly),
        )
        .property(
            PropertyInfo::new("private")
                .visibility(Visibility::Private)
                .default_value(Value::from("private")),
        )
        .property(
            PropertyInfo::new("protected")
                .visibility(Visibility::Protected)
                .default_value(Value::from("protected")),
        )
        .property(
            PropertyInfo::new("privateSet")
                .typed("int")
                .set_visibility(Visibility::Private)
                .default_value(Value::Int(1)),
        )
        .property(
            PropertyInfo::new("protectedSet")
                .typed("int")
                .set_visibility(Visibility::Protected)
                .default_value(Value::Int(1)),
        )
        .property(
            PropertyInfo::new("virtual")
                .typed("int")
                .kind(PropertyKind::Virtual)
                .hooks(Hooks::Get),
        )
        .property(PropertyInfo::new("hooked").typed("int").hooks(Hooks::Set))
}

fn magic() -> ClassInfo {
    ClassInfo::new("Magic")
        .property(
            PropertyInfo::new("calls")
                .typed("array")
                .default_value(Value::Array(PhpArray::new())),
        )
        .property(
            PropertyInfo::new("hidden")
                .visibility(Visibility::Private)
                .default_value(Value::from("hidden")),
        )
        .method(MethodInfo::new("__get").parameter(ParameterInfo::new("name")))
        .method(
            MethodInfo::new("__set")
                .parameter(ParameterInfo::new("name"))
                .parameter(ParameterInfo::new("value")),
        )
}

/// `MagicUnset`: typed properties, two of them `unset()` by the
/// constructor, and `__get()`.
fn magic_unset() -> Object {
    let object = Fixture::object(
        ClassInfo::new("MagicUnset")
            .property(
                PropertyInfo::new("calls")
                    .typed("array")
                    .default_value(Value::Array(PhpArray::new())),
            )
            .property(PropertyInfo::new("unset").typed("string"))
            .property(PropertyInfo::new("wrong").typed("int"))
            .property(PropertyInfo::new("never").typed("string"))
            .method(MethodInfo::new("__get").parameter(ParameterInfo::new("name"))),
    );
    let store = object.property_store().unwrap();
    store.unset("unset");
    store.unset("wrong");
    object
}

fn calls(object: &Object) -> Value {
    object.property_store().unwrap().get("calls").unwrap()
}

/// The `__set()` cases of `Magic`, and the cases of `MagicUnset`.
fn magic_case(name: &str) -> Result<Value, Thrown> {
    match name {
        "write private property with __set" | "write undefined property with __set" => {
            let object = Fixture::object(magic());
            let property = if name.contains("private") {
                "hidden"
            } else {
                "nope"
            };
            engine::write_property(&object, property, Value::from("x"))?;
            Ok(calls(&object))
        }
        "read unset typed property with __get" => {
            let object = magic_unset();
            let value = engine::read_property(&object, "unset")?;
            Ok(Value::Array(PhpArray::list([value, calls(&object)])))
        }
        "read unset typed property with __get of the wrong type" => {
            engine::read_property(&magic_unset(), "wrong")
        }
        "read uninitialized typed property with __get" => {
            engine::read_property(&magic_unset(), "never")
        }
        "read unset typed property set again" => {
            let object = magic_unset();
            engine::write_property(&object, "unset", Value::from("again"))?;
            let value = engine::read_property(&object, "unset")?;
            Ok(Value::Array(PhpArray::list([value, calls(&object)])))
        }
        other => panic!("no case {other}"),
    }
}

fn case_result(name: &str) -> Result<Value, Thrown> {
    let call = |info: ClassInfo, method: &str, arguments: &[Value]| {
        engine::call(&Fixture::object(info), method, arguments)
    };
    let read =
        |info: ClassInfo, property: &str| engine::read_property(&Fixture::object(info), property);
    let write = |info: ClassInfo, property: &str, value: Value| {
        engine::write_property(&Fixture::object(info), property, value).map(|()| Value::Null)
    };
    let one = Value::Int(1);
    match name {
        "too few arguments, exactly 1" => call(target(), "one", &[]),
        "too few arguments, exactly 2" => call(target(), "two", &[one]),
        "too few arguments, at least 1" => call(target(), "oneOrTwo", &[]),
        "too few arguments, variadic" => call(target(), "variadic", &[]),
        "extra arguments" => call(target(), "one", &[one, Value::Int(2), Value::Int(3)]),
        "private method" => call(target(), "priv", &[]),
        "protected method" => call(target(), "prot", &[]),
        "undefined method" => call(target(), "nope", &[]),
        "static method on an instance" => call(target(), "stat", &[]),
        "read uninitialized typed property" => read(props(), "int"),
        "read uninitialized untyped property" => read(props(), "untyped"),
        "read uninitialized readonly property" => read(props(), "readonly"),
        "read private property" => read(props(), "private"),
        "read protected property" => read(props(), "protected"),
        "read undefined property" => read(props(), "nope"),
        "read virtual property" => read(props(), "virtual"),
        "read private(set) property" => read(props(), "privateSet"),
        "write readonly property" => write(props(), "readonly", one),
        "write private property" => write(props(), "private", one),
        "write protected property" => write(props(), "protected", one),
        "write private(set) property" => write(props(), "privateSet", Value::Int(2)),
        "write protected(set) property" => write(props(), "protectedSet", Value::Int(2)),
        "write virtual property without set hook" => write(props(), "virtual", Value::Int(2)),
        "write property with set hook" => {
            let object = Fixture::object(props());
            engine::write_property(&object, "hooked", Value::Int(2))?;
            engine::read_property(&object, "int")
        }
        "write dynamic property" | "write dynamic property, AllowDynamicProperties" => {
            let info = if name.ends_with("AllowDynamicProperties") {
                ClassInfo::new("Dynamic").allow_dynamic_properties()
            } else {
                props()
            };
            let object = Fixture::object(info);
            engine::write_property(&object, "nope", Value::Int(2))?;
            engine::read_property(&object, "nope")
        }
        "write dynamic property, stdClass" => {
            let object: Object = new_object(StdClass::default());
            engine::write_property(&object, "nope", Value::Int(2))?;
            engine::read_property(&object, "nope")
        }
        "read private property with __get" | "read undefined property with __get" => {
            let object = Fixture::object(magic());
            let property = if name.contains("private") {
                "hidden"
            } else {
                "nope"
            };
            let value = engine::read_property(&object, property)?;
            Ok(Value::Array(PhpArray::list([value, calls(&object)])))
        }
        "read unset typed property with __get"
        | "read unset typed property with __get of the wrong type"
        | "read uninitialized typed property with __get"
        | "read unset typed property set again" => magic_case(name),
        "write private property with __set" | "write undefined property with __set" => {
            magic_case(name)
        }
        "anonymous class in a message" => read(
            ClassInfo::new("class@anonymous\0/work/x.php:1$0")
                .property(PropertyInfo::new("p").typed("int")),
            "p",
        ),
        "anonymous child class in a message" => call(
            ClassInfo::new("Base@anonymous\0/work/x.php:1$1")
                .extends(&base())
                .method(MethodInfo::new("m").parameter(ParameterInfo::new("i").typed("int"))),
            "m",
            &[Value::from("x")],
        ),
        "get_debug_type of an anonymous class" => Ok(Value::Array(PhpArray::list(
            [
                "class@anonymous\0a",
                "Base@anonymous\0b",
                "stdClass@anonymous\0c",
                "Countable@anonymous\0d",
            ]
            .map(|class| {
                Value::Object(Fixture::object(ClassInfo::new(class)))
                    .debug_type()
                    .into()
            }),
        ))),
        other => panic!("no case {other}"),
    }
}

#[rstest]
fn engine_checks(recorded: &Json) {
    for case in recorded["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        // a write case gives null on success, as the recorder's closures do
        let actual = run(|| case_result(name));
        assert_eq!(actual, recorded_shape(&case["result"]), "{name}");
    }
}

/// A lazy ghost whose initializer throws (`newLazyGhost()`): PHP runs the
/// initializer on the first property access, and the access throws what
/// the initializer threw (symfony/json-streamer
/// `LazyInstantiatorTest::testInitializerErrorPropagates`).
#[derive(Debug)]
struct FailingGhost(Fixture);

impl PhpObject for FailingGhost {
    fn class(&self) -> &str {
        self.0.class()
    }

    fn properties(&self) -> PhpArray {
        self.0.properties()
    }

    fn class_info(&self) -> Option<&ClassInfo> {
        self.0.class_info()
    }

    fn property_store(&self) -> Option<&PropertyStore> {
        self.0.property_store()
    }

    fn initialize_lazy(&self) -> Result<(), Thrown> {
        Err(Thrown::new("DomainException", "initializer failed", 0))
    }
}

#[test]
fn lazy_initializer_errors_go_to_property_access() {
    let mut info = ClassInfo::new("App\\Ghost");
    info.properties.push(
        PropertyInfo::new("id")
            .typed("int")
            .default_value(Value::Int(1)),
    );
    let store = PropertyStore::new(&info);
    let ghost = new_object(FailingGhost(Fixture { info, store }));
    for result in [
        engine::read_property(&ghost, "id").map(|_| ()),
        engine::write_property(&ghost, "id", Value::Int(2)),
        engine::isset_property(&ghost, "id").map(|_| ()),
    ] {
        let thrown = result.unwrap_err();
        assert_eq!(
            ("DomainException", "initializer failed"),
            (thrown.class.as_str(), &*thrown.message.to_string_lossy())
        );
    }
}
