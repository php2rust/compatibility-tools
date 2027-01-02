//! PHP values.

use std::any::Any;
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
use std::sync::Arc;
use std::{cmp, error, fmt, ptr};

use crate::value::args::Parameter;
use crate::value::array::{Key, PhpArray};
use crate::value::deep_clone::{DeepCloner, NotInstantiable};
use crate::value::iteration::{Foreach, Keys, PhpIterator};
use crate::value::numeric::float_to_string;
use crate::value::object::EnumCase;
use crate::value::reflection::{ClassInfo, PropertyStore};
use crate::value::stream::Resource;
use crate::value::string;
use crate::value::string::PhpString;

/// A PHP object. Objects are handles: cloning an `Object` gives the same
/// object, and `===` compares handles.
pub trait PhpObject: Any + Send + Sync + fmt::Debug {
    /// The class name, as `get_class()` gives it.
    fn class(&self) -> &str;

    /// The properties in declaration order, as `(array) $object` and
    /// `get_object_vars()` list them for public properties.
    fn properties(&self) -> PhpArray;

    /// The properties that code outside the class can read, which
    /// `json_encode()` writes. By default they are those of
    /// [`PhpObject::properties`] without a mangled name (one that starts with
    /// NUL). A class whose `properties()` gives its private properties by
    /// their plain names has to leave them out here.
    fn public_properties(&self) -> PhpArray {
        let mut public = PhpArray::new();
        for (name, value) in self.properties().iter() {
            if !matches!(name, Key::Str(name) if name.as_bytes().first() == Some(&0)) {
                public.insert(name.clone(), value.clone());
            }
        }
        public
    }

    /// Lets go of the values that the object holds, and gives them to the
    /// caller, who drops them. [`super::request_objects::free`] calls it at
    /// the end of a request, for an object that is in a ring of objects.
    fn release(&self) -> Vec<Value> {
        Vec::new()
    }

    /// `serialize()` for a class that implements `\Serializable`: the
    /// payload, which `serialize()` writes as `C:`; `None` for any other
    /// class.
    fn serializable(&self) -> Option<PhpString> {
        None
    }

    /// `__serialize()`: the array `serialize()` writes for the object, its
    /// keys as they are (an integer key stays `i:N;`, where a property
    /// name is always a string); `None` for a class without the method,
    /// whose [`PhpObject::properties`] are written.
    fn magic_serialize(&self) -> Option<PhpArray> {
        None
    }

    /// What `__serialize()` throws, for a class that refuses to be
    /// serialized with an exception of its own; `None` for a class that
    /// does not throw. `serialize()` asks before the object is written.
    fn serialize_exception(&self) -> Option<Thrown> {
        None
    }

    /// What `var_dump()` shows in place of the properties: the array of
    /// `__debugInfo()`, or what a built-in class shows of its private state.
    /// A name such as `"\0Class\0name"` is a private property. `None` for a
    /// class that shows its [`PhpObject::properties`].
    fn debug_info(&self) -> Option<PhpArray> {
        None
    }

    /// `(string) $object` for a class that implements `\Stringable`
    /// (`__toString()`); `None` for any other class.
    fn to_php_string(&self) -> Option<PhpString> {
        None
    }

    /// `$object instanceof \Stringable`, without calling `__toString()`.
    fn is_stringable(&self) -> bool {
        self.to_php_string().is_some()
    }

    /// `jsonSerialize()` for a class that implements `\JsonSerializable`:
    /// the value `json_encode()` writes in the object's place, or what the
    /// method threw; `None` for any other class.
    fn json_serialize(&self) -> Option<Result<Value, Thrown>> {
        None
    }

    /// `$object instanceof $class` for a parent class or an interface
    /// (`ArrayAccess`, `Countable`, `Traversable`, ...); the object's own
    /// class is [`PhpObject::class`].
    fn instance_of(&self, class: &str) -> bool {
        let _ = class;
        false
    }

    /// The public methods, as `get_class_methods()` lists them from
    /// outside the class (declaration order, parents after).
    /// A copy of the object for var-exporter's `DeepCloner`
    /// ([`crate::value::deep_clone`]): a new instance whose PHP values are copied
    /// through `cloner`. By default the class cannot be copied, as the
    /// polyfill refuses a class it cannot instantiate.
    fn deep_clone(&self, cloner: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        let _ = cloner;
        Err(NotInstantiable::of_type(self.class()))
    }

    fn methods(&self) -> Vec<String> {
        Vec::new()
    }

    /// Whether all objects of this [`PhpObject::class`] have the same
    /// [`PhpObject::methods`], as in PHP. A caller can then read them one
    /// time for the class. By default this is not known.
    fn methods_are_of_class(&self) -> bool {
        false
    }

    /// `$object->$name(...$arguments)` for a public method (PHP matches
    /// method names without case); `None` when there is no such method.
    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let _ = (name, arguments);
        None
    }

    /// The parameters of the public method `name`, for calls with named
    /// arguments ([`crate::value::args::bind`]); `None` when they are not known.
    fn method_parameters(&self, name: &str) -> Option<Vec<Parameter>> {
        let _ = name;
        None
    }

    /// `$object->$name` for a property readable from outside the class
    /// (`isset()` semantics: a null property reads as unset); `None` when
    /// there is none.
    fn property(&self, name: &[u8]) -> Option<Value> {
        self.properties().get_bytes(name).cloned()
    }

    /// Whether [`PhpObject::properties`] has the property `name`. Override it
    /// for a class that knows this without an array of all its properties.
    fn has_property(&self, name: &[u8]) -> bool {
        self.properties().get_bytes(name).is_some()
    }

    /// `isset($object->$name) ? $object->$name : null`, as Twig's
    /// `getAttribute()` reads a property: `None` when it is not set, or
    /// what a magic `__isset()` or `__get()` throws. Override it for a
    /// class whose magic methods can throw; by default it is
    /// [`PhpObject::property`], which cannot.
    fn try_property(&self, name: &[u8]) -> Result<Option<Value>, Thrown> {
        Ok(self.property(name))
    }

    /// `$object[$offset]` for a class implementing `\ArrayAccess`
    /// (`offsetGet()`); `None` for any other class.
    fn offset_get(&self, offset: &Value) -> Option<Result<Value, Thrown>> {
        let _ = offset;
        None
    }

    /// `isset($object[$offset])` for a class implementing `\ArrayAccess`
    /// (`offsetExists()`); `None` for any other class.
    fn offset_exists(&self, offset: &Value) -> Option<Result<bool, Thrown>> {
        let _ = offset;
        None
    }

    /// `$object[$offset] = $value` (`$object[] = $value` when `offset` is
    /// `None`) for a class implementing `\ArrayAccess` (`offsetSet()`);
    /// `None` for any other class.
    fn offset_set(&self, offset: Option<&Value>, value: Value) -> Option<Result<(), Thrown>> {
        let _ = (offset, value);
        None
    }

    /// `unset($object[$offset])` for a class implementing `\ArrayAccess`
    /// (`offsetUnset()`); `None` for any other class.
    fn offset_unset(&self, offset: &Value) -> Option<Result<(), Thrown>> {
        let _ = offset;
        None
    }

    /// The class's description ([`crate::value::reflection`]): its parents,
    /// methods with their signatures, and properties. `None` for a class
    /// that does not describe itself; [`crate::value::reflection::engine`] then
    /// falls back to [`PhpObject::call_method`], [`PhpObject::property`]
    /// and [`PhpObject::set_property`].
    fn class_info(&self) -> Option<&ClassInfo> {
        None
    }

    /// The object's property values, for a class that keeps them in a
    /// [`PropertyStore`]; [`crate::value::reflection::engine`] reads and writes
    /// them with PHP's checks.
    fn property_store(&self) -> Option<&PropertyStore> {
        None
    }

    /// Runs a lazy object's initializer (PHP 8.4 `newLazyGhost()`,
    /// `newLazyProxy()`) before [`crate::value::reflection::engine`] reads,
    /// writes or tests one of its properties; what the initializer threw
    /// goes to the caller, as PHP's property access throws it. `Ok` for
    /// an object that is not lazy.
    fn initialize_lazy(&self) -> Result<(), Thrown> {
        Ok(())
    }

    /// `$object->$name = $value` for an object without a
    /// [`PhpObject::property_store`] (an internal class with its own
    /// property handlers); `None` when it has no such property handler.
    fn set_property(&self, name: &[u8], value: Value) -> Option<Result<(), Thrown>> {
        let _ = (name, value);
        None
    }

    /// The `get` hook of the property `name` (PHP 8.4) when `value` is
    /// `None`, else its `set` hook with `value`; `None` when the
    /// property has no such hook.
    fn hook(&self, name: &str, value: Option<Value>) -> Option<Result<Value, Thrown>> {
        let _ = (name, value);
        None
    }

    /// `count($object)` for a class implementing `\Countable`; `None` for
    /// any other class.
    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        None
    }

    /// `foreach ($object as $key => $value)` for a class implementing
    /// `\Traversable`: the pairs in order; `None` for any other class.
    /// By default, every pair of [`PhpObject::iterator`].
    fn traverse(&self) -> Option<Result<Vec<(Value, Value)>, Thrown>> {
        let iterator = match self.iterator()? {
            Ok(iterator) => iterator,
            Err(thrown) => return Some(Err(thrown)),
        };
        Some(Foreach::new(iterator, Keys::With).collect())
    }

    /// The `\Iterator` that `foreach` steps through, one call at a time
    /// ([`crate::value::iteration::foreach`]): the object itself for an
    /// `\Iterator`, what `getIterator()` gives for an
    /// `\IteratorAggregate` (or what it threw); `None` for a class that is
    /// not `\Traversable` or only implements [`PhpObject::traverse`].
    fn iterator(&self) -> Option<Result<Box<dyn PhpIterator>, Thrown>> {
        None
    }

    /// For an object of a user class that extends an internal class
    /// (`class Child extends \DateTime`), the part of it the internal
    /// class keeps (the date), which that class's functions read; `None`
    /// for any other object.
    fn internal_parent(&self) -> Option<&dyn PhpObject> {
        None
    }

    /// The class's own comparison, for `==`, `<`, `<=>` and the others
    /// against `other` (PHP's dates compare their instants, whatever the
    /// zone or class): `Some(order)`, or `None` to compare as plain objects
    /// (same class: property by property; else uncomparable).
    fn compare_to(&self, other: &dyn PhpObject) -> Option<cmp::Ordering> {
        let _ = other;
        None
    }
}

/// An exception that PHP code threw: its class, message and code, and the
/// exception object itself when there is one.
///
/// PHP's caller catches the very object that was thrown. A port whose
/// exceptions are objects gives it along ([`Thrown::from_object`],
/// [`Thrown::with_object`]), and the one that catches takes
/// [`Thrown::object`] in place of building another.
#[derive(Debug, Clone)]
pub struct Thrown {
    pub class: String,
    pub message: PhpString,
    /// The code when it is an int, else 0: [`Thrown::get_code`] gives the
    /// code of every exception.
    pub code: i64,
    /// The preceding exception, if one was supplied or chained.
    pub previous: Option<Box<Self>>,
    /// The other properties of the exception object, by name. For example,
    /// `OptimisticLockException::getEntity()` reads its entity from here.
    /// This is empty for most exceptions.
    pub properties: PhpArray,
    /// The exception object. The other fields do not follow it: they stay
    /// as they were when the object was given.
    pub object: Option<Object>,
}

/// Two exceptions are equal when they say the same. Whether they are the
/// same object (PHP's `===`) is not compared: ask [`Thrown::object`].
impl PartialEq for Thrown {
    fn eq(&self, other: &Self) -> bool {
        self.class == other.class
            && self.message == other.message
            && self.code == other.code
            && self.previous == other.previous
            && self.properties == other.properties
    }
}

/// The property values compare with `===`. A `NAN` float property is the
/// only value that is not equal to itself, so this is close enough to `Eq`
/// for exceptions.
impl Eq for Thrown {}

impl Thrown {
    pub fn new(class: impl Into<String>, message: impl Into<PhpString>, code: i64) -> Self {
        Self {
            class: class.into(),
            message: message.into(),
            code,
            previous: None,
            properties: PhpArray::new(),
            object: None,
        }
    }

    /// `throw $object`: the class, and what `getMessage()`, `getCode()` and
    /// `getPrevious()` of the object give. A method that it does not have
    /// gives an empty message, the code 0 and no previous exception.
    /// [`Self::properties`] stays empty, except for a code that is no int
    /// ([`Self::with_code`]): they are the object's.
    pub fn from_object(object: Object) -> Self {
        let get = |name| object.call_method(name, &[]).and_then(Result::ok);
        let message = get("getMessage").and_then(|message| message.to_php_string());
        let code = get("getCode").unwrap_or(Value::Int(0));
        let previous = match get("getPrevious") {
            Some(Value::Object(previous)) => Some(Box::new(Self::from_object(previous))),
            _ => None,
        };
        Self {
            previous,
            ..Self::new(object.class(), message.unwrap_or_default(), 0).with_code(code)
        }
        .with_object(object)
    }

    /// Gives the exception its object.
    #[must_use]
    pub fn with_object(mut self, object: Object) -> Self {
        self.object = Some(object);
        self
    }

    /// `getCode()`: an int, or what a class such as `PDOException` puts in
    /// its property `$code`, the text of an SQLSTATE (`HY000`).
    pub fn get_code(&self) -> Value {
        self.property("code")
            .cloned()
            .unwrap_or(Value::Int(self.code))
    }

    /// Sets the code. One that is no int is the property `code`, and the
    /// field [`Self::code`] is 0.
    #[must_use]
    pub fn with_code(mut self, code: impl Into<Value>) -> Self {
        self.properties.remove(&Key::from("code"));
        self.code = 0;
        match code.into() {
            Value::Int(code) => self.code = code,
            code => {
                self.properties.insert("code", code);
            }
        }
        self
    }

    /// Sets the property `name` of the exception object to `value`.
    #[must_use]
    pub fn with_property(mut self, name: &str, value: Value) -> Self {
        self.properties.insert(name, value);
        self
    }

    /// The value of the property `name`, or `None` when it is not set.
    pub fn property(&self, name: &str) -> Option<&Value> {
        self.properties.get(&Key::from(name))
    }

    /// Appends a distinct exception at the end of this exception's chain.
    /// This models PHP throwing a new exception from a `finally` block
    /// while a different exception is already being propagated. An exception
    /// object does not learn of it: its `getPrevious()` stays.
    #[must_use]
    pub fn append_previous(mut self, previous: Self) -> Self {
        let mut tail = &mut self;
        while let Some(ref mut next) = tail.previous {
            tail = next;
        }
        tail.previous = Some(Box::new(previous));
        self
    }
}

impl fmt::Display for Thrown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {}",
            self.class,
            String::from_utf8_lossy(self.message.as_bytes())
        )
    }
}

impl error::Error for Thrown {}

impl dyn PhpObject {
    /// The Rust value behind the object, when it is a `T`.
    pub fn downcast_ref<T: PhpObject>(&self) -> Option<&T> {
        (self as &dyn Any).downcast_ref()
    }
}

/// A handle of an object. A clone is the same object, as in PHP.
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
pub type Object = Arc<dyn PhpObject>;

/// A new PHP object instance holding `object`, as an [`Object`] handle
/// ([`Value::new_object`] gives it as a value).
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
pub fn new_object(object: impl PhpObject) -> Object {
    Arc::new(object)
}

/// Whether `a` and `b` are the same PHP object instance (`===` on objects).
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
pub fn same_object(a: &Object, b: &Object) -> bool {
    ptr::addr_eq(Arc::as_ptr(a), Arc::as_ptr(b))
}

/// `spl_object_id($object)`: as in PHP, no two objects that exist at the
/// same time have the same one, and that of a dropped object can come
/// again. PHP counts from 1; these are addresses.
#[expect(
    clippy::disallowed_types,
    reason = "a PHP object is a handle: every copy of the value refers to the same instance"
)]
pub fn spl_object_id(object: &Object) -> i64 {
    let address = Arc::as_ptr(object).cast::<()>().addr();
    // No address space has more than 63 bits for programs.
    i64::try_from(address).unwrap_or(i64::MAX)
}

/// A PHP value.
#[derive(Clone, Default)]
pub enum Value {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(PhpString),
    Array(PhpArray),
    Object(Object),
    /// A resource: a stream from [`crate::value::stream`].
    Resource(Resource),
}

impl Value {
    /// A new PHP object instance holding `object`.
    #[expect(
        clippy::disallowed_types,
        reason = "a PHP object is a handle: every copy of the value refers to the same instance"
    )]
    pub fn new_object(object: impl PhpObject) -> Self {
        Self::Object(Arc::new(object))
    }

    /// PHP boolean conversion.
    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Null => false,
            Self::Bool(b) => *b,
            Self::Int(i) => *i != 0,
            Self::Float(f) => *f != 0.0,
            Self::String(s) => string::truthy(s.as_bytes()),
            Self::Array(a) => !a.is_empty(),
            Self::Object(_) | Self::Resource(_) => true,
        }
    }

    pub fn string(s: impl Into<PhpString>) -> Self {
        Self::String(s.into())
    }

    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub const fn as_array(&self) -> Option<&PhpArray> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }

    pub const fn as_string(&self) -> Option<&PhpString> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_object(&self) -> Option<&Object> {
        match self {
            Self::Object(o) => Some(o),
            _ => None,
        }
    }

    /// `gettype()`.
    pub fn gettype(&self) -> &'static str {
        match self {
            Self::Null => "NULL",
            Self::Bool(_) => "boolean",
            Self::Int(_) => "integer",
            Self::Float(_) => "double",
            Self::String(_) => "string",
            Self::Array(_) => "array",
            Self::Object(_) => "object",
            Self::Resource(resource) => resource.type_name(),
        }
    }

    /// `is_scalar()`.
    pub const fn is_scalar(&self) -> bool {
        matches!(
            self,
            Self::Bool(_) | Self::Int(_) | Self::Float(_) | Self::String(_)
        )
    }

    /// `get_debug_type()`.
    pub fn debug_type(&self) -> String {
        match self {
            Self::Null => "null".to_owned(),
            Self::Bool(_) => "bool".to_owned(),
            Self::Int(_) => "int".to_owned(),
            Self::Float(_) => "float".to_owned(),
            Self::String(_) => "string".to_owned(),
            Self::Array(_) => "array".to_owned(),
            Self::Object(o) => debug_class_name(o.class()).to_owned(),
            Self::Resource(r) => r.debug_type().to_owned(),
        }
    }

    /// The type name PHP's messages use for a value (`zend_zval_value_name`):
    /// as [`Value::debug_type`], except `true` and `false` for bools
    /// ("must be of type string, true given").
    pub fn value_name(&self) -> String {
        match self {
            Self::Bool(true) => "true".to_owned(),
            Self::Bool(false) => "false".to_owned(),
            Self::Resource(_) => "resource".to_owned(),
            other => other.debug_type(),
        }
    }

    /// `===`. Floats compare as numbers (`NAN !== NAN`, `0.0 === -0.0`).
    #[expect(
        clippy::float_cmp,
        reason = "PHP's int and float conversions and comparisons"
    )]
    pub fn identical(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Null, Self::Null) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a == b,
            (Self::Resource(a), Self::Resource(b)) => a.same(b),
            (Self::Object(a), Self::Object(b)) => {
                same_object(a, b)
                    // Enum cases are singletons in PHP.
                    || matches!(
                        (a.downcast_ref::<EnumCase>(), b.downcast_ref::<EnumCase>()),
                        (Some(x), Some(y)) if x.class() == y.class() && x.name() == y.name()
                    )
            }
            _ => false,
        }
    }

    /// `(string) $value` for scalars, null and resources ("Resource id
    /// #5"); `None` for arrays and objects (PHP warns or fails there).
    pub fn to_php_string(&self) -> Option<PhpString> {
        Some(match self {
            Self::Null | Self::Bool(false) => PhpString::default(),
            Self::Bool(true) => PhpString::from("1"),
            Self::Int(i) => PhpString::from(i.to_string()),
            Self::Float(f) => PhpString::from(float_to_string(*f)),
            Self::String(s) => s.clone(),
            Self::Resource(r) => PhpString::from(format!("Resource id #{}", r.id())),
            Self::Array(_) | Self::Object(_) => return None,
        })
    }

    /// `is_scalar($value) || $value instanceof \Stringable`.
    pub fn is_scalar_or_stringable(&self) -> bool {
        match self {
            Self::Bool(_) | Self::Int(_) | Self::Float(_) | Self::String(_) => true,
            Self::Object(o) => o.to_php_string().is_some(),
            Self::Null | Self::Array(_) | Self::Resource(_) => false,
        }
    }

    /// `(string) $value` for scalars, null and `\Stringable` objects;
    /// `None` for arrays and other objects.
    pub fn to_php_string_or_stringable(&self) -> Option<PhpString> {
        match self {
            Self::Object(o) => o.to_php_string(),
            other => other.to_php_string(),
        }
    }
}

/// `get_debug_type()` of an object of class `class`: an anonymous class
/// (named `Parent@anonymous` + NUL + its file, line and number) is
/// `Parent@anonymous` (or `Interface@anonymous`, `class@anonymous`).
pub fn debug_class_name(class: &str) -> &str {
    const ANONYMOUS: &str = "@anonymous\0";
    match class.find(ANONYMOUS) {
        Some(at) => &class[..at + ANONYMOUS.len() - 1],
        None => class,
    }
}

/// `===`, so `assert_eq!` reads as PHPUnit's `assertSame`.
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.identical(other)
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Int(i) => write!(f, "{i}"),
            Self::Float(x) => write!(f, "{x:?}"),
            Self::String(s) => write!(f, "{s:?}"),
            Self::Array(a) => write!(f, "{a:?}"),
            Self::Object(o) => write!(f, "{o:?}"),
            Self::Resource(r) => write!(f, "{r:?}"),
        }
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

impl From<i64> for Value {
    fn from(i: i64) -> Self {
        Self::Int(i)
    }
}

impl From<f64> for Value {
    fn from(f: f64) -> Self {
        Self::Float(f)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Self::String(s.into())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Self::String(s.into())
    }
}

impl From<PhpString> for Value {
    fn from(s: PhpString) -> Self {
        Self::String(s)
    }
}

impl From<PhpArray> for Value {
    fn from(a: PhpArray) -> Self {
        Self::Array(a)
    }
}

impl From<Key> for Value {
    fn from(k: Key) -> Self {
        k.to_value()
    }
}

/// `[...]` literal: `php_array![1 => "a", "k" => true]` or a list
/// `php_array!["a", "b"]`.
#[macro_export]
macro_rules! php_array {
    () => { $crate::value::PhpArray::new() };
    ($($k:expr => $v:expr),+ $(,)?) => {{
        let mut array = $crate::value::PhpArray::new();
        $( array.insert($crate::value::Key::from($k), $crate::value::Value::from($v)); )+
        array
    }};
    ($($v:expr),+ $(,)?) => {
        $crate::value::PhpArray::list([$($crate::value::Value::from($v)),+])
    };
}
