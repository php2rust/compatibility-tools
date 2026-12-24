//! A model of PHP's class reflection and of the checks the engine makes
//! when code outside a class calls a method or touches a property.
//! Components that find methods and properties by name (Symfony's
//! `PropertyAccess` and `PropertyInfo`, Twig, Form) read classes through it.
//!
//! - [`class`]: what `ReflectionClass` and its friends report.
//! - [`types`]: declared types, their canonical strings and coercion.
//! - [`store`]: one object's property values.
//! - [`engine`]: calls and property access from global scope.
//!
//! Upstream: none

pub mod class;
pub mod engine;
pub mod store;
pub mod types;

pub use class::{
    Binding, ClassInfo, DynamicProperties, Hooks, MethodInfo, ParameterInfo, ParameterKind,
    PropertyInfo, PropertyKind, Visibility, display_class_name,
};
pub use store::PropertyStore;
pub use types::Type;
