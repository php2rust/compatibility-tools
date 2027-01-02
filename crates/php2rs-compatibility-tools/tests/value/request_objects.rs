//! Objects that refer to each other are free at the end of a request.
//!
//! Upstream: none

#![expect(
    clippy::disallowed_types,
    reason = "the objects share each other, as PHP objects do"
)]

use std::mem;
use std::sync::{Arc, Mutex, Weak};

use php2rs_compatibility_tools::value::{PhpArray, PhpObject, Value, request_objects};
use rstest::rstest;

/// An object with one property.
#[derive(Debug, Default)]
struct Holder(Mutex<Value>);

impl PhpObject for Holder {
    fn class(&self) -> &'static str {
        "Holder"
    }

    fn properties(&self) -> PhpArray {
        let value = self.0.lock().map_or(Value::Null, |value| value.clone());
        PhpArray::from_iter([("value", value)])
    }

    fn release(&self) -> Vec<Value> {
        self.0
            .lock()
            .map_or(Vec::new(), |mut value| vec![mem::take(&mut *value)])
    }
}

fn new_holder() -> Arc<Holder> {
    let holder = Arc::new(Holder::default());
    request_objects::add(|| {
        let object: Weak<dyn PhpObject> = Arc::downgrade(&holder) as _;
        object
    });
    holder
}

fn set(holder: &Holder, value: Arc<Holder>) {
    if let Ok(mut own) = holder.0.lock() {
        *own = Value::Object(value);
    }
}

/// Two objects that hold each other, and a weak reference to the first.
fn ring() -> Weak<Holder> {
    let (first, second) = (new_holder(), new_holder());
    set(&first, Arc::clone(&second));
    set(&second, Arc::clone(&first));
    Arc::downgrade(&first)
}

#[rstest]
#[case::with_a_list(true, 0)]
#[case::without_a_list(false, 1)]
fn a_ring_after_the_request(#[case] with_list: bool, #[case] references: usize) {
    if with_list {
        request_objects::start();
    }
    let object = ring();
    request_objects::free();
    assert_eq!(object.strong_count(), references);
}

#[test]
fn a_ring_stays_until_the_request_ends() {
    request_objects::start();
    let object = ring();
    // More objects than the first length at which the list is made shorter.
    for _ in 0..10_000 {
        drop(new_holder());
    }
    let during = object.strong_count();
    request_objects::free();
    assert_eq!((during, object.strong_count()), (1, 0));
}

#[test]
fn an_object_of_a_cache_keeps_its_value() {
    request_objects::start();
    let in_use = request_objects::permanent(new_holder);
    set(&in_use, new_holder());
    let object = ring();
    request_objects::free();
    let value = in_use.properties().values().next().cloned();
    assert_eq!(
        (
            object.strong_count(),
            matches!(value, Some(Value::Object(_)))
        ),
        (0, true)
    );
}

#[test]
fn a_long_chain_is_freed_without_recursion() {
    request_objects::start();
    let first = new_holder();
    let mut last = Arc::clone(&first);
    for _ in 0..200_000 {
        let next = new_holder();
        set(&last, Arc::clone(&next));
        last = next;
    }
    set(&last, Arc::clone(&first));
    let object = Arc::downgrade(&first);
    drop((first, last));
    request_objects::free();
    assert_eq!(object.strong_count(), 0);
}
