//! SPL data structures: `SplDoublyLinkedList`, `SplObjectStorage` and
//! `WeakMap`, as PHP objects whose state the methods change in place.
//!
//! Upstream: none

use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, Weak};
use std::{mem, slice};

use crate::value::array::PhpArray;
use crate::value::ops::to_int;
use crate::value::value::{Object, PhpObject, Thrown, Value, same_object};

/// State that methods change through a shared `&self`.
#[derive(Debug, Default)]
struct Shared<T>(RwLock<T>);

impl<T> Shared<T> {
    #[expect(
        clippy::disallowed_methods,
        reason = "every write leaves the state whole, so a panic cannot leave it half-written"
    )]
    fn read(&self) -> RwLockReadGuard<'_, T> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "every write leaves the state whole, so a panic cannot leave it half-written"
    )]
    fn write(&self) -> RwLockWriteGuard<'_, T> {
        self.0.write().unwrap_or_else(PoisonError::into_inner)
    }
}

fn int(n: usize) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn first(arguments: &[Value]) -> Value {
    arguments.first().cloned().unwrap_or_default()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

fn not_object(method: &str, value: &Value) -> Thrown {
    Thrown::new(
        "TypeError",
        format!(
            "{method}(): Argument #1 ($object) must be of type object, {} given",
            value.debug_type()
        ),
        0,
    )
}

/// `SplDoublyLinkedList`: a list of values and its iterator mode.
#[derive(Debug, Default)]
pub struct SplDoublyLinkedList {
    items: Shared<Vec<Value>>,
    mode: Shared<i64>,
}

impl SplDoublyLinkedList {
    pub const CLASS: &'static str = "SplDoublyLinkedList";
    /// `IT_MODE_LIFO`: iterate from the last value to the first.
    pub const IT_MODE_LIFO: i64 = 2;
    /// `IT_MODE_FIFO`: iterate from the first value to the last.
    pub const IT_MODE_FIFO: i64 = 0;
    /// `IT_MODE_DELETE`: iterating removes the values.
    pub const IT_MODE_DELETE: i64 = 1;
    /// `IT_MODE_KEEP`: iterating keeps the values.
    pub const IT_MODE_KEEP: i64 = 0;

    /// An empty list in `IT_MODE_FIFO | IT_MODE_KEEP`.
    pub fn new() -> Self {
        Self::default()
    }

    /// `push($value)`.
    pub fn push(&self, value: Value) {
        self.items.write().push(value);
    }

    /// `pop()`: the last value, removed.
    pub fn pop(&self) -> Option<Value> {
        self.items.write().pop()
    }

    /// `getIteratorMode()`.
    pub fn iterator_mode(&self) -> i64 {
        *self.mode.read()
    }

    /// `setIteratorMode($mode)`.
    pub fn set_iterator_mode(&self, mode: i64) {
        *self.mode.write() = mode;
    }

    /// The pairs `foreach` gives: keys count from the start (FIFO) or the
    /// end (LIFO); in delete mode every FIFO key is 0 and the list is
    /// empty after it.
    pub fn pairs(&self) -> Vec<(Value, Value)> {
        let mode = self.iterator_mode();
        let lifo = mode & Self::IT_MODE_LIFO != 0;
        let delete = mode & Self::IT_MODE_DELETE != 0;
        let items = if delete {
            mem::take(&mut *self.items.write())
        } else {
            self.items.read().clone()
        };
        let count = items.len();
        let mut pairs: Vec<(Value, Value)> = items
            .into_iter()
            .enumerate()
            .map(|(index, value)| (int(if delete && !lifo { 0 } else { index }), value))
            .collect();
        if lifo {
            pairs.reverse();
        }
        debug_assert_eq!(pairs.len(), count, "one pair per value");
        pairs
    }
}

impl PhpObject for SplDoublyLinkedList {
    fn class(&self) -> &str {
        Self::CLASS
    }

    /// `(array)` gives no entries.
    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn debug_info(&self) -> Option<PhpArray> {
        let items = self.items.read().clone();
        let mut info = PhpArray::new();
        info.insert("\0SplDoublyLinkedList\0flags", self.iterator_mode().into());
        info.insert(
            "\0SplDoublyLinkedList\0dllist",
            Value::Array(PhpArray::list(items)),
        );
        Some(info)
    }

    fn instance_of(&self, class: &str) -> bool {
        matches!(
            class.trim_start_matches('\\'),
            "Iterator" | "Traversable" | "Countable" | "ArrayAccess" | "Serializable"
        )
    }

    fn methods(&self) -> Vec<String> {
        names(&[
            "push",
            "pop",
            "count",
            "isEmpty",
            "toArray",
            "getIteratorMode",
            "setIteratorMode",
        ])
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        Some(Ok(match name.to_ascii_lowercase().as_str() {
            "push" => {
                self.push(first(arguments));
                Value::Null
            }
            "pop" => match self.pop() {
                Some(value) => value,
                None => {
                    return Some(Err(Thrown::new(
                        "RuntimeException",
                        "Can't pop from an empty datastructure",
                        0,
                    )));
                }
            },
            "count" => int(self.items.read().len()),
            "isempty" => Value::Bool(self.items.read().is_empty()),
            "toarray" => Value::Array(PhpArray::list(self.items.read().iter().cloned())),
            "getiteratormode" => Value::Int(self.iterator_mode()),
            "setiteratormode" => {
                let mode = to_int(&first(arguments));
                self.set_iterator_mode(mode);
                Value::Int(mode)
            }
            _ => return None,
        }))
    }

    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        Some(Ok(
            i64::try_from(self.items.read().len()).unwrap_or(i64::MAX)
        ))
    }

    fn traverse(&self) -> Option<Result<Vec<(Value, Value)>, Thrown>> {
        Some(Ok(self.pairs()))
    }
}

/// `SplObjectStorage`: objects, each with its data (its "info"), in the
/// order they were first attached, and an iterator position.
#[derive(Debug, Default)]
pub struct SplObjectStorage {
    entries: Shared<Vec<(Object, Value)>>,
    position: Shared<usize>,
}

impl SplObjectStorage {
    pub const CLASS: &'static str = "SplObjectStorage";

    pub fn new() -> Self {
        Self::default()
    }

    /// `attach($object, $info)` / `$storage[$object] = $info`: an object
    /// already there keeps its place and gets the new info.
    pub fn attach(&self, object: Object, info: Value) {
        let mut entries = self.entries.write();
        if let Some(entry) = entries.iter_mut().find(|(o, _)| same_object(o, &object)) {
            entry.1 = info;
        } else {
            entries.push((object, info));
        }
    }

    /// `detach($object)`.
    pub fn detach(&self, object: &Object) {
        self.entries
            .write()
            .retain(|(o, _)| !same_object(o, object));
    }

    /// The objects and their info, in order.
    pub fn entries(&self) -> Vec<(Object, Value)> {
        self.entries.read().clone()
    }

    fn find(&self, object: &Object) -> Option<Value> {
        self.entries
            .read()
            .iter()
            .find(|(o, _)| same_object(o, object))
            .map(|(_, info)| info.clone())
    }

    fn at_position(&self) -> Option<(Object, Value)> {
        let position = *self.position.read();
        self.entries.read().get(position).cloned()
    }

    fn object_argument(method: &str, arguments: &[Value]) -> Result<Object, Thrown> {
        match first(arguments) {
            Value::Object(object) => Ok(object),
            other => Err(not_object(method, &other)),
        }
    }
}

/// Objects with their data, as `var_dump()` shows them.
fn entries_info(entries: Vec<(Object, Value)>, object_name: &str, data_name: &str) -> PhpArray {
    PhpArray::list(entries.into_iter().map(|(object, data)| {
        let mut entry = PhpArray::new();
        entry.insert(object_name, Value::Object(object));
        entry.insert(data_name, data);
        Value::Array(entry)
    }))
}

impl PhpObject for SplObjectStorage {
    fn class(&self) -> &str {
        Self::CLASS
    }

    /// `(array)` gives no entries.
    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn debug_info(&self) -> Option<PhpArray> {
        let mut info = PhpArray::new();
        info.insert(
            "\0SplObjectStorage\0storage",
            Value::Array(entries_info(self.entries(), "obj", "inf")),
        );
        Some(info)
    }

    fn instance_of(&self, class: &str) -> bool {
        matches!(
            class.trim_start_matches('\\'),
            "Iterator"
                | "Traversable"
                | "Countable"
                | "ArrayAccess"
                | "Serializable"
                | "SeekableIterator"
        )
    }

    fn methods(&self) -> Vec<String> {
        names(&[
            "attach",
            "detach",
            "contains",
            "count",
            "getInfo",
            "setInfo",
            "rewind",
            "valid",
            "key",
            "current",
            "next",
            "offsetExists",
            "offsetGet",
            "offsetSet",
            "offsetUnset",
            "__serialize",
        ])
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        let lower = name.to_ascii_lowercase();
        let value =
            match lower.as_str() {
                "attach" | "offsetset" => match Self::object_argument(name, arguments) {
                    Ok(object) => {
                        self.attach(object, arguments.get(1).cloned().unwrap_or_default());
                        Value::Null
                    }
                    Err(e) => return Some(Err(e)),
                },
                "detach" | "offsetunset" => match Self::object_argument(name, arguments) {
                    Ok(object) => {
                        self.detach(&object);
                        Value::Null
                    }
                    Err(e) => return Some(Err(e)),
                },
                "contains" | "offsetexists" => match Self::object_argument(name, arguments) {
                    Ok(object) => Value::Bool(self.find(&object).is_some()),
                    Err(e) => return Some(Err(e)),
                },
                "offsetget" => match Self::object_argument(name, arguments) {
                    Ok(object) => match self.find(&object) {
                        Some(info) => info,
                        None => {
                            return Some(Err(Thrown::new(
                                "UnexpectedValueException",
                                "Object not found",
                                0,
                            )));
                        }
                    },
                    Err(e) => return Some(Err(e)),
                },
                "count" => int(self.entries.read().len()),
                "getinfo" => self.at_position().map_or(Value::Null, |(_, info)| info),
                "setinfo" => {
                    let position = *self.position.read();
                    if let Some(entry) = self.entries.write().get_mut(position) {
                        entry.1 = first(arguments);
                    }
                    Value::Null
                }
                "rewind" => {
                    *self.position.write() = 0;
                    Value::Null
                }
                "valid" => Value::Bool(self.at_position().is_some()),
                "key" => int(*self.position.read()),
                "current" => match self.at_position() {
                    Some((object, _)) => Value::Object(object),
                    None => {
                        return Some(Err(Thrown::new(
                            "RuntimeException",
                            "Called current() on invalid iterator",
                            0,
                        )));
                    }
                },
                "next" => {
                    *self.position.write() += 1;
                    Value::Null
                }
                // [[object, info, object, info...], members]
                "__serialize" => {
                    let flat =
                        PhpArray::list(self.entries.read().iter().flat_map(|(object, info)| {
                            [Value::Object(object.clone()), info.clone()]
                        }));
                    Value::Array(PhpArray::list([
                        Value::Array(flat),
                        Value::Array(PhpArray::new()),
                    ]))
                }
                _ => return None,
            };
        Some(Ok(value))
    }

    fn offset_get(&self, offset: &Value) -> Option<Result<Value, Thrown>> {
        self.call_method("offsetGet", slice::from_ref(offset))
    }

    fn offset_exists(&self, offset: &Value) -> Option<Result<bool, Thrown>> {
        Some(match offset {
            Value::Object(object) => Ok(self.find(object).is_some()),
            other => Err(not_object("SplObjectStorage::offsetExists", other)),
        })
    }

    fn offset_set(&self, offset: Option<&Value>, value: Value) -> Option<Result<(), Thrown>> {
        Some(match offset {
            Some(Value::Object(object)) => {
                self.attach(object.clone(), value);
                Ok(())
            }
            other => Err(not_object(
                "SplObjectStorage::offsetSet",
                other.unwrap_or(&Value::Null),
            )),
        })
    }

    fn offset_unset(&self, offset: &Value) -> Option<Result<(), Thrown>> {
        Some(match offset {
            Value::Object(object) => {
                self.detach(object);
                Ok(())
            }
            other => Err(not_object("SplObjectStorage::offsetUnset", other)),
        })
    }

    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        Some(Ok(
            i64::try_from(self.entries.read().len()).unwrap_or(i64::MAX)
        ))
    }

    /// `foreach` gives the position and the object.
    fn traverse(&self) -> Option<Result<Vec<(Value, Value)>, Thrown>> {
        Some(Ok(self
            .entries
            .read()
            .iter()
            .enumerate()
            .map(|(index, (object, _))| (int(index), Value::Object(object.clone())))
            .collect()))
    }
}

/// `WeakMap`: data keyed by objects it does not keep alive.
#[derive(Debug, Default)]
pub struct WeakMap {
    entries: Shared<Vec<(Weak<dyn PhpObject>, Value)>>,
}

impl WeakMap {
    pub const CLASS: &'static str = "WeakMap";

    pub fn new() -> Self {
        Self::default()
    }

    /// `$map[$object] = $data`: an object already there keeps its place.
    #[expect(
        clippy::disallowed_types,
        reason = "a WeakMap key must not keep its object alive"
    )]
    pub fn set(&self, object: &Object, data: Value) {
        let mut entries = self.entries.write();
        entries.retain(|(key, _)| key.strong_count() > 0);
        if let Some(entry) = entries
            .iter_mut()
            .find(|(key, _)| key.upgrade().is_some_and(|o| same_object(&o, object)))
        {
            entry.1 = data;
        } else {
            entries.push((Arc::downgrade(object), data));
        }
    }

    /// The live objects and their data, in order.
    pub fn entries(&self) -> Vec<(Object, Value)> {
        self.entries
            .read()
            .iter()
            .filter_map(|(key, data)| key.upgrade().map(|object| (object, data.clone())))
            .collect()
    }

    fn find(&self, object: &Object) -> Option<Value> {
        self.entries()
            .into_iter()
            .find(|(o, _)| same_object(o, object))
            .map(|(_, data)| data)
    }

    fn remove(&self, object: &Object) {
        self.entries
            .write()
            .retain(|(key, _)| key.upgrade().is_some_and(|o| !same_object(&o, object)));
    }
}

impl PhpObject for WeakMap {
    fn class(&self) -> &str {
        Self::CLASS
    }

    /// `(array)` gives no entries.
    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn debug_info(&self) -> Option<PhpArray> {
        Some(entries_info(self.entries(), "key", "value"))
    }

    fn instance_of(&self, class: &str) -> bool {
        matches!(
            class.trim_start_matches('\\'),
            "ArrayAccess" | "Countable" | "IteratorAggregate" | "Traversable"
        )
    }

    fn methods(&self) -> Vec<String> {
        names(&[
            "offsetGet",
            "offsetSet",
            "offsetExists",
            "offsetUnset",
            "count",
            "getIterator",
        ])
    }

    fn call_method(&self, name: &str, arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        match name.to_ascii_lowercase().as_str() {
            "count" => Some(Ok(int(self.entries().len()))),
            "offsetget" => self.offset_get(&first(arguments)),
            "offsetexists" => self
                .offset_exists(&first(arguments))
                .map(|found| found.map(Value::Bool)),
            "offsetset" => self
                .offset_set(
                    arguments.first(),
                    arguments.get(1).cloned().unwrap_or_default(),
                )
                .map(|done| done.map(|()| Value::Null)),
            "offsetunset" => self
                .offset_unset(&first(arguments))
                .map(|done| done.map(|()| Value::Null)),
            _ => None,
        }
    }

    fn offset_get(&self, offset: &Value) -> Option<Result<Value, Thrown>> {
        Some(match offset {
            Value::Object(object) => self.find(object).ok_or_else(|| {
                Thrown::new(
                    "Error",
                    format!("Object {} not contained in WeakMap", object.class()),
                    0,
                )
            }),
            _ => Err(Thrown::new("TypeError", "WeakMap key must be an object", 0)),
        })
    }

    /// `isset($map[$object])`: a null value counts as not set.
    fn offset_exists(&self, offset: &Value) -> Option<Result<bool, Thrown>> {
        Some(match offset {
            Value::Object(object) => Ok(self.find(object).is_some_and(|data| !data.is_null())),
            _ => Err(Thrown::new("TypeError", "WeakMap key must be an object", 0)),
        })
    }

    fn offset_set(&self, offset: Option<&Value>, value: Value) -> Option<Result<(), Thrown>> {
        Some(match offset {
            Some(Value::Object(object)) => {
                self.set(object, value);
                Ok(())
            }
            _ => Err(Thrown::new("TypeError", "WeakMap key must be an object", 0)),
        })
    }

    fn offset_unset(&self, offset: &Value) -> Option<Result<(), Thrown>> {
        Some(match offset {
            Value::Object(object) => {
                self.remove(object);
                Ok(())
            }
            _ => Err(Thrown::new("TypeError", "WeakMap key must be an object", 0)),
        })
    }

    fn php_count(&self) -> Option<Result<i64, Thrown>> {
        Some(Ok(i64::try_from(self.entries().len()).unwrap_or(i64::MAX)))
    }

    /// `foreach` gives each live object as the key and its data.
    fn traverse(&self) -> Option<Result<Vec<(Value, Value)>, Thrown>> {
        Some(Ok(self
            .entries()
            .into_iter()
            .map(|(object, data)| (Value::Object(object), data))
            .collect()))
    }
}
