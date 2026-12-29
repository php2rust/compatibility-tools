//! `spl_object_id()`: the number of an object, as `var_dump()` shows it
//! (`#3`).
//!
//! As in PHP, no two objects that exist at the same time have the same
//! number, and the number of an object that is gone is used again. PHP
//! numbers an object when it is created. Here an object gets its number when
//! it is first asked for, so the numbers follow that order.
//!
//! Upstream: none

use std::collections::HashMap;
use std::ptr;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};

use crate::value::value::{Object, PhpObject};

static NUMBERS: LazyLock<Mutex<Numbers>> = LazyLock::new(Mutex::default);

/// The fewest objects at which those that are gone are looked for.
const SWEEP: usize = 64;

/// An object with its number. The weak reference keeps the address from
/// being used for another object.
struct Numbered {
    object: Weak<dyn PhpObject>,
    number: i64,
}

#[derive(Default)]
struct Numbers {
    /// By the address of the object.
    given: HashMap<usize, Numbered>,
    free: Vec<i64>,
    last: i64,
    /// How many objects there were after the last sweep.
    kept: usize,
}

impl Numbers {
    #[expect(
        clippy::disallowed_types,
        reason = "a number must not keep its object alive"
    )]
    fn of(&mut self, object: &Object) -> i64 {
        let address = ptr::from_ref::<dyn PhpObject>(&**object)
            .cast::<()>()
            .addr();
        if let Some(numbered) = self.given.get(&address)
            && numbered.object.strong_count() > 0
        {
            return numbered.number;
        }
        if self.given.len() >= SWEEP.max(2 * self.kept) {
            self.sweep();
        }
        let number = self.free.pop().unwrap_or_else(|| {
            self.last += 1;
            self.last
        });
        let object = Arc::downgrade(object);
        self.given.insert(address, Numbered { object, number });
        number
    }

    /// Frees the numbers of the objects that are gone.
    fn sweep(&mut self) {
        let free = &mut self.free;
        self.given.retain(|_, numbered| {
            let is_alive = numbered.object.strong_count() > 0;
            if !is_alive {
                free.push(numbered.number);
            }
            is_alive
        });
        self.kept = self.given.len();
    }
}

/// `spl_object_id($object)`.
#[expect(
    clippy::disallowed_methods,
    reason = "a panic cannot leave the table half-written: no code of a caller runs under the lock"
)]
pub fn spl_object_id(object: &Object) -> i64 {
    NUMBERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .of(object)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::object::StdClass;
    use crate::value::value::new_object;

    #[test]
    fn a_number_belongs_to_one_object() {
        let mut numbers = Numbers::default();
        let first = new_object(StdClass::default());
        let second = new_object(StdClass::default());
        assert_eq!(numbers.of(&first), 1);
        assert_eq!(numbers.of(&second), 2);
        assert_eq!(numbers.of(&first.clone()), 1);
    }

    #[test]
    fn the_number_of_an_object_that_is_gone_is_used_again() {
        let mut numbers = Numbers::default();
        let kept = new_object(StdClass::default());
        assert_eq!(numbers.of(&kept), 1);
        for _ in 0..10 * SWEEP {
            numbers.of(&new_object(StdClass::default()));
        }
        assert!(usize::try_from(numbers.last).unwrap() <= SWEEP);
        assert_eq!(numbers.of(&kept), 1);
    }
}
