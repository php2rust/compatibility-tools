//! A PHP object handle for a Rust value that PHP code passes around and
//! changes in place: a request on the request stack that a listener
//! modifies, a response an event holds while the kernel keeps it, an event
//! another object refers to.
//!
//! In PHP, `$a = $b` for an object copies the handle: both names reach the
//! same object, a change through one is seen through the other, and `===`
//! compares handles. [`Handle`] is that: cloning it gives the same object
//! ([`Handle::same`] is `===`), and [`Handle::with`] / [`Handle::with_mut`]
//! reach the value. `clone $object` is [`Handle::deep_clone`], a new
//! object with a copy of the value.
//!
//! The value sits behind a mutex, so handles can be held by services
//! shared between threads (a listener holding the request stack). PHP runs
//! one request on one thread; a handle is meant to be used the same way.
//! Do not call `with`/`with_mut` on a handle from inside a call on the same
//! handle: PHP would allow it, a mutex does not, and the call would block.
//!
//! Upstream: none

#![expect(
    clippy::disallowed_types,
    reason = "a handle is shared by design: every copy of a PHP value refers to the same instance"
)]

use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::{fmt, mem};

/// A PHP object handle to a `T`.
pub struct Handle<T>(Arc<Mutex<T>>);

impl<T> Handle<T> {
    /// A new object (`new ...`).
    pub fn new(value: T) -> Self {
        Self(Arc::new(Mutex::new(value)))
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "PHP has no lock poisoning: a panic while the value was held leaves it as the panic left it, and it is used as is"
    )]
    fn lock(&self) -> MutexGuard<'_, T> {
        // A panic while holding the value leaves it as the panic left it;
        // PHP has no poisoning, so the value is used as is.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads the object.
    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&self.lock())
    }

    /// Changes the object; every handle to it sees the change.
    pub fn with_mut<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut self.lock())
    }

    /// `$a === $b`: the same object.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// `\WeakReference::create($object)`.
    pub fn downgrade(&self) -> WeakHandle<T> {
        WeakHandle(Arc::downgrade(&self.0))
    }

    /// Replaces the object's value, returning the old one.
    pub fn replace(&self, value: T) -> T {
        mem::replace(&mut self.lock(), value)
    }
}

/// `\WeakReference` to the object of a [`Handle`], which does not keep it
/// alive.
pub struct WeakHandle<T>(Weak<Mutex<T>>);

impl<T> WeakHandle<T> {
    /// `get()`: the object, `None` when no handle to it is left.
    pub fn upgrade(&self) -> Option<Handle<T>> {
        self.0.upgrade().map(Handle)
    }

    /// Whether `handle` is a handle to this object.
    pub fn is(&self, handle: &Handle<T>) -> bool {
        self.0.as_ptr() == Arc::as_ptr(&handle.0)
    }
}

impl<T> Clone for WeakHandle<T> {
    fn clone(&self) -> Self {
        Self(Weak::clone(&self.0))
    }
}

impl<T> fmt::Debug for WeakHandle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(WeakReference)")
    }
}

impl<T: Clone> Handle<T> {
    /// `clone $object`: a new object with a copy of the value.
    #[must_use]
    pub fn deep_clone(&self) -> Self {
        Self::new(self.with(T::clone))
    }

    /// A copy of the object's current value.
    pub fn get(&self) -> T {
        self.with(T::clone)
    }
}

impl<T> Clone for Handle<T> {
    /// `$a = $b`: the same object.
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T: fmt::Debug> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0.try_lock() {
            Ok(value) => f.debug_tuple("Handle").field(&*value).finish(),
            Err(_) => f.write_str("Handle(<in use>)"),
        }
    }
}

impl<T: PartialEq> PartialEq for Handle<T> {
    /// PHP's `==` on objects of one class: the same object, or equal
    /// values (PHPUnit's `assertEquals()`).
    fn eq(&self, other: &Self) -> bool {
        self.same(other) || self.with(|a| other.with(|b| a == b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_the_same_object() {
        let a = Handle::new(vec![1]);
        let b = a.clone();
        b.with_mut(|v| v.push(2));
        assert_eq!(vec![1, 2], a.get());
        assert!(a.same(&b));
    }

    #[test]
    fn clone_is_a_new_object() {
        let a = Handle::new(vec![1]);
        let b = a.deep_clone();
        b.with_mut(|v| v.push(2));
        assert_eq!(vec![1], a.get());
        assert!(!a.same(&b));
        assert_ne!(a, b);
        assert_eq!(a, Handle::new(vec![1]));
    }

    #[test]
    fn a_weak_handle_does_not_keep_the_object() {
        let a = Handle::new(1);
        let weak = a.downgrade();
        assert!(weak.is(&a));
        assert!(!weak.is(&Handle::new(1)));
        assert!(weak.upgrade().is_some_and(|b| b.same(&a)));
        drop(a);
        assert!(weak.upgrade().is_none());
    }
}
