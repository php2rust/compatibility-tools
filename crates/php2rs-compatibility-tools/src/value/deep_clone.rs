//! A deep copy of a value's object graph, the copy var-exporter's
//! `DeepCloner` (symfony/polyfill-deepclone's `deepclone_to_array()` and
//! `deepclone_from_array()`) makes, so that a cache holds a value that
//! later changes to the original objects do not reach.
//!
//! Scalars, `null`, enum cases and arrays of those are static: they are
//! kept as they are. An object is copied once per graph (two references
//! to one object give two references to one copy) by its
//! [`PhpObject::deep_clone`](crate::value::PhpObject::deep_clone); a class that does not implement it cannot
//! be copied, and the copy fails with the polyfill's
//! `NotInstantiableException` message, `Type "<class>" is not
//! instantiable.`. A resource fails with `Type "<type> resource" is not
//! instantiable.`. `stdClass`, generic objects, `ArrayObject` and
//! `ArrayIterator` copy their properties; so can any object whose state
//! is PHP values. Written from the polyfill's documented behaviour; a
//! cycle between mutable objects is the implementing class's concern.
//!
//! Upstream: none

use std::{error, fmt};

use crate::value::array::PhpArray;
use crate::value::object::EnumCase;
use crate::value::stream::get_resource_type;
use crate::value::string::PhpString;
use crate::value::value::{Object, Value, same_object};

/// A value that cannot be deep-copied: the message of var-exporter's
/// `NotInstantiableTypeException`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotInstantiable(pub PhpString);

impl NotInstantiable {
    /// `Type "<type>" is not instantiable.`
    pub fn of_type(type_name: &str) -> Self {
        Self(PhpString::from(format!(
            "Type \"{type_name}\" is not instantiable."
        )))
    }
}

impl fmt::Display for NotInstantiable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&String::from_utf8_lossy(self.0.as_bytes()))
    }
}

impl error::Error for NotInstantiable {}

/// One deep copy: the objects copied so far, so each is copied once.
#[derive(Default)]
pub struct DeepCloner {
    copies: Vec<(Object, Object)>,
}

impl DeepCloner {
    pub fn new() -> Self {
        Self::default()
    }

    /// The copy of `value`.
    pub fn value(&mut self, value: &Value) -> Result<Value, NotInstantiable> {
        match value {
            Value::Array(array) => self.array(array).map(Value::Array),
            Value::Object(object) => self.object(object).map(Value::Object),
            Value::Resource(resource) => Err(NotInstantiable::of_type(&format!(
                "{} resource",
                get_resource_type(resource)
            ))),
            _ => Ok(value.clone()),
        }
    }

    /// The copy of `array`: each element copied, keys and order kept.
    pub fn array(&mut self, array: &PhpArray) -> Result<PhpArray, NotInstantiable> {
        if is_static_array(array) {
            return Ok(array.clone());
        }
        let mut copy = PhpArray::new();
        for (key, element) in array.iter() {
            copy.insert(key.clone(), self.value(element)?);
        }
        Ok(copy)
    }

    /// The copy of `object`: an enum case is itself; an object met before
    /// in this copy is its first copy.
    pub fn object(&mut self, object: &Object) -> Result<Object, NotInstantiable> {
        if object.downcast_ref::<EnumCase>().is_some() {
            return Ok(object.clone());
        }
        if let Some((_, copy)) = self.copies.iter().find(|(o, _)| same_object(o, object)) {
            return Ok(copy.clone());
        }
        let copy = object.deep_clone(self)?;
        self.copies.push((object.clone(), copy.clone()));
        Ok(copy)
    }
}

/// `new DeepCloner($value)` then `clone()`: a deep copy of `value`.
pub fn deep_clone(value: &Value) -> Result<Value, NotInstantiable> {
    DeepCloner::new().value(value)
}

/// `DeepCloner::isStaticValue()`: whether `value` needs no copy (scalars,
/// `null`, enum cases, and arrays of those).
pub fn is_static(value: &Value) -> bool {
    match value {
        Value::Array(array) => is_static_array(array),
        Value::Object(object) => object.downcast_ref::<EnumCase>().is_some(),
        Value::Resource(_) => false,
        _ => true,
    }
}

fn is_static_array(array: &PhpArray) -> bool {
    array.iter().all(|(_, v)| is_static(v))
}
