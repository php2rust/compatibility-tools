//! PHP's default random engine: `mt_srand()`, `mt_rand()`,
//! `mt_rand($min, $max)` and `shuffle()`, on the Mersenne Twister MT19937
//! (Matsumoto and Nishimura's published algorithm: 624 words,
//! `init_genrand()` seeding, tempering). Written from the algorithm's paper
//! and the PHP manual, and checked against PHP 8.4.27's answers
//! (`tests/data/mt_rand.json`); no PHP source code.
//!
//! What was observed:
//!
//! - `mt_srand($seed)` takes the low 32 bits of the seed.
//! - `mt_rand()` is the tempered 32-bit word shifted right by one bit.
//! - A draw in `[0, max]` (`mt_rand($min, $max)` draws in `[0, $max -
//!   $min]` and adds `$min`) is the 32-bit word masked when `max + 1` is a
//!   power of two, else the word modulo `max + 1`, drawing again while the
//!   word lies in the uneven tail above the last whole multiple; a range
//!   wider than 32 bits takes two words (the first one low).
//! - `shuffle()` walks the list from the end: for each position `n` from
//!   the last down to 1 it swaps `n` with a draw in `[0, n]`.
//! - Without a seed, the engine seeds itself at random.
//!
//! The state is per thread, as each PHP request has its own.
//!
//! `random_bytes()` and `random_int()` take the operating system's secure
//! random numbers instead, and no seed has an effect on them.
//!
//! Upstream: none

use std::cell::RefCell;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

use crate::value::value::Thrown;

const N: usize = 624;
const M: usize = 397;

struct Mt {
    state: [u32; N],
    next: usize,
}

impl Mt {
    fn seeded(seed: u32) -> Self {
        let mut state = [0_u32; N];
        state[0] = seed;
        for i in 1..N {
            let previous = state[i - 1];
            // `i` < 624 always fits in a u32.
            let index = u32::try_from(i).unwrap_or_default();
            state[i] = 1_812_433_253_u32
                .wrapping_mul(previous ^ (previous >> 30))
                .wrapping_add(index);
        }
        let mut mt = Self { state, next: N };
        mt.reload();
        mt
    }

    fn reload(&mut self) {
        for i in 0..N {
            let upper = self.state[i] & 0x8000_0000;
            let lower = self.state[(i + 1) % N] & 0x7fff_ffff;
            let mixed = upper | lower;
            let mut value = self.state[(i + M) % N] ^ (mixed >> 1);
            if mixed & 1 != 0 {
                value ^= 0x9908_b0df;
            }
            self.state[i] = value;
        }
        self.next = 0;
    }

    /// The next tempered 32-bit word.
    fn generate(&mut self) -> u32 {
        if self.next >= N {
            self.reload();
        }
        let mut y = self.state[self.next];
        self.next += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// A draw in `[0, max]` from 32-bit words.
    fn range32(&mut self, max: u32) -> u32 {
        let mut result = self.generate();
        if max == u32::MAX {
            return result;
        }
        let size = max + 1;
        if size.is_power_of_two() {
            return result & (size - 1);
        }
        let limit = u32::MAX - (u32::MAX % size) - 1;
        while result > limit {
            result = self.generate();
        }
        result % size
    }

    /// Two words, the first one low.
    fn generate64(&mut self) -> u64 {
        let low = u64::from(self.generate());
        (u64::from(self.generate()) << 32) | low
    }

    /// A draw in `[0, max]` for a range wider than 32 bits.
    fn range64(&mut self, max: u64) -> u64 {
        let mut result = self.generate64();
        if max == u64::MAX {
            return result;
        }
        let size = max + 1;
        if size.is_power_of_two() {
            return result & (size - 1);
        }
        let limit = u64::MAX - (u64::MAX % size) - 1;
        while result > limit {
            result = self.generate64();
        }
        result % size
    }

    fn range(&mut self, max: u64) -> u64 {
        match u32::try_from(max) {
            Ok(max) => u64::from(self.range32(max)),
            Err(_) => self.range64(max),
        }
    }
}

thread_local! {
    static ENGINE: RefCell<Option<Mt>> = const { RefCell::new(None) };
}

/// Runs `f` on this thread's engine, seeding it at random first when
/// nothing seeded it.
fn with_engine<T>(f: impl FnOnce(&mut Mt) -> T) -> T {
    ENGINE.with(|engine| {
        let mut engine = engine.borrow_mut();
        let mt = engine.get_or_insert_with(|| {
            let mut hasher = RandomState::new().build_hasher();
            hasher.write_u8(0);
            // The low 32 bits of a random hash.
            Mt::seeded(u32::try_from(hasher.finish() & 0xffff_ffff).unwrap_or_default())
        });
        f(mt)
    })
}

/// `mt_srand($seed)` (and `srand($seed)`, its alias).
pub fn mt_srand(seed: i64) {
    let seed = u32::try_from(seed & 0xffff_ffff).unwrap_or_default();
    ENGINE.with(|engine| *engine.borrow_mut() = Some(Mt::seeded(seed)));
}

/// `mt_rand()`: in `[0, 2^31 - 1]`.
pub fn mt_rand() -> i64 {
    i64::from(with_engine(Mt::generate) >> 1)
}

/// `mt_rand($min, $max)`.
///
/// # Errors
///
/// PHP's `ValueError` message when `$max` is below `$min`.
#[expect(
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    reason = "PHP's (zend_ulong) arithmetic on the bounds"
)]
pub fn mt_rand_range(min: i64, max: i64) -> Result<i64, String> {
    if max < min {
        return Err(
            "mt_rand(): Argument #2 ($max) must be greater than or equal to argument #1 ($min)"
                .to_owned(),
        );
    }
    let span = (max as u64).wrapping_sub(min as u64);
    Ok((min as u64).wrapping_add(with_engine(|mt| mt.range(span))) as i64)
}

/// `shuffle()`'s swaps on `values`.
pub fn shuffle<T>(values: &mut [T]) {
    with_engine(|mt| {
        for n in (1..values.len()).rev() {
            let j = usize::try_from(mt.range(n as u64)).unwrap_or_default();
            values.swap(n, j);
        }
    });
}

/// `random_bytes(N)`, for a length known when the program is built.
///
/// # Errors
///
/// `Random\RandomException` when the system gives no random numbers.
pub fn random_array<const N: usize>() -> Result<[u8; N], Thrown> {
    let mut bytes = [0; N];
    fill(&mut bytes)?;
    Ok(bytes)
}

/// `random_bytes($length)`.
///
/// # Errors
///
/// PHP's `ValueError` for a length below 1, and
/// `Random\RandomException` when the system gives no random numbers.
pub fn random_bytes(length: i64) -> Result<Vec<u8>, Thrown> {
    let length = usize::try_from(length)
        .ok()
        .filter(|length| *length > 0)
        .ok_or_else(|| {
            let message = "random_bytes(): Argument #1 ($length) must be greater than 0";
            Thrown::new("ValueError", message, 0)
        })?;
    let mut bytes = vec![0; length];
    fill(&mut bytes)?;
    Ok(bytes)
}

/// `random_int($min, $max)`: every value is equally likely.
///
/// # Errors
///
/// PHP's `ValueError` when `$min` is above `$max`, and
/// `Random\RandomException` when the system gives no random numbers.
pub fn random_int(min: i64, max: i64) -> Result<i64, Thrown> {
    if min > max {
        return Err(Thrown::new(
            "ValueError",
            "random_int(): Argument #1 ($min) must be less than or equal to argument #2 ($max)",
            0,
        ));
    }
    let Some(count) = max.abs_diff(min).checked_add(1) else {
        // Every integer.
        return random_array().map(i64::from_ne_bytes);
    };
    // The draws above the last whole multiple of `count` are dropped.
    let limit = u64::MAX - u64::MAX % count;
    loop {
        let drawn = random_array().map(u64::from_ne_bytes)?;
        if drawn < limit {
            return Ok(min.wrapping_add_unsigned(drawn % count));
        }
    }
}

fn fill(bytes: &mut [u8]) -> Result<(), Thrown> {
    getrandom::fill(bytes).map_err(|_| {
        Thrown::new(
            "Random\\RandomException",
            "Failed to retrieve randomness from the operating system",
            0,
        )
    })
}
