//! `foreach` over a `\Traversable` object, one step at a time.
//!
//! [`PhpObject::traverse`] gives every pair at once. A lazy object
//! implements [`PhpObject::iterator`] instead: a [`PhpIterator`] with
//! PHP's five `\Iterator` methods. [`foreach`] runs them in the order PHP's
//! `foreach` does (recorded from PHP 8.4.27 in `tests/data/iteration.json`):
//!
//! ```text
//! rewind, valid, current, [key], body, next, valid, current, [key], body, ...
//! ```
//!
//! `key()` is called only when the loop asks for the key. A `break` stops
//! before the next `next()`; an exception from any method ends the loop.
//! An `\IteratorAggregate` answers with the iterator of what its
//! `getIterator()` returns, so the call happens before `rewind()`.
//!
//! [`Generator`] is PHP's `\Generator` over a Rust iterator: it computes
//! a value only when the loop asks for it, and refuses a second traversal
//! as PHP does.
//!
//! Upstream: none

use std::fmt;
#[expect(
    clippy::disallowed_types,
    reason = "a generator object and the iterators made from it share one position, as PHP's handle does"
)]
use std::sync::Arc;
use std::sync::{Mutex, MutexGuard};

use crate::value::array::PhpArray;
use crate::value::value::{PhpObject, Thrown, Value};

/// PHP's `\Iterator`: the methods `foreach` calls.
pub trait PhpIterator {
    /// `rewind()`.
    fn rewind(&mut self) -> Result<(), Thrown>;
    /// `valid()`.
    fn valid(&mut self) -> Result<bool, Thrown>;
    /// `current()`.
    fn current(&mut self) -> Result<Value, Thrown>;
    /// `key()`.
    fn key(&mut self) -> Result<Value, Thrown>;
    /// `next()`.
    fn next(&mut self) -> Result<(), Thrown>;
}

/// An iterator over pairs known in advance (what
/// [`PhpObject::traverse`] gave).
#[derive(Debug, Clone, Default)]
pub struct PairsIterator {
    pairs: Vec<(Value, Value)>,
    position: usize,
}

impl PairsIterator {
    pub const fn new(pairs: Vec<(Value, Value)>) -> Self {
        Self { pairs, position: 0 }
    }
}

impl PhpIterator for PairsIterator {
    fn rewind(&mut self) -> Result<(), Thrown> {
        self.position = 0;
        Ok(())
    }

    fn valid(&mut self) -> Result<bool, Thrown> {
        Ok(self.position < self.pairs.len())
    }

    fn current(&mut self) -> Result<Value, Thrown> {
        Ok(self
            .pairs
            .get(self.position)
            .map_or(Value::Null, |(_, v)| v.clone()))
    }

    fn key(&mut self) -> Result<Value, Thrown> {
        Ok(self
            .pairs
            .get(self.position)
            .map_or(Value::Null, |(k, _)| k.clone()))
    }

    fn next(&mut self) -> Result<(), Thrown> {
        self.position = self.position.saturating_add(1);
        Ok(())
    }
}

/// Whether [`foreach`] asks for the keys (`foreach ($x as $k => $v)`) or
/// only the values (`foreach ($x as $v)`, which never calls `key()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keys {
    With,
    Without,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Start,
    Running,
    Done,
}

/// A running `foreach`: each `next()` of this Rust iterator is one turn
/// of the loop. The key is `null` without [`Keys::With`]. After an error
/// the loop is over.
pub struct Foreach {
    iterator: Box<dyn PhpIterator>,
    keys: Keys,
    step: Step,
}

impl fmt::Debug for Foreach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Foreach")
            .field("keys", &self.keys)
            .field("step", &self.step)
            .finish_non_exhaustive()
    }
}

impl Foreach {
    pub fn new(iterator: Box<dyn PhpIterator>, keys: Keys) -> Self {
        Self {
            iterator,
            keys,
            step: Step::Start,
        }
    }

    fn turn(&mut self) -> Result<Option<(Value, Value)>, Thrown> {
        if self.step == Step::Start {
            self.iterator.rewind()?;
        } else {
            self.iterator.next()?;
        }
        if !self.iterator.valid()? {
            return Ok(None);
        }
        let value = self.iterator.current()?;
        let key = match self.keys {
            Keys::With => self.iterator.key()?,
            Keys::Without => Value::Null,
        };
        Ok(Some((key, value)))
    }
}

impl Iterator for Foreach {
    type Item = Result<(Value, Value), Thrown>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.step == Step::Done {
            return None;
        }
        match self.turn() {
            Ok(Some(pair)) => {
                self.step = Step::Running;
                Some(Ok(pair))
            }
            Ok(None) => {
                self.step = Step::Done;
                None
            }
            Err(thrown) => {
                self.step = Step::Done;
                Some(Err(thrown))
            }
        }
    }
}

/// `foreach ($object as ...)`: the loop, one turn at a time, from
/// [`PhpObject::iterator`], or else over the pairs of
/// [`PhpObject::traverse`]; `None` when the object is not `\Traversable`.
/// An error here is what `getIterator()` (or the traversal) threw.
pub fn foreach(object: &dyn PhpObject, keys: Keys) -> Option<Result<Foreach, Thrown>> {
    if let Some(iterator) = object.iterator() {
        return Some(iterator.map(|it| Foreach::new(it, keys)));
    }
    let pairs = object.traverse()?;
    Some(pairs.map(|pairs| Foreach::new(Box::new(PairsIterator::new(pairs)), keys)))
}

/// The pairs of the generator's body, as a Rust iterator: each item is a
/// `yield $key => $value`, or what the body threw.
pub type GeneratorBody = Box<dyn Iterator<Item = Result<(Value, Value), Thrown>> + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GeneratorState {
    /// Not run yet: the first value is computed on first use.
    New,
    /// At its first `yield`.
    First,
    /// Past its first `yield`: it cannot be rewound.
    Advanced,
    /// Returned or threw.
    Closed,
}

struct GeneratorInner {
    body: GeneratorBody,
    state: GeneratorState,
    current: Option<(Value, Value)>,
}

impl GeneratorInner {
    /// Runs the body to its next `yield`.
    fn resume(&mut self) -> Result<(), Thrown> {
        match self.body.next() {
            Some(Ok(pair)) => {
                self.current = Some(pair);
                Ok(())
            }
            Some(Err(thrown)) => {
                self.close();
                Err(thrown)
            }
            None => {
                self.close();
                Ok(())
            }
        }
    }

    fn close(&mut self) {
        self.current = None;
        self.state = GeneratorState::Closed;
    }

    /// Runs the body to its first `yield` if it has not started.
    fn ensure_started(&mut self) -> Result<(), Thrown> {
        if self.state == GeneratorState::New {
            self.state = GeneratorState::First;
            self.resume()?;
        }
        Ok(())
    }
}

/// PHP's `\Generator` over a Rust iterator: a lazy `\Traversable` that
/// runs once. Cloning it gives the same generator (one position), as
/// PHP's object handle does.
#[derive(Clone)]
pub struct Generator {
    #[expect(
        clippy::disallowed_types,
        reason = "a generator object and the iterators made from it share one position, as PHP's handle does"
    )]
    inner: Arc<Mutex<GeneratorInner>>,
}

impl fmt::Debug for Generator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Generator").finish_non_exhaustive()
    }
}

impl Generator {
    pub const CLASS: &'static str = "Generator";

    /// A generator whose body yields the items of `body`.
    #[expect(
        clippy::disallowed_types,
        reason = "a generator object and the iterators made from it share one position, as PHP's handle does"
    )]
    pub fn new(
        body: impl Iterator<Item = Result<(Value, Value), Thrown>> + Send + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(GeneratorInner {
                body: Box::new(body),
                state: GeneratorState::New,
                current: None,
            })),
        }
    }

    /// A generator object.
    pub fn object(
        body: impl Iterator<Item = Result<(Value, Value), Thrown>> + Send + 'static,
    ) -> Value {
        Value::new_object(Self::new(body))
    }

    /// The generator, or PHP's error for a generator that is already
    /// running (a body that panicked while it ran).
    fn lock(&self) -> Result<MutexGuard<'_, GeneratorInner>, Thrown> {
        self.inner
            .lock()
            .map_err(|_| Thrown::new("Error", "Cannot resume an already running generator", 0))
    }
}

impl PhpIterator for Generator {
    fn rewind(&mut self) -> Result<(), Thrown> {
        let mut inner = self.lock()?;
        match inner.state {
            GeneratorState::Advanced => Err(Thrown::new(
                "Exception",
                "Cannot rewind a generator that was already run",
                0,
            )),
            _ => inner.ensure_started(),
        }
    }

    fn valid(&mut self) -> Result<bool, Thrown> {
        let mut inner = self.lock()?;
        inner.ensure_started()?;
        Ok(inner.current.is_some())
    }

    fn current(&mut self) -> Result<Value, Thrown> {
        let mut inner = self.lock()?;
        inner.ensure_started()?;
        Ok(inner
            .current
            .as_ref()
            .map_or(Value::Null, |(_, v)| v.clone()))
    }

    fn key(&mut self) -> Result<Value, Thrown> {
        let mut inner = self.lock()?;
        inner.ensure_started()?;
        Ok(inner
            .current
            .as_ref()
            .map_or(Value::Null, |(k, _)| k.clone()))
    }

    fn next(&mut self) -> Result<(), Thrown> {
        let mut inner = self.lock()?;
        match inner.state {
            GeneratorState::New => inner.ensure_started(),
            GeneratorState::Closed => Ok(()),
            GeneratorState::First | GeneratorState::Advanced => {
                inner.state = GeneratorState::Advanced;
                inner.resume()
            }
        }
    }
}

impl PhpObject for Generator {
    fn class(&self) -> &str {
        Self::CLASS
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn instance_of(&self, class: &str) -> bool {
        matches!(class.trim_start_matches('\\'), "Iterator" | "Traversable")
    }

    fn methods(&self) -> Vec<String> {
        [
            "current",
            "getReturn",
            "key",
            "next",
            "rewind",
            "send",
            "throw",
            "valid",
            "__wakeup",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    }

    /// `foreach` over a closed generator throws before `rewind()`.
    fn iterator(&self) -> Option<Result<Box<dyn PhpIterator>, Thrown>> {
        let closed = match self.lock() {
            Ok(inner) => inner.state == GeneratorState::Closed,
            Err(thrown) => return Some(Err(thrown)),
        };
        if closed {
            return Some(Err(Thrown::new(
                "Exception",
                "Cannot traverse an already closed generator",
                0,
            )));
        }
        Some(Ok(Box::new(self.clone())))
    }
}
