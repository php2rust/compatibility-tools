//! Built-in PHP object kinds: `stdClass`, enum cases, `\Closure` and
//! `\Stringable` objects, and the `(array)` / `(object)` casts between
//! arrays and `stdClass`.

#[expect(
    clippy::disallowed_types,
    reason = "shared enum declarations and closures; see the items that use it"
)]
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{LazyLock, PoisonError, RwLock, RwLockWriteGuard};
use std::{fmt, mem};

use crate::value::array::{Key, PhpArray};
use crate::value::deep_clone::{DeepCloner, NotInstantiable};
use crate::value::ops::to_int;
use crate::value::reflection::{ClassInfo, DynamicProperties, MethodInfo, PropertyStore};
use crate::value::string::PhpString;
use crate::value::value::{Object, PhpObject, Thrown, Value, new_object};

/// `stdClass`: dynamic public properties. Property names are kept as
/// array keys, so `(object) ['0' => 1]` and back gives the int key `0`,
/// as PHP 7.2+ does.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StdClass {
    properties: PropertyStore,
}

impl StdClass {
    pub const CLASS: &'static str = "stdClass";

    /// `(object) $array`.
    pub const fn from_array(properties: PhpArray) -> Self {
        Self {
            properties: PropertyStore::from_array(properties),
        }
    }

    /// `(object) $array` as a value.
    pub fn object(properties: PhpArray) -> Value {
        Value::new_object(Self::from_array(properties))
    }
}

impl PhpObject for StdClass {
    fn deep_clone(&self, cloner: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(Self::from_array(
            cloner.array(&self.properties.to_array())?,
        )))
    }

    fn class(&self) -> &str {
        Self::CLASS
    }

    fn properties(&self) -> PhpArray {
        self.properties.to_array()
    }

    fn property(&self, name: &[u8]) -> Option<Value> {
        self.properties.get_bytes(name).filter(|v| !v.is_null())
    }

    fn property_store(&self) -> Option<&PropertyStore> {
        Some(&self.properties)
    }

    fn class_info(&self) -> Option<&ClassInfo> {
        static INFO: LazyLock<ClassInfo> = LazyLock::new(|| {
            let mut info = ClassInfo::new(StdClass::CLASS).internal();
            info.dynamic_properties = DynamicProperties::Internal;
            info
        });
        Some(&INFO)
    }
}

/// An object of any other class: its class name and properties, as
/// `unserialize()` and recorded vectors produce them.
#[derive(Debug, Clone, PartialEq)]
pub struct GenericObject {
    class: String,
    properties: PhpArray,
}

impl GenericObject {
    pub fn new(class: impl Into<String>, properties: PhpArray) -> Self {
        Self {
            class: class.into(),
            properties,
        }
    }
}

impl PhpObject for GenericObject {
    fn deep_clone(&self, cloner: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(Self {
            class: self.class.clone(),
            properties: cloner.array(&self.properties)?,
        }))
    }

    fn class(&self) -> &str {
        &self.class
    }

    fn properties(&self) -> PhpArray {
        self.properties.clone()
    }
}

/// `ArrayObject`: an object wrapping an array (its storage).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArrayObject {
    storage: Storage,
    flags: Flags,
}

impl ArrayObject {
    pub const CLASS: &'static str = "ArrayObject";
    /// `STD_PROP_LIST`: `(array)` and `var_dump()` show the properties,
    /// not the storage.
    pub const STD_PROP_LIST: i64 = 1;
    /// `ARRAY_AS_PROPS`: entries can be read as properties.
    pub const ARRAY_AS_PROPS: i64 = 2;

    pub const fn new(storage: PhpArray) -> Self {
        Self::with_flags(storage, 0)
    }

    /// `new ArrayObject($storage, $flags)`.
    pub const fn with_flags(storage: PhpArray, flags: i64) -> Self {
        Self {
            storage: Storage::new(storage),
            flags: Flags::new(flags),
        }
    }

    /// `getFlags()`.
    pub fn flags(&self) -> i64 {
        self.flags.get()
    }

    /// `getArrayCopy()`, which is also what iterating it gives.
    pub fn storage(&self) -> PhpArray {
        self.storage.get()
    }
}

impl PhpObject for ArrayObject {
    fn deep_clone(&self, cloner: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(Self::with_flags(
            cloner.array(&self.storage.get())?,
            self.flags.get(),
        )))
    }

    fn class(&self) -> &str {
        Self::CLASS
    }

    /// `(array)` of an `ArrayObject` gives its storage, or its (here no)
    /// properties with `STD_PROP_LIST`.
    fn properties(&self) -> PhpArray {
        array_like_properties(&self.storage, &self.flags)
    }

    fn debug_info(&self) -> Option<PhpArray> {
        let mut info = PhpArray::new();
        info.insert("\0ArrayObject\0storage", Value::Array(self.storage()));
        Some(info)
    }

    fn instance_of(&self, class: &str) -> bool {
        array_like_instance_of(class, "IteratorAggregate")
    }

    fn methods(&self) -> Vec<String> {
        [
            "__construct",
            "offsetExists",
            "offsetGet",
            "offsetSet",
            "offsetUnset",
            "append",
            "getArrayCopy",
            "count",
            "getFlags",
            "setFlags",
            "asort",
            "ksort",
            "uasort",
            "uksort",
            "natsort",
            "natcasesort",
            "unserialize",
            "serialize",
            "__serialize",
            "__unserialize",
            "__debugInfo",
            "getIterator",
            "exchangeArray",
            "setIteratorClass",
            "getIteratorClass",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        if name.eq_ignore_ascii_case("getIteratorClass") {
            return Some(Ok(Value::from(ArrayIterator::CLASS)));
        }
        if name.eq_ignore_ascii_case("getIterator") {
            return Some(Ok(Value::new_object(ArrayIterator::new(self.storage()))));
        }
        if name.eq_ignore_ascii_case("exchangeArray") {
            let array = arguments.first()?.as_array()?.clone();
            return Some(Ok(Value::Array(self.storage.replace(array))));
        }
        flags_call(&self.storage, &self.flags, name, arguments)
            .or_else(|| array_like_call(&self.storage, name, arguments))
    }

    /// Its storage entries are not properties.
    fn property(&self, _name: &[u8]) -> Option<Value> {
        None
    }

    fn offset_get(&self, offset: &Value) -> Option<Result<Value, Thrown>> {
        Some(Ok(array_offset(&self.storage.get(), offset)))
    }

    fn offset_exists(&self, offset: &Value) -> Option<Result<bool, Thrown>> {
        Some(Ok(array_offset_exists(&self.storage.get(), offset)))
    }

    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        Some(Ok(
            i64::try_from(self.storage.get().len()).unwrap_or(i64::MAX)
        ))
    }

    fn traverse(&self) -> Option<Result<Vec<(Value, Value)>, Thrown>> {
        Some(Ok(array_pairs(&self.storage.get())))
    }

    fn offset_set(&self, offset: Option<&Value>, value: Value) -> Option<Result<(), Thrown>> {
        Some(self.storage.offset_set(offset, value))
    }

    fn offset_unset(&self, offset: &Value) -> Option<Result<(), Thrown>> {
        self.storage.offset_unset(offset);
        Some(Ok(()))
    }
}

/// `ArrayIterator`: an iterator over an array (its storage).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArrayIterator {
    storage: Storage,
    flags: Flags,
    position: Position,
}

impl ArrayIterator {
    pub const CLASS: &'static str = "ArrayIterator";

    pub const fn new(storage: PhpArray) -> Self {
        Self::with_flags(storage, 0)
    }

    /// `new ArrayIterator($storage, $flags)`.
    pub const fn with_flags(storage: PhpArray, flags: i64) -> Self {
        Self {
            storage: Storage::new(storage),
            flags: Flags::new(flags),
            position: Position::new(0),
        }
    }

    /// `getFlags()`.
    pub fn flags(&self) -> i64 {
        self.flags.get()
    }

    /// `getArrayCopy()`.
    pub fn storage(&self) -> PhpArray {
        self.storage.get()
    }

    /// The key and the value at the position, or `None` after the end.
    fn entry(&self) -> Option<(Value, Value)> {
        let storage = self.storage.get();
        let (key, value) = storage.iter().nth(self.position.get())?;
        Some((key.to_value(), value.clone()))
    }

    /// `seek($offset)`. One that is out of range leaves the iterator at its
    /// end.
    fn seek(&self, offset: i64) -> Result<(), Thrown> {
        let length = self.storage.get().len();
        match usize::try_from(offset) {
            Ok(position) if position < length => {
                self.position.set(position);
                Ok(())
            }
            _ => {
                self.position.set(length);
                let message = format!("Seek position {offset} is out of range");
                Err(Thrown::new("OutOfBoundsException", message, 0))
            }
        }
    }

    /// The methods of `SeekableIterator`.
    fn iterator_call(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        Some(Ok(match name.to_ascii_lowercase().as_str() {
            "rewind" => {
                self.position.set(0);
                Value::Null
            }
            "valid" => Value::Bool(self.entry().is_some()),
            "key" => self.entry().map_or(Value::Null, |(key, _)| key),
            "current" => self.entry().map_or(Value::Null, |(_, value)| value),
            "next" => {
                if self.entry().is_some() {
                    self.position.set(self.position.get() + 1);
                }
                Value::Null
            }
            "seek" => {
                let offset = arguments.first().map_or(0, to_int);
                return Some(self.seek(offset).map(|()| Value::Null));
            }
            _ => return None,
        }))
    }

    /// `offsetUnset($offset)`, which keeps the iterator at its entry. Without
    /// that entry, it is at the next one.
    fn remove(&self, offset: &Value) {
        let position = self.position.get();
        let index = Key::from_value(offset).and_then(|key| {
            self.storage
                .get()
                .iter()
                .position(|(other, _)| *other == key)
        });
        self.storage.offset_unset(offset);
        if index.is_some_and(|index| index < position) {
            self.position.set(position - 1);
        }
    }
}

impl PhpObject for ArrayIterator {
    fn deep_clone(&self, cloner: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        Ok(new_object(Self::with_flags(
            cloner.array(&self.storage.get())?,
            self.flags.get(),
        )))
    }

    fn class(&self) -> &str {
        Self::CLASS
    }

    fn properties(&self) -> PhpArray {
        array_like_properties(&self.storage, &self.flags)
    }

    fn debug_info(&self) -> Option<PhpArray> {
        let mut info = PhpArray::new();
        info.insert("\0ArrayIterator\0storage", Value::Array(self.storage()));
        Some(info)
    }

    fn instance_of(&self, class: &str) -> bool {
        array_like_instance_of(class, "SeekableIterator") || matches!(class, "Iterator")
    }

    fn methods(&self) -> Vec<String> {
        [
            "__construct",
            "offsetExists",
            "offsetGet",
            "offsetSet",
            "offsetUnset",
            "append",
            "getArrayCopy",
            "count",
            "getFlags",
            "setFlags",
            "asort",
            "ksort",
            "uasort",
            "uksort",
            "natsort",
            "natcasesort",
            "unserialize",
            "serialize",
            "__serialize",
            "__unserialize",
            "__debugInfo",
            "rewind",
            "current",
            "key",
            "next",
            "valid",
            "seek",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        if name.eq_ignore_ascii_case("offsetUnset") {
            self.remove(arguments.first()?);
            return Some(Ok(Value::Null));
        }
        self.iterator_call(name, arguments)
            .or_else(|| flags_call(&self.storage, &self.flags, name, arguments))
            .or_else(|| array_like_call(&self.storage, name, arguments))
    }

    fn property(&self, _name: &[u8]) -> Option<Value> {
        None
    }

    fn offset_get(&self, offset: &Value) -> Option<Result<Value, Thrown>> {
        Some(Ok(array_offset(&self.storage.get(), offset)))
    }

    fn offset_exists(&self, offset: &Value) -> Option<Result<bool, Thrown>> {
        Some(Ok(array_offset_exists(&self.storage.get(), offset)))
    }

    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        Some(Ok(
            i64::try_from(self.storage.get().len()).unwrap_or(i64::MAX)
        ))
    }

    fn traverse(&self) -> Option<Result<Vec<(Value, Value)>, Thrown>> {
        Some(Ok(array_pairs(&self.storage.get())))
    }

    fn offset_set(&self, offset: Option<&Value>, value: Value) -> Option<Result<(), Thrown>> {
        Some(self.storage.offset_set(offset, value))
    }

    fn offset_unset(&self, offset: &Value) -> Option<Result<(), Thrown>> {
        self.remove(offset);
        Some(Ok(()))
    }
}

fn array_like_instance_of(class: &str, iterator: &str) -> bool {
    matches!(
        class.trim_start_matches('\\'),
        "ArrayAccess" | "Countable" | "Traversable" | "Serializable"
    ) || class.trim_start_matches('\\') == iterator
}

/// The place of an `ArrayIterator` in its array.
#[derive(Debug, Default)]
struct Position(AtomicUsize);

impl Position {
    const fn new(position: usize) -> Self {
        Self(AtomicUsize::new(position))
    }

    fn get(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    fn set(&self, position: usize) {
        self.0.store(position, Ordering::Relaxed);
    }
}

impl Clone for Position {
    fn clone(&self) -> Self {
        Self::new(self.get())
    }
}

/// `==` of PHP compares the arrays, not the places.
impl PartialEq for Position {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The flags of an `ArrayObject` or `ArrayIterator`, which `setFlags()`
/// changes in place.
#[derive(Debug, Default)]
struct Flags(AtomicI64);

impl Flags {
    const fn new(flags: i64) -> Self {
        Self(AtomicI64::new(flags))
    }

    fn get(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }

    fn set(&self, flags: i64) {
        self.0.store(flags, Ordering::Relaxed);
    }
}

impl Clone for Flags {
    fn clone(&self) -> Self {
        Self::new(self.get())
    }
}

impl PartialEq for Flags {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

/// `(array)`: the storage, or no entries with `STD_PROP_LIST`.
fn array_like_properties(storage: &Storage, flags: &Flags) -> PhpArray {
    if flags.get() & ArrayObject::STD_PROP_LIST == 0 {
        storage.get()
    } else {
        PhpArray::new()
    }
}

/// `getFlags()`, `setFlags()` and `__serialize()` (`[flags, storage,
/// members, iterator class]`, no members and no class here).
fn flags_call(
    storage: &Storage,
    flags: &Flags,
    name: &str,
    arguments: &[Value],
) -> Option<Result<Value, Thrown>> {
    Some(Ok(match name.to_ascii_lowercase().as_str() {
        "getflags" => Value::Int(flags.get()),
        "setflags" => {
            flags.set(arguments.first().map_or(0, to_int));
            Value::Null
        }
        "__serialize" => Value::Array(PhpArray::list([
            Value::Int(flags.get()),
            Value::Array(storage.get()),
            Value::Array(PhpArray::new()),
            Value::Null,
        ])),
        _ => return None,
    }))
}

/// The array an `ArrayObject` or `ArrayIterator` wraps, which
/// `offsetSet()` and `offsetUnset()` change in place.
#[derive(Debug, Default)]
struct Storage(RwLock<PhpArray>);

impl Storage {
    const fn new(array: PhpArray) -> Self {
        Self(RwLock::new(array))
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "every write replaces one entry whole, so a panic cannot leave the array half-written"
    )]
    fn get(&self) -> PhpArray {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "every write replaces one entry whole, so a panic cannot leave the array half-written"
    )]
    fn write(&self) -> RwLockWriteGuard<'_, PhpArray> {
        self.0.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// `$storage[$offset] = $value`, or `$storage[] = $value`.
    fn offset_set(&self, offset: Option<&Value>, value: Value) -> Result<(), Thrown> {
        let mut array = self.write();
        match offset.and_then(Key::from_value) {
            Some(key) => array.insert(key, value),
            None if offset.is_none_or(Value::is_null) => {
                if array.push(value).is_err() {
                    return Err(Thrown::new(
                        "Error",
                        "Cannot add element to the array as the next element is already occupied",
                        0,
                    ));
                }
            }
            None => return Err(Thrown::new("TypeError", "Illegal offset type", 0)),
        }
        Ok(())
    }

    /// Takes another array, and gives the one before.
    fn replace(&self, array: PhpArray) -> PhpArray {
        mem::replace(&mut self.write(), array)
    }

    fn offset_unset(&self, offset: &Value) {
        if let Some(key) = Key::from_value(offset) {
            self.write().remove(&key);
        }
    }
}

impl Clone for Storage {
    fn clone(&self) -> Self {
        Self::new(self.get())
    }
}

impl PartialEq for Storage {
    fn eq(&self, other: &Self) -> bool {
        self.get() == other.get()
    }
}

fn array_like_call(
    container: &Storage,
    name: &str,
    arguments: &[Value],
) -> Option<Result<Value, Thrown>> {
    let storage = &container.get();
    let first = arguments.first().cloned().unwrap_or_default();
    Some(Ok(match name.to_ascii_lowercase().as_str() {
        "offsetset" => {
            let value = arguments.get(1).cloned().unwrap_or_default();
            // The method adds an entry for a null key.
            let offset = Some(&first).filter(|offset| !offset.is_null());
            let result = container.offset_set(offset, value);
            return Some(result.map(|()| Value::Null));
        }
        "append" => {
            let result = container.offset_set(None, first);
            return Some(result.map(|()| Value::Null));
        }
        "offsetunset" => {
            container.offset_unset(&first);
            Value::Null
        }
        "getarraycopy" => Value::Array(storage.clone()),
        "count" => Value::Int(i64::try_from(storage.len()).unwrap_or(i64::MAX)),
        "offsetget" => array_offset(storage, &first),
        // The method counts a null entry; `isset()` does not.
        "offsetexists" => {
            Value::Bool(Key::from_value(&first).is_some_and(|key| storage.get(&key).is_some()))
        }
        _ => return None,
    }))
}

fn array_offset(storage: &PhpArray, offset: &Value) -> Value {
    Key::from_value(offset)
        .and_then(|k| storage.get(&k).cloned())
        .unwrap_or_default()
}

fn array_offset_exists(storage: &PhpArray, offset: &Value) -> bool {
    // isset(): a null entry counts as missing
    Key::from_value(offset)
        .and_then(|k| storage.get(&k))
        .is_some_and(|v| !v.is_null())
}

fn array_pairs(storage: &PhpArray) -> Vec<(Value, Value)> {
    storage
        .iter()
        .map(|(k, v)| (k.to_value(), v.clone()))
        .collect()
}

/// An enum's cases in declaration order: each name and backing value.
pub type EnumDeclaration = [(String, Option<Value>)];

/// A case of a PHP enum. Cases are singletons in PHP, so `===` compares
/// the class and the case name.
///
/// A case made by [`EnumCase::declare`] (or registered with
/// [`crate::value::constants::Registry::define_enum`]) knows its enum's cases, so
/// the static methods `cases()`, and for a backed enum `from()` and
/// `tryFrom()`, can be called on it as PHP allows (`$case->cases()`).
#[expect(
    clippy::disallowed_types,
    reason = "the cases of one enum share their declaration, as PHP enum cases are singletons of one class"
)]
#[derive(Debug, Clone, PartialEq)]
pub struct EnumCase {
    class: String,
    name: String,
    /// The backing value of a backed enum (`->value`).
    value: Option<Value>,
    /// The enum's cases in declaration order, when known.
    declaration: Option<Arc<EnumDeclaration>>,
}

impl EnumCase {
    pub fn new(class: impl Into<String>, name: impl Into<String>, value: Option<Value>) -> Self {
        Self {
            class: class.into(),
            name: name.into(),
            value,
            declaration: None,
        }
    }

    /// The cases of `enum $class { case ...; }`, in declaration order, each
    /// knowing the others.
    #[expect(
        clippy::disallowed_types,
        reason = "the cases of one enum share their declaration, as PHP enum cases are singletons of one class"
    )]
    pub fn declare(class: &str, cases: &[(String, Option<Value>)]) -> Vec<Self> {
        let declaration: Arc<EnumDeclaration> = cases.to_vec().into();
        cases
            .iter()
            .map(|(name, value)| Self {
                class: class.to_owned(),
                name: name.clone(),
                value: value.clone(),
                declaration: Some(declaration.clone()),
            })
            .collect()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub const fn value(&self) -> Option<&Value> {
        self.value.as_ref()
    }

    #[expect(
        clippy::disallowed_types,
        reason = "a PHP object is a handle: every copy of the value refers to the same instance"
    )]
    pub fn object(self) -> Object {
        Arc::new(self)
    }

    /// `$class::cases()`, when the declaration is known.
    pub fn cases(&self) -> Option<Vec<Object>> {
        let declaration = self.declaration.as_ref()?;
        Some(
            Self::declare(&self.class, declaration)
                .into_iter()
                .map(Self::object)
                .collect(),
        )
    }
}

impl PhpObject for EnumCase {
    fn class(&self) -> &str {
        &self.class
    }

    fn properties(&self) -> PhpArray {
        let mut properties = PhpArray::new();
        properties.insert("name", Value::from(self.name.as_str()));
        if let Some(value) = &self.value {
            properties.insert("value", value.clone());
        }
        properties
    }

    fn instance_of(&self, class: &str) -> bool {
        let class = class.trim_start_matches('\\');
        class.eq_ignore_ascii_case(&self.class)
            || class.eq_ignore_ascii_case("UnitEnum")
            || (self.value.is_some() && class.eq_ignore_ascii_case("BackedEnum"))
    }

    fn methods(&self) -> Vec<String> {
        match (&self.declaration, &self.value) {
            (None, _) => Vec::new(),
            (Some(_), None) => vec!["cases".to_owned()],
            (Some(_), Some(_)) => ["cases", "from", "tryFrom"].map(str::to_owned).to_vec(),
        }
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let cases = self.cases()?;
        let method = name.to_ascii_lowercase();
        if method == "cases" {
            return Some(Ok(Value::Array(PhpArray::list(
                cases.into_iter().map(Value::Object),
            ))));
        }
        if self.value.is_none() || !matches!(method.as_str(), "from" | "tryfrom") {
            return None;
        }
        let argument = arguments.first().cloned().unwrap_or(Value::Null);
        let result = backed_enum_from(&self.class, &cases, &argument)?;
        Some(match (method.as_str(), result) {
            (_, Ok(case)) => Ok(Value::Object(case)),
            ("tryfrom", Err(EnumFromError::ValueError(_))) => Ok(Value::Null),
            ("tryfrom", Err(e)) => Err(Thrown::new(
                e.class(),
                PhpString::from(String::from_utf8_lossy(e.message().as_bytes()).replacen(
                    "::from()",
                    "::tryFrom()",
                    1,
                )),
                0,
            )),
            (_, Err(e)) => Err(Thrown::new(e.class(), e.message(), 0)),
        })
    }
}

/// `(array) $value` for objects: their properties; other values as PHP
/// casts them (`null` → `[]`, scalars → `[0 => $value]`).
pub fn to_array(value: &Value) -> PhpArray {
    match value {
        Value::Array(array) => array.clone(),
        Value::Object(object) => object.properties(),
        Value::Null => PhpArray::new(),
        scalar => PhpArray::list([scalar.clone()]),
    }
}

/// An object of a class implementing `\Stringable`: its class name and
/// what `__toString()` returns. It has no public properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringableObject {
    class: String,
    text: PhpString,
}

impl StringableObject {
    pub fn new(class: impl Into<String>, text: impl Into<PhpString>) -> Self {
        Self {
            class: class.into(),
            text: text.into(),
        }
    }

    /// The object as a value.
    pub fn object(class: impl Into<String>, text: impl Into<PhpString>) -> Value {
        Value::new_object(Self::new(class, text))
    }
}

impl PhpObject for StringableObject {
    fn class(&self) -> &str {
        &self.class
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn to_php_string(&self) -> Option<PhpString> {
        Some(self.text.clone())
    }
}

/// The function a [`Closure`] runs: its arguments, and what it returns or
/// throws.
pub type ClosureFn = dyn Fn(&[Value]) -> Result<Value, Thrown> + Send + Sync;

/// A `\Closure`: a Rust function taking PHP values. Cloning the value
/// gives the same closure, as PHP's objects are handles.
#[expect(
    clippy::disallowed_types,
    reason = "a PHP closure is an object: copies of the value share the instance"
)]
#[derive(Clone)]
pub struct Closure {
    function: Arc<ClosureFn>,
    reflection: Option<Arc<MethodInfo>>,
}

impl Closure {
    pub const CLASS: &'static str = "Closure";

    /// A closure that does not throw.
    pub fn new(f: impl Fn(&[Value]) -> Value + Send + Sync + 'static) -> Self {
        Self::throwing(move |arguments| Ok(f(arguments)))
    }

    /// The closure with what `new \ReflectionFunction($closure)` tells: its
    /// parameters and its return type. A closure that Rust code makes does
    /// not know them by itself. They change nothing in a call.
    #[expect(
        clippy::disallowed_types,
        reason = "a PHP closure is an object: copies of the value share the instance"
    )]
    #[must_use]
    pub fn with_reflection(mut self, function: MethodInfo) -> Self {
        self.reflection = Some(Arc::new(function));
        self
    }

    /// `new \ReflectionFunction($closure)`, when the code that made the
    /// closure gave it ([`Self::with_reflection`]).
    pub fn reflection(&self) -> Option<&MethodInfo> {
        self.reflection.as_deref()
    }

    /// A closure that can throw.
    #[expect(
        clippy::disallowed_types,
        reason = "a PHP closure is an object: copies of the value share the instance"
    )]
    pub fn throwing(f: impl Fn(&[Value]) -> Result<Value, Thrown> + Send + Sync + 'static) -> Self {
        Self {
            function: Arc::new(f),
            reflection: None,
        }
    }

    /// A closure that does not throw, as a value.
    pub fn object(f: impl Fn(&[Value]) -> Value + Send + Sync + 'static) -> Value {
        Value::new_object(Self::new(f))
    }

    /// A closure that can throw, as a value.
    pub fn throwing_object(
        f: impl Fn(&[Value]) -> Result<Value, Thrown> + Send + Sync + 'static,
    ) -> Value {
        Value::new_object(Self::throwing(f))
    }

    /// `$closure(...$arguments)`: what the function returns or throws.
    pub fn call(&self, arguments: &[Value]) -> Result<Value, Thrown> {
        (self.function)(arguments)
    }
}

impl fmt::Debug for Closure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Closure")
    }
}

impl PhpObject for Closure {
    fn class(&self) -> &str {
        Self::CLASS
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    /// `__invoke()`, which PHP gives every closure.
    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        name.eq_ignore_ascii_case("__invoke")
            .then(|| self.call(arguments))
    }
}

/// Why `BackedEnum::from()` threw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnumFromError {
    /// A `\TypeError`: the argument does not coerce to the backing type.
    TypeError(String),
    /// A `\ValueError`: no case has that backing value. The message holds
    /// the value's bytes.
    ValueError(PhpString),
}

impl EnumFromError {
    pub const fn class(&self) -> &'static str {
        match self {
            Self::TypeError(_) => "TypeError",
            Self::ValueError(_) => "ValueError",
        }
    }

    pub fn message(&self) -> PhpString {
        match self {
            Self::TypeError(message) => PhpString::from(message.as_str()),
            Self::ValueError(message) => message.clone(),
        }
    }
}

/// `$class::from($value)` for a backed enum whose `cases` are given, called
/// from code without `strict_types` (PHP's coercive mode). An int-backed enum takes
/// an int, a bool, a float that fits in an int, or a numeric string with
/// the same rules; a fraction is dropped (PHP's `E_DEPRECATED` "Implicit
/// conversion ... loses precision" is not reproduced). A string-backed
/// enum takes `string|int`: an int, a bool or a float that fits in an int
/// (truncated) as the int's decimal digits, any other float as PHP prints
/// it (`"1.0E+20"`, `"NAN"`), a `\Stringable` as its string. `None` when
/// the cases are not a backed enum's.
#[expect(
    clippy::cast_possible_truncation,
    reason = "PHP's int and float conversions and comparisons"
)]
pub fn backed_enum_from(
    class: &str,
    cases: &[Object],
    value: &Value,
) -> Option<Result<Object, EnumFromError>> {
    use crate::value::numeric::{Number, float_to_string, numeric_value};

    let backing = |c: &Object| {
        c.downcast_ref::<EnumCase>()
            .and_then(EnumCase::value)
            .cloned()
    };
    let int_backed = match cases.iter().find_map(backing)? {
        Value::Int(_) => true,
        Value::String(_) => false,
        _ => return None,
    };
    let type_error = |given: &Value| {
        let wanted = if int_backed { "int" } else { "string|int" };
        Err(EnumFromError::TypeError(format!(
            "{class}::from(): Argument #1 ($value) must be of type {wanted}, {} given",
            given.debug_type()
        )))
    };
    // A float that fits in an int (in [-2^63, 2^63)), truncated.
    let float_int = |f: f64| {
        (-9.223_372_036_854_776e18..9.223_372_036_854_776e18)
            .contains(&f)
            .then_some(f as i64)
    };
    let wanted = if int_backed {
        let int = match value {
            Value::Int(i) => Some(*i),
            Value::Bool(b) => Some(i64::from(*b)),
            Value::Float(f) => float_int(*f),
            Value::String(s) => match numeric_value(s.as_bytes()) {
                Some(Number::Int(i)) => Some(i),
                Some(Number::Float(f)) => float_int(f),
                None => None,
            },
            _ => None,
        };
        match int {
            Some(i) => Value::Int(i),
            None => return Some(type_error(value)),
        }
    } else {
        let text = match value {
            Value::String(s) => s.clone(),
            Value::Int(i) => PhpString::from(i.to_string()),
            Value::Bool(b) => PhpString::from(if *b { "1" } else { "0" }),
            Value::Float(f) => match float_int(*f) {
                Some(i) => PhpString::from(i.to_string()),
                None => PhpString::from(float_to_string(*f)),
            },
            Value::Object(o) => match o.to_php_string() {
                Some(text) => text,
                None => return Some(type_error(value)),
            },
            _ => return Some(type_error(value)),
        };
        Value::String(text)
    };
    let found = cases
        .iter()
        .find(|c| backing(c).is_some_and(|v| v.identical(&wanted)));
    Some(if let Some(case) = found {
        Ok(case.clone())
    } else {
        let mut message = match &wanted {
            Value::Int(i) => i.to_string().into_bytes(),
            Value::String(s) => [b"\"".as_slice(), s.as_bytes(), b"\""].concat(),
            _ => Vec::new(),
        };
        message.extend_from_slice(
            format!(" is not a valid backing value for enum {class}").as_bytes(),
        );
        Err(EnumFromError::ValueError(PhpString::from(message)))
    })
}

/// `$object instanceof $class`: the object's own class, a parent or an
/// interface (names match without case; a leading `\\` is ignored).
pub fn is_instance(object: &dyn PhpObject, class: &str) -> bool {
    let class = class.trim_start_matches('\\');
    if object.class().eq_ignore_ascii_case(class) {
        return true;
    }
    if let Some(info) = object.class_info()
        && info.is_a(class)
    {
        return true;
    }
    object.instance_of(class)
}
