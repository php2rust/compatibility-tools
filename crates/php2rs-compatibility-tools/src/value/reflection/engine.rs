//! What the engine checks when code outside a class (global scope) calls
//! a method or reads or writes a property: visibility, argument count,
//! parameter, return and property types in coercive mode, `readonly`,
//! asymmetric visibility, property hooks, and the magic methods `__get`,
//! `__set`, `__isset` and `__call`. Messages are PHP 8.4's, with
//! ", called in FILE on line N" left out.
//!
//! An object takes part through [`PhpObject::class_info`] and
//! [`PhpObject::property_store`]; an object without a class description
//! falls back to its own [`PhpObject::call_method`], [`PhpObject::property`]
//! and [`PhpObject::set_property`].
//!
//! A `TypeError` raised at the boundary of a call (an argument or the
//! return value of the method called) carries one frame in its `trace`
//! property, `['function' => $method, 'class' => $declaringClass]`, as
//! PHP's first trace frame names the function whose boundary failed.
//!
//! Upstream: none
//!
//! [`PhpObject::class_info`]: crate::value::PhpObject::class_info
//! [`PhpObject::property_store`]: crate::value::PhpObject::property_store
//! [`PhpObject::call_method`]: crate::value::PhpObject::call_method
//! [`PhpObject::property`]: crate::value::PhpObject::property
//! [`PhpObject::set_property`]: crate::value::PhpObject::set_property

use std::str;

use crate::value::array::{Key, PhpArray};
use crate::value::error_handler::{self, ErrorLevel};
use crate::value::reflection::class::{
    ClassInfo, MethodInfo, ParameterKind, PropertyInfo, Visibility, display_class_name,
};
use crate::value::reflection::store::PropertyStore;
use crate::value::reflection::types::{self, Mismatch, Scope, Type};
use crate::value::value::{Object, Thrown, Value};

fn error(message: String) -> Thrown {
    Thrown::new("Error", message, 0)
}

fn type_error(message: String) -> Thrown {
    Thrown::new("TypeError", message, 0)
}

/// The frame a boundary `TypeError` carries.
fn with_frame(thrown: Thrown, method: &MethodInfo) -> Thrown {
    let mut frame = PhpArray::new();
    frame.insert("function", Value::string(method.name.as_str()));
    frame.insert("class", Value::string(method.class.as_str()));
    frame.insert("type", Value::string("->"));
    thrown.with_property("trace", Value::Array(PhpArray::list([Value::Array(frame)])))
}

/// The function and class of a `TypeError`'s first trace frame, when the
/// engine raised it at a call boundary.
pub fn boundary_frame(thrown: &Thrown) -> Option<(String, String)> {
    let Some(Value::Array(trace)) = thrown.property("trace") else {
        return None;
    };
    let Some((_, Value::Array(frame))) = trace.first() else {
        return None;
    };
    let text = |key: &str| match frame.get(&Key::from(key)) {
        Some(Value::String(s)) => Some(s.to_string_lossy().into_owned()),
        _ => None,
    };
    Some((text("function")?, text("class")?))
}

/// A method's name in messages: `Class::method`, or only the class name
/// for an anonymous class (PHP's message stops at the NUL byte in it).
fn function_label(method: &MethodInfo) -> String {
    if method.class.contains('\0') {
        display_class_name(&method.class).to_owned()
    } else {
        format!("{}::{}", method.class, method.name)
    }
}

fn scope<'a>(class: &'a ClassInfo, declaring: &'a str, object: &'a Object) -> Scope<'a> {
    let parent = if declaring == class.name {
        class.parent()
    } else {
        None
    };
    Scope {
        declaring_class: declaring,
        parent_class: parent,
        called_class: object.class(),
    }
}

/// Passes `value` through `ty`: the value to use, a `Mismatch`, or what a
/// deprecation handler threw.
fn check(ty: &Type, value: &Value, scope: Scope<'_>) -> Result<Value, Result<Thrown, Mismatch>> {
    types::coerce(ty, value, scope)
}

/// `$object->$name(...$arguments)` from global scope.
pub fn call(object: &Object, name: &str, arguments: &[Value]) -> Result<Value, Thrown> {
    let Some(class) = object.class_info() else {
        return object.call_method(name, arguments).unwrap_or_else(|| {
            Err(error(format!(
                "Call to undefined method {}::{name}()",
                display_class_name(object.class())
            )))
        });
    };
    let method = class.get_method(name);
    let magic_call = || {
        let args = Value::Array(PhpArray::list(arguments.iter().cloned()));
        call_body(object, "__call", &[Value::string(name), args])
    };
    let Some(method) = method else {
        if class.has_method("__call") {
            return magic_call();
        }
        return Err(error(format!(
            "Call to undefined method {}::{name}()",
            class.display_name()
        )));
    };
    if method.visibility != Visibility::Public {
        if class.has_method("__call") {
            return magic_call();
        }
        return Err(error(format!(
            "Call to {} method {}::{}() from global scope",
            method.visibility.as_str(),
            display_class_name(&method.class),
            method.name
        )));
    }
    let required = method.number_of_required_parameters();
    if arguments.len() < required {
        let exactly = required == method.parameters.len()
            || method.parameters.last().map(|p| p.kind) == Some(ParameterKind::Variadic)
                && required + 1 == method.parameters.len();
        return Err(Thrown::new(
            "ArgumentCountError",
            format!(
                "Too few arguments to function {}::{}(), {} passed and {} {required} expected",
                display_class_name(&method.class),
                method.name,
                arguments.len(),
                if exactly { "exactly" } else { "at least" },
            ),
            0,
        ));
    }
    let scope = scope(class, &method.class, object);
    let mut passed = Vec::with_capacity(arguments.len());
    for (index, argument) in arguments.iter().enumerate() {
        let parameter = method.parameters.get(index).or_else(|| {
            method
                .parameters
                .last()
                .filter(|p| p.kind == ParameterKind::Variadic)
        });
        let Some(Some(ty)) = parameter.map(|p| p.ty.as_ref()) else {
            passed.push(argument.clone());
            continue;
        };
        match check(ty, argument, scope) {
            Ok(value) => passed.push(value),
            Err(Ok(thrown)) => return Err(thrown),
            Err(Err(Mismatch)) => {
                let parameter_name = parameter.map_or("", |p| p.name.as_str());
                let thrown = type_error(format!(
                    "{}(): Argument #{} (${parameter_name}) must be of type {}, {} given",
                    function_label(method),
                    index + 1,
                    ty.for_messages(scope),
                    argument.value_name()
                ));
                return Err(with_frame(thrown, method));
            }
        }
    }
    let result = call_body(object, &method.name, &passed)?;
    let Some(ty) = &method.return_type else {
        return Ok(result);
    };
    if matches!(ty, Type::Named(n) if n == "void" || n == "never") {
        return Ok(Value::Null);
    }
    match check(ty, &result, scope) {
        Ok(value) => Ok(value),
        Err(Ok(thrown)) => Err(thrown),
        Err(Err(Mismatch)) => {
            let thrown = type_error(format!(
                "{}(): Return value must be of type {}, {} returned",
                function_label(method),
                ty.for_messages(scope),
                result.value_name()
            ));
            Err(with_frame(thrown, method))
        }
    }
}

/// Runs the method body the object implements.
fn call_body(object: &Object, name: &str, arguments: &[Value]) -> Result<Value, Thrown> {
    object.call_method(name, arguments).unwrap_or_else(|| {
        Err(error(format!(
            "Call to undefined method {}::{name}()",
            display_class_name(object.class())
        )))
    })
}

/// The declared property `name` as code outside the class sees it.
fn declared<'a>(class: &'a ClassInfo, name: &str) -> Option<&'a PropertyInfo> {
    class.get_property(name).filter(|p| !p.is_static())
}

/// `$object->$name` from global scope.
pub fn read_property(object: &Object, name: &str) -> Result<Value, Thrown> {
    object.initialize_lazy()?;
    let store = object.property_store();
    let Some(class) = object.class_info() else {
        if let Some(store) = store {
            if let Some(value) = store.get(name) {
                return Ok(value);
            }
        } else if let Some(value) = object.try_property(name.as_bytes())? {
            return Ok(value);
        }
        return undefined_property(object.class(), name);
    };
    let has_get = class.has_method("__get");
    if let Some(property) = declared(class, name) {
        if property.visibility != Visibility::Public {
            if has_get {
                return call_body(object, "__get", &[Value::string(name)]);
            }
            return Err(error(format!(
                "Cannot access {} property {}::${name}",
                property.visibility.as_str(),
                display_class_name(&property.class)
            )));
        }
        if property.hooks.has_get() || property.is_virtual() {
            return object.hook(name, None).unwrap_or(Ok(Value::Null));
        }
        if let Some(value) = store.and_then(|s| s.get(name)) {
            return Ok(value);
        }
        if let Some(result) = get_unset(object, name) {
            return result;
        }
        if property.ty.is_some() {
            return Err(error(format!(
                "Typed property {}::${name} must not be accessed before initialization",
                display_class_name(&property.class)
            )));
        }
        // An untyped property that was unset().
        if has_get {
            return call_body(object, "__get", &[Value::string(name)]);
        }
        return undefined_property(&class.name, name);
    }
    if let Some(value) = store.and_then(|s| s.get(name)) {
        return Ok(value);
    }
    if has_get {
        return call_body(object, "__get", &[Value::string(name)]);
    }
    if store.is_none()
        && let Some(value) = object.try_property(name.as_bytes())?
    {
        return Ok(value);
    }
    undefined_property(&class.name, name)
}

/// `__get($name)` for the declared property `name` that `unset()` took
/// away (from any scope: `ReflectionProperty::getValue()` too), its result
/// passed through the property's type. `None` when the property was not
/// unset or the class has no `__get()`.
pub fn get_unset(object: &Object, name: &str) -> Option<Result<Value, Thrown>> {
    let class = object.class_info()?;
    if !class.has_method("__get") || !object.property_store()?.was_unset(name) {
        return None;
    }
    let property = class.get_property(name)?;
    let value = match call_body(object, "__get", &[Value::string(name)]) {
        Ok(value) => value,
        Err(thrown) => return Some(Err(thrown)),
    };
    let Some(ty) = &property.ty else {
        return Some(Ok(value));
    };
    Some(
        match check(ty, &value, scope(class, &property.class, object)) {
            Ok(value) => Ok(value),
            Err(Ok(thrown)) => Err(thrown),
            Err(Err(Mismatch)) => Err(type_error(format!(
                "Value of type {} returned from {}::__get() must be compatible with unset property {}::${name} of type {}",
                value.debug_type(),
                display_class_name(&property.class),
                display_class_name(&property.class),
                ty.for_messages(scope(class, &property.class, object))
            ))),
        },
    )
}

fn undefined_property(class: &str, name: &str) -> Result<Value, Thrown> {
    error_handler::trigger(
        ErrorLevel::Warning,
        format!("Undefined property: {}::${name}", display_class_name(class)),
    )?;
    Ok(Value::Null)
}

/// `$object->$name = $value` from global scope.
pub fn write_property(object: &Object, name: &str, value: Value) -> Result<(), Thrown> {
    write_property_in(object, name, value, false)
}

/// `$object->$name = $value` from global scope, in a file with
/// `declare(strict_types=1)`: a typed property takes its own type only
/// (and an int for a float).
pub fn write_property_strict(object: &Object, name: &str, value: Value) -> Result<(), Thrown> {
    write_property_in(object, name, value, true)
}

fn write_property_in(
    object: &Object,
    name: &str,
    value: Value,
    strict: bool,
) -> Result<(), Thrown> {
    object.initialize_lazy()?;
    let store = object.property_store();
    let Some(class) = object.class_info() else {
        if let Some(store) = store {
            store.set(name, value);
            return Ok(());
        }
        return object
            .set_property(name.as_bytes(), value)
            .unwrap_or_else(|| {
                Err(error(format!(
                    "Cannot create dynamic property {}::${name}",
                    display_class_name(object.class())
                )))
            });
    };
    let has_set = class.has_method("__set");
    let Some(property) = declared(class, name) else {
        if store.is_some_and(|s| s.contains(name)) {
            if let Some(store) = store {
                store.set(name, value);
            }
            return Ok(());
        }
        if has_set {
            return call_body(object, "__set", &[Value::string(name), value]).map(drop);
        }
        return create_dynamic(object, class, name, value);
    };
    let owner = display_class_name(&property.class);
    if property.visibility != Visibility::Public {
        if has_set {
            return call_body(object, "__set", &[Value::string(name), value]).map(drop);
        }
        return Err(error(format!(
            "Cannot access {} property {owner}::${name}",
            property.visibility.as_str()
        )));
    }
    if property.is_virtual() && !property.hooks.has_set() {
        return Err(error(format!("Property {owner}::${name} is read-only")));
    }
    let set_visibility = if property.is_private_set() {
        Some("private(set)")
    } else if property.is_protected_set() {
        Some("protected(set)")
    } else {
        None
    };
    if let Some(set_visibility) = set_visibility {
        let readonly = if property.is_readonly() {
            " readonly"
        } else {
            ""
        };
        return Err(error(format!(
            "Cannot modify {set_visibility}{readonly} property {owner}::${name} from global scope"
        )));
    }
    if property.is_readonly() && store.is_some_and(|s| s.contains(name)) {
        return Err(error(format!(
            "Cannot modify readonly property {owner}::${name}"
        )));
    }
    let value = match &property.ty {
        None => value,
        Some(ty) => match if strict {
            types::check_strict(ty, &value, scope(class, &property.class, object)).map_err(Err)
        } else {
            check(ty, &value, scope(class, &property.class, object))
        } {
            Ok(value) => value,
            Err(Ok(thrown)) => return Err(thrown),
            Err(Err(Mismatch)) => {
                return Err(type_error(format!(
                    "Cannot assign {} to property {owner}::${name} of type {}",
                    value.value_name(),
                    ty.for_messages(scope(class, &property.class, object))
                )));
            }
        },
    };
    if property.hooks.has_set() {
        return object
            .hook(name, Some(value))
            .unwrap_or(Ok(Value::Null))
            .map(drop);
    }
    match store {
        Some(store) => {
            store.set(name, value);
            Ok(())
        }
        None => object
            .set_property(name.as_bytes(), value)
            .unwrap_or(Ok(())),
    }
}

fn create_dynamic(
    object: &Object,
    class: &ClassInfo,
    name: &str,
    value: Value,
) -> Result<(), Thrown> {
    if !class.dynamic_properties.allowed() {
        error_handler::trigger(
            ErrorLevel::Deprecated,
            format!(
                "Creation of dynamic property {}::${name} is deprecated",
                class.display_name()
            ),
        )?;
    }
    match object.property_store() {
        Some(store) => {
            store.set(name, value);
            Ok(())
        }
        None => object
            .set_property(name.as_bytes(), value)
            .unwrap_or_else(|| {
                Err(error(format!(
                    "Cannot create dynamic property {}::${name}",
                    class.display_name()
                )))
            }),
    }
}

/// `isset($object->$name)` from global scope.
pub fn isset_property(object: &Object, name: &str) -> Result<bool, Thrown> {
    object.initialize_lazy()?;
    let store = object.property_store();
    let Some(class) = object.class_info() else {
        return Ok(match store {
            Some(store) => store.get(name).is_some_and(|v| !v.is_null()),
            None => object.try_property(name.as_bytes())?.is_some(),
        });
    };
    let accessible = declared(class, name).is_none_or(|p| p.visibility == Visibility::Public);
    if accessible {
        if let Some(property) = declared(class, name)
            && (property.hooks.has_get() || property.is_virtual())
        {
            let value = object.hook(name, None).unwrap_or(Ok(Value::Null))?;
            return Ok(!value.is_null());
        }
        if let Some(value) = store.and_then(|s| s.get(name)) {
            return Ok(!value.is_null());
        }
    }
    if class.has_method("__isset") {
        return Ok(call_body(object, "__isset", &[Value::string(name)])?.is_truthy());
    }
    Ok(false)
}

/// `property_exists($object, $name)`: a property the class declares (any
/// visibility) or one the object holds.
pub fn property_exists(object: &Object, name: &str) -> bool {
    if let Some(class) = object.class_info()
        && class.has_property(name)
    {
        return true;
    }
    match object.property_store() {
        Some(store) => store.contains(name),
        None => object.properties().contains_key(&Key::from(name)),
    }
}

/// `array_key_exists($name, (array) $object)` for a name without NUL
/// bytes: an initialized public property or a dynamic one.
pub fn in_array_cast(object: &Object, name: &str) -> bool {
    let Some(store) = object.property_store() else {
        return object.properties().contains_key(&Key::from(name));
    };
    if !store.contains(name) {
        return false;
    }
    object
        .class_info()
        .and_then(|class| declared(class, name))
        .is_none_or(|p| p.visibility == Visibility::Public)
}

/// The object's public property values, as `get_object_vars()` gives them
/// from global scope (initialized ones and dynamic ones).
pub fn public_properties(class: &ClassInfo, store: &PropertyStore) -> PhpArray {
    let mut public = PhpArray::new();
    for (key, value) in store.to_array().iter() {
        let name = key.bytes();
        let hidden = str::from_utf8(&name)
            .ok()
            .and_then(|n| declared(class, n))
            .is_some_and(|p| p.visibility != Visibility::Public);
        if !hidden {
            public.insert(key.clone(), value.clone());
        }
    }
    public
}
