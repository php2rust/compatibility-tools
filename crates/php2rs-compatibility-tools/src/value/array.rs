//! PHP arrays: ordered maps with int and string keys and value semantics (a
//! clone is a copy; writes copy on demand). The rules:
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
//! Storage: the entries are in one vector, in PHP's order. A list (keys 0,
//! 1, 2, ... in order) finds an entry by its key, and an array of a few
//! entries compares the keys one by one. Only a larger array that is not a
//! list has a hash index, as PHP's packed and hash arrays.

// Sources: the recorded behaviour of PHP 8.4 (`tests/value/data/php.json`).

#![expect(
    clippy::disallowed_types,
    reason = "PHP arrays have value semantics: copies share storage through Arc and copy on write (guide: avoid Rc and Arc, unless the alternative is unreasonably complex)"
)]

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::hash::{BuildHasher, RandomState};
use std::ops::Deref;
use std::sync::{Arc, LazyLock};
use std::{cmp, error, fmt, iter, mem, slice, str};

use hashbrown::hash_table::{Entry, HashTable};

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

    /// The integer, or `None` for a string key.
    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(i) => Some(*i),
            Self::Str(_) => None,
        }
    }

    /// The string, or `None` for an integer key.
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

/// The most entries that an array without list keys has before it gets an
/// index. Up to this number, a comparison with each key was not slower than
/// a hash of the key in measurements (for a key that is there and for a key
/// that is not), and there is no index to fill and to copy.
const MAX_SCANNED: usize = 12;

/// The hash of a key in an index. Its seed is new in each process, so nobody
/// can prepare keys that all have the same hash.
static HASHER: LazyLock<ahash::RandomState> = LazyLock::new(|| {
    let seed = |number: u64| RandomState::new().hash_one(number);
    ahash::RandomState::with_seeds(seed(0), seed(1), seed(2), seed(3))
});

/// The positions of entries, found by the hashes of their keys. The keys are
/// only in the entries, so a copy of an index copies only numbers.
#[derive(Clone)]
struct Index(HashTable<usize>);

impl Index {
    /// The index of these entries, each with another key.
    fn new(entries: &[(Key, Value)], capacity: usize) -> Self {
        let mut positions = HashTable::with_capacity(capacity);
        for (position, (key, _)) in entries.iter().enumerate() {
            positions.insert_unique(HASHER.hash_one(key), position, |&held| {
                HASHER.hash_one(&entries[held].0)
            });
        }
        Self(positions)
    }

    fn position(&self, entries: &[(Key, Value)], key: &Key) -> Option<usize> {
        let is_key = |&held: &usize| entries[held].0 == *key;
        self.0.find(HASHER.hash_one(key), is_key).copied()
    }
}

/// How an array finds the entry of a key.
#[derive(Clone, Default)]
enum Lookup {
    /// The keys are 0, 1, 2, ... in this order (also when there is no
    /// entry), so a key is its own position.
    #[default]
    List,
    /// At most [`MAX_SCANNED`] entries: the keys are compared one by one.
    Scan,
    /// The position of each key in the entries.
    Index(Index),
}

#[derive(Clone, Default)]
struct Data {
    entries: Vec<(Key, Value)>,
    lookup: Lookup,
    next: Next,
}

impl Data {
    /// The position of the entry of `key`.
    fn position(&self, key: &Key) -> Option<usize> {
        match &self.lookup {
            Lookup::List => {
                let position = usize::try_from(key.as_int()?).ok()?;
                (position < self.entries.len()).then_some(position)
            }
            Lookup::Scan => self.entries.iter().position(|(held, _)| held == key),
            Lookup::Index(index) => index.position(&self.entries, key),
        }
    }

    /// The lookup for entries of which the keys are not those of a list.
    fn scan_or_index(&self) -> Lookup {
        if self.entries.len() <= MAX_SCANNED {
            return Lookup::Scan;
        }
        // Room for as many keys as the entries have room for, so an array
        // made with its capacity fills the index without a second table.
        Lookup::Index(Index::new(&self.entries, self.entries.capacity()))
    }

    /// Adds the entry of a key that the array does not have. The array has
    /// no index.
    fn add(&mut self, key: Key, value: Value) {
        let continues_list = matches!(self.lookup, Lookup::List)
            && i64::try_from(self.entries.len()).is_ok_and(|next| key == Key::Int(next));
        self.entries.push((key, value));
        if !continues_list {
            self.lookup = self.scan_or_index();
        }
    }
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

/// The data of an array that never had an entry, for all of them.
static NEVER_FILLED: Data = Data {
    entries: Vec::new(),
    lookup: Lookup::List,
    next: Next::Start,
};

/// The data that the copies of an array share; `None` until the first
/// entry, so an empty array takes no memory, as PHP's own.
#[derive(Clone, Default)]
struct Shared(Option<Arc<Data>>);

impl Shared {
    fn new(data: Data) -> Self {
        Self(Some(Arc::new(data)))
    }

    /// The data for a write: a copy of its own, when others share it.
    fn make_mut(&mut self) -> &mut Data {
        Arc::make_mut(self.0.get_or_insert_with(Arc::default))
    }

    fn is_same(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(data), Some(other)) => Arc::ptr_eq(data, other),
            (None, None) => true,
            _ => false,
        }
    }
}

impl Deref for Shared {
    type Target = Data;

    fn deref(&self) -> &Data {
        self.0.as_deref().unwrap_or(&NEVER_FILLED)
    }
}

/// A PHP array.
#[derive(Clone, Default)]
pub struct PhpArray(Shared);

impl PhpArray {
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty array with room for `capacity` entries, for an array that
    /// gets its entries one by one: the entries are not moved to a larger
    /// vector while it grows.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self(Shared::new(Data {
            entries: Vec::with_capacity(capacity),
            lookup: Lookup::List,
            next: Next::Start,
        }))
    }

    /// `[$a, $b, ...]`.
    pub fn list(values: impl IntoIterator<Item = Value>) -> Self {
        let entries: Vec<_> = (0..).map(Key::Int).zip(values).collect();
        let next = match i64::try_from(entries.len()) {
            Ok(0) => Next::Start,
            Ok(len) => Next::At(len),
            // More entries than PHP has int keys.
            Err(_) => Next::Occupied,
        };
        Self(Shared::new(Data {
            entries,
            lookup: Lookup::List,
            next,
        }))
    }

    fn data(&mut self) -> &mut Data {
        self.0.make_mut()
    }

    pub fn len(&self) -> usize {
        self.0.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.entries.is_empty()
    }

    pub fn get(&self, key: &Key) -> Option<&Value> {
        self.0.position(key).map(|i| &self.0.entries[i].1)
    }

    /// `$array[$name]` for the string `name`, as [`Self::get`] with
    /// [`Key::from_bytes`]. It makes no key in an array of a few entries.
    pub fn get_bytes(&self, name: &[u8]) -> Option<&Value> {
        let data = &*self.0;
        if matches!(data.lookup, Lookup::Scan) && canonical_int(name).is_none() {
            return data
                .entries
                .iter()
                .find(|(key, _)| matches!(key, Key::Str(held) if held.as_bytes() == name))
                .map(|(_, value)| value);
        }
        self.get(&Key::from_bytes(name))
    }

    pub fn contains_key(&self, key: &Key) -> bool {
        self.0.position(key).is_some()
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
        if let Lookup::Index(Index(positions)) = &mut data.lookup {
            // One hash of the key finds the entry, or the place of a new one.
            let entries = &mut data.entries;
            let place = positions.entry(
                HASHER.hash_one(&key),
                |&held| entries[held].0 == key,
                |&held| HASHER.hash_one(&entries[held].0),
            );
            match place {
                Entry::Occupied(place) => entries[*place.get()].1 = value,
                Entry::Vacant(place) => {
                    place.insert(entries.len());
                    entries.push((key, value));
                }
            }
        } else if let Some(position) = data.position(&key) {
            data.entries[position].1 = value;
        } else {
            data.add(key, value);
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
        let position = self.0.position(key)?;
        let data = self.data();
        if let Lookup::Index(Index(positions)) = &mut data.lookup
            && let Ok(place) = positions.find_entry(HASHER.hash_one(key), |&held| held == position)
        {
            place.remove();
        }
        let (_, value) = data.entries.remove(position);
        // The entries before the last one keep their positions.
        let was_last = position == data.entries.len();
        if let Lookup::Index(Index(positions)) = &mut data.lookup {
            if !was_last {
                for held in positions.iter_mut().filter(|held| **held > position) {
                    *held -= 1;
                }
            }
        } else if !was_last && matches!(data.lookup, Lookup::List) {
            data.lookup = data.scan_or_index();
        }
        if data.entries.is_empty() {
            data.lookup = Lookup::List;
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
        let mut slice = Self::with_capacity(length);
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
        let mut merged = Self::with_capacity(arrays.iter().map(|array| array.len()).sum());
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
        matches!(self.0.lookup, Lookup::List)
            || self
                .0
                .entries
                .iter()
                .enumerate()
                .all(|(i, (k, _))| i64::try_from(i).is_ok_and(|i| *k == Key::Int(i)))
    }

    /// `$this += $other`: the keys of `other` not in `self`, appended in
    /// `other`'s order.
    pub fn union(&mut self, other: &Self) {
        if self.len() < other.len() {
            self.data().entries.reserve(other.len());
        }
        for (key, value) in other.iter() {
            if !self.contains_key(key) {
                self.insert(key.clone(), value.clone());
            }
        }
    }

    /// A mutable reference to the value at `key`, if present.
    pub fn get_mut(&mut self, key: &Key) -> Option<&mut Value> {
        let position = self.0.position(key)?;
        Some(&mut self.data().entries[position].1)
    }

    /// `ksort($array)` (`SORT_REGULAR`): keys in [`compare_keys`] order,
    /// equal keys keeping their order (PHP's sort is stable since 8.0).
    pub fn ksort(&mut self) {
        // The keys of a list are in order.
        if matches!(self.0.lookup, Lookup::List) {
            return;
        }
        let data = self.data();
        data.entries.sort_by(|(a, _), (b, _)| compare_keys(a, b));
        if let Lookup::Index(index) = &mut data.lookup {
            *index = Index::new(&data.entries, data.entries.capacity());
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
        let iter = iter.into_iter();
        // As `HashMap::extend`: some of the keys can be in the array already.
        let (expected, _) = iter.size_hint();
        let additional = if self.is_empty() {
            expected
        } else {
            expected.div_ceil(2)
        };
        if additional > 0 {
            self.data().entries.reserve(additional);
        }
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
        self.0.is_same(&other.0) || self.0.entries == other.0.entries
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

#[cfg(test)]
mod lookup_tests {
    use super::*;

    /// The array as a plain list of pairs, searched one by one.
    #[derive(Default)]
    struct Model(Vec<(Key, Value)>);

    impl Model {
        fn position(&self, key: &Key) -> Option<usize> {
            self.0.iter().position(|(held, _)| held == key)
        }

        fn get(&self, key: &Key) -> Option<&Value> {
            self.position(key).map(|position| &self.0[position].1)
        }

        fn insert(&mut self, key: Key, value: Value) {
            match self.position(&key) {
                Some(position) => self.0[position].1 = value,
                None => self.0.push((key, value)),
            }
        }

        fn remove(&mut self, key: &Key) -> Option<Value> {
            let position = self.position(key)?;
            Some(self.0.remove(position).1)
        }

        fn is_list(&self) -> bool {
            (0..)
                .zip(&self.0)
                .all(|(position, (key, _))| *key == Key::Int(position))
        }
    }

    /// Numbers that are the same in each run (xorshift64).
    struct Numbers(u64);

    impl Numbers {
        fn below(&mut self, limit: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % limit
        }

        /// One of the first `kinds` keys of [`key`].
        fn key(&mut self, kinds: u64) -> Key {
            key(self.below(kinds))
        }
    }

    /// One of 24 keys: the ints 0 to 11, which make and break lists, and 12
    /// strings.
    fn key(number: u64) -> Key {
        match i64::try_from(number) {
            Ok(int) if int < 12 => Key::Int(int),
            _ => Key::from(format!("key {number}")),
        }
    }

    fn pairs(array: &PhpArray) -> Vec<(Key, Value)> {
        array
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect()
    }

    /// Lists, small arrays and indexed arrays must give the same answers:
    /// each array starts empty, grows past [`MAX_SCANNED`] and loses entries
    /// again.
    #[test]
    fn an_array_answers_as_a_plain_list_of_pairs() {
        for seed in 1..=1_000 {
            // Each second array has int keys only, and is a list more often.
            let kinds = if seed % 2 == 0 { 12 } else { 24 };
            let mut numbers = Numbers(seed);
            let mut array = PhpArray::new();
            let mut model = Model::default();
            for step in 0..160 {
                let copy = array.clone();
                let before = pairs(&array);
                let value = Value::Int(step);
                match numbers.below(12) {
                    0..=3 => {
                        let key = numbers.key(kinds);
                        array.insert(key.clone(), value.clone());
                        model.insert(key, value);
                    }
                    4 | 5 => {
                        let key = array.push(value.clone()).unwrap();
                        model.insert(key, value);
                    }
                    6..=8 => {
                        let key = numbers.key(kinds);
                        assert_eq!(array.remove(&key), model.remove(&key));
                    }
                    9 => {
                        let popped = model.0.pop().map(|(_, value)| value);
                        assert_eq!(array.pop(), popped);
                    }
                    10 => {
                        let key = numbers.key(kinds);
                        if let Some(held) = array.get_mut(&key) {
                            *held = value.clone();
                            model.insert(key, value);
                        }
                    }
                    _ => {
                        array.ksort();
                        model.0.sort_by(|(a, _), (b, _)| compare_keys(a, b));
                    }
                }
                assert_eq!(pairs(&array), model.0, "seed {seed}, step {step}");
                for number in 0..24 {
                    let key = key(number);
                    assert_eq!(array.get(&key), model.get(&key), "seed {seed}, step {step}");
                    assert_eq!(array.contains_key(&key), model.get(&key).is_some());
                }
                assert_eq!(array.is_list(), model.is_list(), "seed {seed}, step {step}");
                // A copy keeps its entries when the array changes.
                assert_eq!(pairs(&copy), before, "seed {seed}, step {step}");
            }
        }
    }

    #[test]
    fn a_list_and_a_small_array_have_no_index() {
        let list = PhpArray::list((0..100).map(Value::Int));
        assert!(matches!(list.0.lookup, Lookup::List));
        let mut small = PhpArray::new();
        for number in 0..MAX_SCANNED {
            small.insert(format!("key {number}"), Value::Null);
        }
        assert!(matches!(small.0.lookup, Lookup::Scan));
        small.insert("one more", Value::Null);
        assert!(matches!(small.0.lookup, Lookup::Index(_)));
    }

    #[test]
    fn an_array_takes_memory_at_its_first_entry() {
        let mut array = PhpArray::new();
        let copy = array.clone();
        assert!(array.0.0.is_none());
        array.insert("name", Value::Null);
        assert!(array.0.0.is_some());
        assert_eq!(copy.len(), 0);
        assert_ne!(array, copy);
        assert_eq!(array.remove(&Key::from("name")), Some(Value::Null));
        assert_eq!(array, copy);
    }

    #[test]
    fn an_array_made_with_its_capacity_does_not_grow() {
        let mut array = PhpArray::with_capacity(40);
        let room = array.0.entries.capacity();
        for number in 0..40 {
            array.insert(format!("key {number}"), Value::Null);
        }
        assert_eq!(array.0.entries.capacity(), room);
        let Lookup::Index(index) = &array.0.lookup else {
            panic!("an array of 40 string keys has an index");
        };
        assert!(index.0.capacity() >= 40);
        assert_eq!(array.len(), 40);
    }

    #[test]
    fn a_list_that_loses_an_entry_in_the_middle_gets_an_index() {
        let mut array = PhpArray::list((0..100).map(Value::Int));
        assert_eq!(array.remove(&Key::Int(99)), Some(Value::Int(99)));
        assert!(matches!(array.0.lookup, Lookup::List));
        assert_eq!(array.remove(&Key::Int(10)), Some(Value::Int(10)));
        assert!(matches!(array.0.lookup, Lookup::Index(_)));
        assert_eq!(array.get(&Key::Int(10)), None);
        assert_eq!(array.get(&Key::Int(11)), Some(&Value::Int(11)));
        assert_eq!(array.get(&Key::Int(98)), Some(&Value::Int(98)));
    }

    #[test]
    fn an_empty_array_is_a_list_again() {
        let mut array = PhpArray::new();
        array.insert("name", Value::Null);
        assert!(matches!(array.0.lookup, Lookup::Scan));
        assert_eq!(array.remove(&Key::from("name")), Some(Value::Null));
        assert!(matches!(array.0.lookup, Lookup::List));
        // PHP: the next key continues after the largest int key ever used.
        assert_eq!(array.push(Value::Null), Ok(Key::Int(0)));
        assert!(matches!(array.0.lookup, Lookup::List));
    }
}
