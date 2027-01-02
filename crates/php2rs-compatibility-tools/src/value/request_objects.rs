//! Frees the objects of a request when the request ends.
//!
//! PHP frees each object at the end of a request, also objects that refer
//! to each other. A reference count alone keeps such a ring for ever, so a
//! server that runs for a long time needs the same step. Between requests it
//! calls [`start`] before a request and [`free`] after it, in the thread
//! that runs the request.
//!
//! A class whose objects can be in a ring calls [`add`] for each new object
//! and implements [`PhpObject::release`]. In a program that never calls
//! [`start`], such as a command, the list does not exist and nothing is
//! freed before its time.
//!
//! PHP makes each object again for the next request. The ports keep some in
//! the process, such as the metadata of a class: make those in
//! [`permanent`].
//!
//! Upstream: none

use std::cell::RefCell;
use std::sync::Weak;

use super::{Object, PhpObject};

/// The number of objects at which freed ones leave the list for the first
/// time.
const FIRST_SWEEP: usize = 4096;

/// The objects of the request that the thread runs.
struct Objects {
    list: Vec<Weak<dyn PhpObject>>,
    /// The length at which the objects that are gone leave the list. Their
    /// memory is free only when the last weak reference is gone.
    next_sweep: usize,
}

thread_local! {
    static OBJECTS: RefCell<Option<Objects>> = const { RefCell::new(None) };
}

/// Starts a list of the objects that this thread makes. The objects of an
/// earlier list that was not freed are forgotten.
pub fn start() {
    let objects = Objects {
        list: Vec::new(),
        next_sweep: FIRST_SWEEP,
    };
    drop(OBJECTS.replace(Some(objects)));
}

/// Adds a new object to the list, when the thread has one.
pub fn add(object: impl FnOnce() -> Weak<dyn PhpObject>) {
    // The thread can end, and have no list any more.
    let _ = OBJECTS.try_with(|objects| {
        let mut objects = objects.borrow_mut();
        let Some(objects) = objects.as_mut() else {
            return;
        };
        if objects.list.len() >= objects.next_sweep {
            objects.list.retain(|object| object.strong_count() > 0);
            objects.next_sweep = FIRST_SWEEP.max(objects.list.len() * 2);
        }
        objects.list.push(object());
    });
}

/// Ends the list: each of its objects that still exists lets go of what it
/// holds. Call it when nothing of the request is in use any more.
pub fn free() {
    let Some(objects) = OBJECTS.take() else {
        return;
    };
    let objects: Vec<Object> = objects.list.iter().filter_map(Weak::upgrade).collect();
    // All objects are empty before the first value is dropped, so that a
    // long chain of objects is not freed by recursion.
    let values: Vec<_> = objects.iter().map(|object| object.release()).collect();
    drop(objects);
    drop(values);
}

/// The list of the thread, which comes back when this is dropped.
struct Paused(Option<Objects>);

impl Drop for Paused {
    fn drop(&mut self) {
        // The thread can end, and have no list any more.
        let _ = OBJECTS.try_with(|objects| objects.replace(self.0.take()));
    }
}

/// Runs `make`, whose new objects stay when the request ends, because a
/// cache of the process holds them.
pub fn permanent<T>(make: impl FnOnce() -> T) -> T {
    let paused = Paused(OBJECTS.take());
    let object = make();
    drop(paused);
    object
}
