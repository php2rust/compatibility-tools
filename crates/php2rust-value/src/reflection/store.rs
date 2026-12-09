//! The property values of one object: declared properties (a typed one
//! without a default stays uninitialized, absent here, until it is set)
//! and dynamic ones, in the order PHP keeps them. The class's own code
//! reads and writes it directly; code outside the class goes through
//! [`crate::reflection::engine`], which applies visibility, types and
//! magic methods.
//!
//! Upstream: none

use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use crate::array::{Key, PhpArray};
use crate::reflection::class::ClassInfo;
use crate::value::Value;

/// One object's property values, by name.
#[derive(Debug, Default)]
pub struct PropertyStore {
    values: RwLock<PhpArray>,
}

impl PropertyStore {
    /// The values a new object of `class` starts with (see
    /// [`crate::reflection::PropertyInfo::initial_value`]), its parents'
    /// private properties included. One name holds one value: a parent's
    /// private property that the class declares again is not kept apart.
    pub fn new(class: &ClassInfo) -> Self {
        let mut values = PhpArray::new();
        for property in class
            .properties
            .iter()
            .chain(&class.parent_private_properties)
        {
            if values.contains_key(&property.name.as_str().into()) {
                continue;
            }
            if let Some(value) = property.initial_value() {
                values.insert(property.name.as_str(), value);
            }
        }
        Self::from_array(values)
    }

    /// A store holding `values` (`(object) $array` for `stdClass`).
    pub const fn from_array(values: PhpArray) -> Self {
        Self {
            values: RwLock::new(values),
        }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "every write replaces one entry whole, so a panic cannot leave the array half-written"
    )]
    fn read(&self) -> RwLockReadGuard<'_, PhpArray> {
        self.values.read().unwrap_or_else(PoisonError::into_inner)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "every write replaces one entry whole, so a panic cannot leave the array half-written"
    )]
    fn write(&self) -> RwLockWriteGuard<'_, PhpArray> {
        self.values.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The value of `name`, `None` when it is uninitialized or not set.
    pub fn get(&self, name: &str) -> Option<Value> {
        self.read().get(&Key::from(name)).cloned()
    }

    /// The value of the property whose name is the bytes `name`.
    pub fn get_bytes(&self, name: &[u8]) -> Option<Value> {
        self.read().get(&Key::from_bytes(name)).cloned()
    }

    /// Whether `name` holds a value (`null` included).
    pub fn contains(&self, name: &str) -> bool {
        self.read().contains_key(&Key::from(name))
    }

    /// Sets `name` to `value`.
    pub fn set(&self, name: &str, value: Value) {
        self.write().insert(name, value);
    }

    /// Sets the property whose name is the bytes `name`.
    pub fn set_bytes(&self, name: &[u8], value: Value) {
        self.write().insert(Key::from_bytes(name), value);
    }

    /// `unset($this->name)`: the property becomes uninitialized.
    pub fn unset(&self, name: &str) {
        self.write().remove(&Key::from(name));
    }

    /// Every value, by name, in order.
    pub fn to_array(&self) -> PhpArray {
        self.read().clone()
    }
}

/// A copy holds the same values (PHP's `clone` of the object).
impl Clone for PropertyStore {
    fn clone(&self) -> Self {
        Self::from_array(self.to_array())
    }
}

impl PartialEq for PropertyStore {
    fn eq(&self, other: &Self) -> bool {
        self.to_array() == other.to_array()
    }
}
