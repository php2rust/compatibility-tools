//! PHP's `time()` and `microtime(true)`: seconds since the Unix epoch.
//!
//! Tests replace the clock for the current thread, as
//! symfony/phpunit-bridge's `ClockMock` does for a `time-sensitive` test
//! class: [`mock`] (whole seconds) or [`mock_at`] (a float, as
//! `ClockMock::withClockMock(1729990780.75)`) fixes the clock (and through
//! it `gmdate()` without a timestamp, `strtotime()` without a base) until
//! the guard is dropped, and [`sleep`] and [`usleep`] move the mocked
//! clock forward. Under the mock, `time()` is the clock cut to an integer
//! and `microtime(true)` the clock itself, as `ClockMock` gives them.
//!
//! Upstream: none

use std::cell::Cell;
use std::sync::LazyLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

thread_local! {
    static MOCKED: Cell<Option<f64>> = const { Cell::new(None) };
}

/// `time()`. A clock before 1970 reads as the epoch.
pub fn time() -> i64 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ClockMock's time() is (int) of the float clock"
    )]
    MOCKED.with(Cell::get).map_or_else(
        || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| {
                    i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
                })
        },
        |now| now as i64,
    )
}

/// `microtime(true)`: seconds since the Unix epoch, with a fraction. A
/// clock mocked with [`mock`] reads as its whole second.
pub fn microtime() -> f64 {
    MOCKED.with(Cell::get).unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |elapsed| elapsed.as_secs_f64())
    })
}

/// `hrtime(true)`: nanoseconds from a point that stays the same while the
/// program runs, never going back. Under the mock it is the mocked clock's
/// seconds and, in nine digits, nanoseconds.
pub fn hrtime() -> i64 {
    static ORIGIN: LazyLock<Instant> = LazyLock::new(Instant::now);
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ClockMock cuts the seconds and the nanoseconds to integers"
    )]
    MOCKED.with(Cell::get).map_or_else(
        || i64::try_from(ORIGIN.elapsed().as_nanos()).unwrap_or(i64::MAX),
        |now| {
            let seconds = now.trunc();
            let nanoseconds = ((now - seconds) * 1e9) as i64;
            (seconds as i64)
                .saturating_mul(1_000_000_000)
                .saturating_add(nanoseconds)
        },
    )
}

/// Whether the clock of this thread is mocked.
pub fn is_mocked() -> bool {
    MOCKED.with(Cell::get).is_some()
}

/// Restores the clock that was in place when [`mock`] was called.
#[must_use = "the clock is restored when the guard is dropped"]
pub struct MockClock {
    previous: Option<f64>,
}

impl Drop for MockClock {
    fn drop(&mut self) {
        MOCKED.with(|mocked| mocked.set(self.previous));
    }
}

/// Fixes `time()` at `now` on this thread until the guard is dropped.
pub fn mock(now: i64) -> MockClock {
    #[expect(clippy::cast_precision_loss, reason = "the mocked clock is a float")]
    mock_at(now as f64)
}

/// Fixes `microtime(true)` at `now` (and `time()` at its integer part) on
/// this thread until the guard is dropped.
pub fn mock_at(now: f64) -> MockClock {
    let previous = MOCKED.with(|mocked| mocked.replace(Some(now)));
    MockClock { previous }
}

/// `sleep($seconds)` under a mocked clock: the clock moves forward. Has no
/// effect on the real clock.
pub fn sleep(seconds: i64) {
    #[expect(clippy::cast_precision_loss, reason = "the mocked clock is a float")]
    advance(seconds as f64);
}

/// `usleep($microseconds)` under a mocked clock: the clock moves forward by
/// `$microseconds / 1000000`. Has no effect on the real clock.
pub fn usleep(microseconds: i64) {
    #[expect(clippy::cast_precision_loss, reason = "ClockMock divides by 1e6")]
    advance(microseconds as f64 / 1_000_000.0);
}

fn advance(seconds: f64) {
    MOCKED.with(|mocked| {
        if let Some(now) = mocked.get() {
            mocked.set(Some(now + seconds));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mocking_is_scoped() {
        let real = time();
        {
            let _clock = mock(42);
            assert_eq!(time(), 42);
            sleep(3);
            assert_eq!(time(), 45);
            {
                let _inner = mock(7);
                assert_eq!(time(), 7);
            }
            assert_eq!(time(), 45);
        }
        assert!(time() >= real);
    }

    #[test]
    fn monotonic_clock() {
        let first = hrtime();
        assert!(hrtime() >= first);
        let _clock = mock_at(1_729_990_780.75);
        assert_eq!(hrtime(), 1_729_990_780_750_000_000);
    }

    #[test]
    fn float_clock() {
        let _clock = mock_at(1_729_990_780.75);
        assert!(is_mocked());
        assert_eq!(time(), 1_729_990_780);
        assert!((microtime() - 1_729_990_780.75).abs() < 1e-6);
        usleep(250_000);
        assert_eq!(time(), 1_729_990_781);
        assert!((microtime() - 1_729_990_781.0).abs() < 1e-6);
    }
}
