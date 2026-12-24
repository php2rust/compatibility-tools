//! `random_bytes()` and `random_int()`: the errors as PHP 8.4.27 gives
//! them, and the bounds of what is drawn.
//!
//! Upstream: none

use std::collections::BTreeSet;

use php2rs_compatibility_tools::value::random::{random_array, random_bytes, random_int};
use php2rs_compatibility_tools::value::{PhpString, Thrown};

fn assert_value_error<T>(got: Result<T, Thrown>, message: &str) {
    let Err(thrown) = got else {
        panic!("no exception: {message}");
    };
    assert_eq!(thrown.class, "ValueError");
    assert_eq!(thrown.message, PhpString::from(message));
}

#[test]
fn errors() {
    for length in [0, -1, i64::MIN] {
        assert_value_error(
            random_bytes(length),
            "random_bytes(): Argument #1 ($length) must be greater than 0",
        );
    }
    for (min, max) in [(5, 4), (i64::MAX, i64::MIN)] {
        assert_value_error(
            random_int(min, max),
            "random_int(): Argument #1 ($min) must be less than or equal to argument #2 ($max)",
        );
    }
}

#[test]
fn lengths() {
    assert_eq!(random_bytes(7).unwrap().len(), 7);
    assert_ne!(random_array::<32>().unwrap(), random_array::<32>().unwrap());
}

#[test]
fn ranges() {
    for (min, max) in [
        (5, 5),
        (-2, 3),
        (i64::MIN, i64::MIN + 2),
        (i64::MAX - 2, i64::MAX),
    ] {
        let drawn: BTreeSet<_> = (0..2000).map(|_| random_int(min, max).unwrap()).collect();
        // Missing one of six values in 2000 draws has a chance below 1e-150.
        assert_eq!(drawn, (min..=max).collect());
    }
    assert_ne!(
        random_int(i64::MIN, i64::MAX).unwrap(),
        random_int(i64::MIN, i64::MAX).unwrap()
    );
}
