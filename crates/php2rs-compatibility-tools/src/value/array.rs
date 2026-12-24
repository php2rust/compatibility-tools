//! PHP arrays: ordered maps with int and string keys and value semantics
//! (a clone is a copy; writes copy on demand). Written from PHP 8.4's
//! recorded behaviour (tests/data/php.json):
//!
//! - a string key that is a canonical decimal int in range (`"7"`, `"-3"`,
//!   not `"07"`, `"+1"`, `"-0"`, `" 1"`) becomes that int; `true`/`false`
//!   become 1/0 and `null` becomes `""`;
//! - assigning an existing key keeps its place;
//! - appending uses one more than the largest int key ever used (removals
//!   do not lower it, and since PHP 8.3 a negative key counts too: after
//!   -5 comes -4), or 0 if no int key was used; after `PHP_INT_MAX`,
//!   appending fails.
//!
//! Upstream: none

#![expect(
    clippy::disallowed_types,
    reason = "PHP arrays have value semantics: copies share storage through Arc and copy on write (guide: avoid Rc and Arc, unless the alternative is unreasonably complex)"
)]

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, hash_map};
use std::sync::Arc;
use std::{cmp, error, fmt, iter, mem, slice, str};

use crate::value::numeric;
use crate::value::string::PhpString;
use crate::value::value::Value;

/// An array key.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Int(i64),
    Str(PhpString),
}

impl Key {
    /// The key's PHP string representation, borrowing string keys.
    pub fn bytes(&self) -> Cow<'_, [u8]> {
        match self {
            Self::Int(i) => Cow::Owned(i.to_string().into_bytes()),
            Self::Str(s) => Cow::Borrowed(s.as_bytes()),
        }
    }

    /// The key PHP uses for the string `bytes`.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        match canonical_int(bytes) {
            Some(i) => Self::Int(i),
            None => Self::Str(PhpString::from(bytes)),
        }
    }

    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Str(_) => None,
        }
    }

    pub const fn as_str(&self) -> Option<&PhpString> {
        match self {
            Self::Int(_) => None,
            Self::Str(s) => Some(s),
        }
    }

    /// The key as a PHP value (int or string).
    pub fn to_value(&self) -> Value {
        match self {
            Self::Int(i) => Value::Int(*i),
            Self::Str(s) => Value::String(s.clone()),
        }
    }
}

fn canonical_int(bytes: &[u8]) -> Option<i64> {
    let digits = bytes.strip_prefix(b"-").unwrap_or(bytes);
    let canonical = match digits {
        [b'0'] => bytes.len() == 1,
        [b'1'..=b'9', rest @ ..] => rest.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    if !canonical {
        return None;
    }
    str::from_utf8(bytes).ok()?.parse().ok()
}

impl Key {
    /// The key PHP uses for `$array[$value]`: ints and strings as
    /// `from_bytes`, `true`/`false` as 1/0, `null` as `""`, floats
    /// truncated toward zero (PHP warns when it drops a fraction).
    /// A resource is its id (PHP warns). Arrays and objects are not keys
    /// (`None`, PHP's "Illegal offset type").
    pub fn from_value(value: &Value) -> Option<Self> {
        Some(match value {
            Value::Null => Self::Str(PhpString::default()),
            Value::Bool(b) => Self::Int(i64::from(*b)),
            Value::Int(i) => Self::Int(*i),
            Value::Float(f) => Self::Int(numeric::float_key(*f)),
            Value::String(s) => Self::from(s.clone()),
            Value::Resource(r) => Self::Int(r.id()),
            Value::Array(_) | Value::Object(_) => return None,
        })
    }
}

impl From<i64> for Key {
    fn from(i: i64) -> Self {
        Self::Int(i)
    }
}

impl From<&str> for Key {
    fn from(s: &str) -> Self {
        Self::from_bytes(s.as_bytes())
    }
}

impl From<String> for Key {
    fn from(s: String) -> Self {
        Self::from_bytes(s.as_bytes())
    }
}

impl From<PhpString> for Key {
    fn from(s: PhpString) -> Self {
        match canonical_int(&s) {
            Some(i) => Self::Int(i),
            None => Self::Str(s),
        }
    }
}

impl From<bool> for Key {
    fn from(b: bool) -> Self {
        Self::Int(i64::from(b))
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int(i) => write!(f, "{i}"),
            Self::Str(s) => write!(f, "{s:?}"),
        }
    }
}

/// PHP's `Error: Cannot add element to the array as the next element is
/// already occupied`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextElementOccupied;

impl fmt::Display for NextElementOccupied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Cannot add element to the array as the next element is already occupied")
    }
}

impl error::Error for NextElementOccupied {}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Next {
    /// No int key yet: append uses 0.
    #[default]
    Start,
    At(i64),
    Occupied,
}

#[derive(Clone, Default)]
struct Data {
    entries: Vec<(Key, Value)>,
    index: HashMap<Key, usize>,
    next: Next,
}

/// How deep drops of nested arrays (and of objects with array properties)
/// call each other. Values below it wait until the outer ones are gone, so
/// deep data, as `unserialize()` can give, does not overflow the stack.
const MAX_NESTED_DROPS: usize = 64;

thread_local! {
    static NESTED_DROPS: Cell<usize> = const { Cell::new(0) };
    static WAITING: RefCell<Vec<Vec<(Key, Value)>>> = const { RefCell::new(Vec::new()) };
}

impl Drop for Data {
    fn drop(&mut self) {
        /// Counts the drop it lives in, also when a value's drop panics.
        struct Nested(usize);

        impl Drop for Nested {
            fn drop(&mut self) {
                let _ = NESTED_DROPS.try_with(|nested| nested.set(self.0));
            }
        }

        let nests = |(_, value): &(Key, Value)| matches!(value, Value::Array(_) | Value::Object(_));
        if !self.entries.iter().any(nests) {
            return;
        }
        // Without the thread's locals (it ends) the entries are dropped as
        // any other field
        let Ok(depth) = NESTED_DROPS.try_with(Cell::get) else {
            return;
        };
        let entries = mem::take(&mut self.entries);
        if depth >= MAX_NESTED_DROPS {
            let _ = WAITING.try_with(|waiting| waiting.borrow_mut().push(entries));
            return;
        }
        let _nested = Nested(depth);
        NESTED_DROPS.set(depth + 1);
        drop(entries);
        if depth == 0 {
            // At the end of the thread another local's value can be dropped
            // after this list; nothing waits in it then.
            let next = || WAITING.try_with(|waiting| waiting.borrow_mut().pop());
            while let Ok(Some(entries)) = next() {
                drop(entries);
            }
        }
    }
}

/// `$case` of `array_change_key_case()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum KeyCase {
    /// `CASE_LOWER`.
    #[default]
    Lower,
    /// `CASE_UPPER`.
    Upper,
}

/// A PHP array.
#[derive(Clone, Default)]
pub struct PhpArray(Arc<Data>);

impl PhpArray {
    pub fn new() -> Self {
        Self::default()
    }

    /// `[$a, $b, ...]`.
    pub fn list(values: impl IntoIterator<Item = Value>) -> Self {
        let mut array = Self::new();
        for value in values {
            // A fresh list cannot reach PHP_INT_MAX.
            let _ = array.push(value);
        }
        array
    }

    fn data(&mut self) -> &mut Data {
        Arc::make_mut(&mut self.0)
    }

    pub fn len(&self) -> usize {
        self.0.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.entries.is_empty()
    }

    pub fn get(&self, key: &Key) -> Option<&Value> {
        self.0.index.get(key).map(|&i| &self.0.entries[i].1)
    }

    pub fn contains_key(&self, key: &Key) -> bool {
        self.0.index.contains_key(key)
    }

    /// `$array[$key] = $value`.
    pub fn insert(&mut self, key: impl Into<Key>, value: Value) {
        let key = key.into();
        let data = self.data();
        if let Key::Int(i) = key {
            data.next = match data.next {
                Next::Occupied => Next::Occupied,
                Next::At(n) if i < n => Next::At(n),
                _ => i.checked_add(1).map_or(Next::Occupied, Next::At),
            };
        }
        match data.index.entry(key) {
            hash_map::Entry::Occupied(entry) => {
                data.entries[*entry.get()].1 = value;
            }
            hash_map::Entry::Vacant(entry) => {
                data.entries.push((entry.key().clone(), value));
                entry.insert(data.entries.len() - 1);
            }
        }
    }

    /// The key `$array[] = ...` would use, `None` when the next element is
    /// occupied (after `PHP_INT_MAX`).
    pub fn next_index(&self) -> Option<i64> {
        match self.0.next {
            Next::Start => Some(0),
            Next::At(n) => Some(n),
            // Until `PHP_INT_MAX` is removed again.
            Next::Occupied => (!self.contains_key(&Key::Int(i64::MAX))).then_some(i64::MAX),
        }
    }

    /// `$array[] = $value`.
    pub fn push(&mut self, value: Value) -> Result<Key, NextElementOccupied> {
        let key = self.next_index().ok_or(NextElementOccupied)?;
        self.insert(key, value);
        Ok(Key::Int(key))
    }

    /// `unset($array[$key])`.
    pub fn remove(&mut self, key: &Key) -> Option<Value> {
        let i = *self.0.index.get(key)?;
        let data = self.data();
        let (_, value) = data.entries.remove(i);
        data.index.remove(key);
        for position in data.index.values_mut() {
            if *position > i {
                *position -= 1;
            }
        }
        Some(value)
    }

    /// `array_pop($array)`: the last entry's value, `None` for an empty
    /// array. The key of the next `[]` is lowered only when the entry had
    /// the one before it.
    pub fn pop(&mut self) -> Option<Value> {
        let (key, _) = self.last()?;
        let key = key.clone();
        let value = self.remove(&key);
        if let Key::Int(i) = key {
            let data = self.data();
            let is_last_given = match data.next {
                Next::Start => false,
                Next::At(next) => i.checked_add(1) == Some(next),
                Next::Occupied => i == i64::MAX - 1,
            };
            if is_last_given {
                data.next = match i {
                    i64::MIN => Next::Start,
                    i => Next::At(i),
                };
            }
        }
        value
    }

    /// `array_slice($array, $offset, $length, $preserve_keys)`: string keys
    /// are always kept.
    #[must_use]
    pub fn slice(&self, offset: i64, length: Option<i64>, preserve_keys: bool) -> Self {
        // A negative number counts from the end.
        let bounded = |position: i64, len: usize| match usize::try_from(position) {
            Ok(position) => position.min(len),
            Err(_) => {
                len.saturating_sub(usize::try_from(position.unsigned_abs()).unwrap_or(usize::MAX))
            }
        };
        let entries = &self.0.entries[bounded(offset, self.len())..];
        let length = length.map_or(entries.len(), |length| bounded(length, entries.len()));
        let mut slice = Self::new();
        for (key, value) in &entries[..length] {
            if preserve_keys {
                slice.insert(key.clone(), value.clone());
            } else {
                slice.append(key, value);
            }
        }
        slice
    }

    /// `array_merge(...$arrays)`: int keys are numbered again, and a later
    /// string key replaces an earlier one in its place.
    #[must_use]
    pub fn merge(arrays: &[&Self]) -> Self {
        // Of two arrays with an empty one, PHP returns the other as it is
        // when its keys would stay the same. This shows in the key of the
        // next `[]`.
        if let [a, b] = arrays
            && let Some(other) = if a.is_empty() {
                Some(b)
            } else {
                b.is_empty().then_some(a)
            }
            && (other.is_list() || other.keys().all(|key| matches!(key, Key::Str(_))))
        {
            return (*other).clone();
        }
        let mut merged = Self::new();
        for (key, value) in arrays.iter().flat_map(|array| array.iter()) {
            merged.append(key, value);
        }
        merged
    }

    /// Adds an entry under its string key, or else under the next key.
    fn append(&mut self, key: &Key, value: &Value) {
        match key {
            Key::Str(_) => self.insert(key.clone(), value.clone()),
            Key::Int(_) => {
                // Numbered from 0: there is always a next key.
                let _ = self.push(value.clone());
            }
        }
    }

    /// `array_change_key_case($array, $case)`: ASCII letters only, and the
    /// last of the keys that become equal gives the value.
    #[must_use]
    pub fn change_key_case(&self, case: KeyCase) -> Self {
        self.iter()
            .map(|(key, value)| {
                let key = match key {
                    Key::Int(i) => Key::Int(*i),
                    Key::Str(s) => Key::from(PhpString::from(match case {
                        KeyCase::Lower => s.as_bytes().to_ascii_lowercase(),
                        KeyCase::Upper => s.as_bytes().to_ascii_uppercase(),
                    })),
                };
                (key, value.clone())
            })
            .collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&Key, &Value)> {
        self.0.entries.iter().map(|(k, v)| (k, v))
    }

    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.0.entries.iter().map(|(k, _)| k)
    }

    pub fn values(&self) -> impl Iterator<Item = &Value> {
        self.0.entries.iter().map(|(_, v)| v)
    }

    pub fn first(&self) -> Option<(&Key, &Value)> {
        self.0.entries.first().map(|(k, v)| (k, v))
    }

    pub fn last(&self) -> Option<(&Key, &Value)> {
        self.0.entries.last().map(|(k, v)| (k, v))
    }

    /// `array_is_list()`: keys are 0, 1, 2, ... in order.
    pub fn is_list(&self) -> bool {
        self.0
            .entries
            .iter()
            .enumerate()
            .all(|(i, (k, _))| i64::try_from(i).is_ok_and(|i| *k == Key::Int(i)))
    }

    /// `$this += $other`: the keys of `other` not in `self`, appended in
    /// `other`'s order.
    pub fn union(&mut self, other: &Self) {
        for (key, value) in other.iter() {
            if !self.contains_key(key) {
                self.insert(key.clone(), value.clone());
            }
        }
    }

    /// A mutable reference to the value at `key`, if present.
    pub fn get_mut(&mut self, key: &Key) -> Option<&mut Value> {
        let i = *self.0.index.get(key)?;
        Some(&mut self.data().entries[i].1)
    }

    /// `ksort($array)` (`SORT_REGULAR`): keys in [`compare_keys`] order,
    /// equal keys keeping their order (PHP's sort is stable since 8.0).
    pub fn ksort(&mut self) {
        let data = self.data();
        data.entries.sort_by(|(a, _), (b, _)| compare_keys(a, b));
        for (position, (key, _)) in data.entries.iter().enumerate() {
            data.index.insert(key.clone(), position);
        }
    }
}

/// PHP 8's `<=>` on two array keys, as `ksort()` compares them: ints by
/// value; two strings that are both numeric (`is_numeric()`) by value,
/// otherwise byte by byte; an int and a numeric string by value, an int
/// and a non-numeric string as the int's decimal text against the string
/// (PHP manual, "Comparison Operators").
#[expect(
    clippy::many_single_char_names,
    clippy::cast_precision_loss,
    reason = "short names for the compared keys and values"
)]
pub fn compare_keys(a: &Key, b: &Key) -> cmp::Ordering {
    use crate::value::numeric::numeric_value;
    let number = |s: &PhpString| numeric_value(s.as_bytes()).map(numeric::Number::as_f64);
    match (a, b) {
        (Key::Int(a), Key::Int(b)) => a.cmp(b),
        (Key::Str(a), Key::Str(b)) => match (number(a), number(b)) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            _ => a.as_bytes().cmp(b.as_bytes()),
        },
        (Key::Int(i), Key::Str(s)) => match number(s) {
            Some(y) => (*i as f64).total_cmp(&y),
            None => i.to_string().as_bytes().cmp(s.as_bytes()),
        },
        (Key::Str(_), Key::Int(_)) => compare_keys(b, a).reverse(),
    }
}

impl<'a> IntoIterator for &'a PhpArray {
    type Item = (&'a Key, &'a Value);
    type IntoIter = iter::Map<slice::Iter<'a, (Key, Value)>, fn(&(Key, Value)) -> (&Key, &Value)>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.entries.iter().map(|(key, value)| (key, value))
    }
}

impl<K: Into<Key>> Extend<(K, Value)> for PhpArray {
    fn extend<I: IntoIterator<Item = (K, Value)>>(&mut self, iter: I) {
        for (key, value) in iter {
            self.insert(key, value);
        }
    }
}

impl<K: Into<Key>> FromIterator<(K, Value)> for PhpArray {
    fn from_iter<I: IntoIterator<Item = (K, Value)>>(iter: I) -> Self {
        let mut array = Self::new();
        array.extend(iter);
        array
    }
}

/// `===`: the same key/value pairs in the same order.
impl PartialEq for PhpArray {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.entries == other.0.entries
    }
}

impl fmt::Debug for PhpArray {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.iter()).finish()
    }
}

#[cfg(test)]
mod drop_tests {
    use std::thread;

    use super::*;
    use crate::value::object::StdClass;

    #[test]
    fn deep_values_do_not_overflow_the_stack() {
        for wrap in [Value::Array, StdClass::object] {
            let mut value = Value::Null;
            for _ in 0..200_000 {
                value = wrap(PhpArray::list([value]));
            }
            drop(value);
            assert_eq!(NESTED_DROPS.get(), 0);
            assert!(WAITING.with_borrow(Vec::is_empty));
        }
    }

    #[test]
    fn a_thread_local_value_is_dropped_when_the_thread_ends() {
        thread_local! {
            static HELD: RefCell<Value> = const { RefCell::new(Value::Null) };
        }
        let nested = || Value::Array(PhpArray::list([Value::Array(PhpArray::new())]));
        // The locals end in an order that depends on their first use.
        for held_first in [true, false] {
            let ended = thread::spawn(move || {
                if held_first {
                    HELD.set(nested());
                }
                drop(nested());
                HELD.set(nested());
            });
            assert!(ended.join().is_ok());
        }
    }
}

#[cfg(test)]
mod collection_trait_tests {
    use super::*;

    #[test]
    fn extend_and_iterate_in_php_order() {
        let mut array: PhpArray = [(1_i64, Value::Int(10)), (2, Value::Int(20))]
            .into_iter()
            .collect();
        array.extend([(1_i64, Value::Int(30)), (3, Value::Int(40))]);
        assert_eq!(
            (&array)
                .into_iter()
                .map(|(key, _)| key.clone())
                .collect::<Vec<_>>(),
            vec![Key::Int(1), Key::Int(2), Key::Int(3)],
        );
        assert_eq!(array.get(&Key::Int(1)), Some(&Value::Int(30)));
    }
}
