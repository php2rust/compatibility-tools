//! `HashContext`: what `hash_init()` returns, `hash_update()`,
//! `hash_final()` and `hash_copy()`, and the object's `__serialize()` /
//! `__unserialize()`, for the `md5` algorithm.
//!
//! MD5 is written from its specification (RFC 1321). The serialized state
//! is PHP's, as PHP 8.4.27 gives it in the oracle
//! (`oracle/recorders/php_value_hash_context.php`, `tests/data/hash_context.json`):
//! `[algo, options, state, 2, members]`, where the md5 state is the byte
//! count (its low 29 bits, then the rest), the four words `a`, `b`, `c`
//! and `d` (as signed 32-bit integers), the 64-byte buffer (the bytes of
//! the last block not hashed yet, then what the buffer held before) and
//! 16 integers that PHP keeps at 0 on the oracle's machine.
//!
//! Other algorithms, `HASH_HMAC` and the context's members are not
//! ported: `hash_init()` refuses another algorithm with PHP's
//! `ValueError` text.
//!
//! Upstream: none

use std::fmt::Write as _;
use std::sync::{PoisonError, RwLock};

use crate::array::{Key, PhpArray};
use crate::deep_clone::{DeepCloner, NotInstantiable};
use crate::string::PhpString;
use crate::value::{Object, PhpObject, Thrown, Value, new_object};

/// The `md5` state: the byte count, the four words and the buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Md5 {
    /// The low 29 bits of the byte count.
    lo: u32,
    /// The byte count above those 29 bits.
    hi: u32,
    words: [u32; 4],
    buffer: [u8; 64],
}

const INITIAL: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];

/// The per-step shift amounts of RFC 1321.
const SHIFTS: [u32; 64] = [
    7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
    14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
    21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
];

/// `floor(abs(sin(i + 1)) * 2^32)` for each step (RFC 1321's table T).
fn constant(i: usize) -> u32 {
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "RFC 1321 defines the table this way; every value fits in 32 bits"
    )]
    let t = ((i as f64 + 1.0).sin().abs() * 4_294_967_296.0) as u32;
    t
}

impl Md5 {
    const fn new() -> Self {
        Self {
            lo: 0,
            hi: 0,
            words: INITIAL,
            buffer: [0; 64],
        }
    }

    /// Hashes one 64-byte block into the words.
    fn block(&mut self, block: &[u8]) {
        let mut x = [0u32; 16];
        for (word, bytes) in x.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        let [mut a, mut b, mut c, mut d] = self.words;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a
                .wrapping_add(f)
                .wrapping_add(constant(i))
                .wrapping_add(x[g])
                .rotate_left(SHIFTS[i]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(rotated);
        }
        for (word, add) in self.words.iter_mut().zip([a, b, c, d]) {
            *word = word.wrapping_add(add);
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        let used = (self.lo & 0x3f) as usize;
        let size = data.len();
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the count keeps its low 29 bits in lo and the rest in hi, as PHP's"
        )]
        {
            let saved = self.lo;
            self.lo = saved.wrapping_add(size as u32) & 0x1fff_ffff;
            if self.lo < saved {
                self.hi = self.hi.wrapping_add(1);
            }
            self.hi = self.hi.wrapping_add((size as u64 >> 29) as u32);
        }
        if used > 0 {
            let available = 64 - used;
            if data.len() < available {
                self.buffer[used..used + data.len()].copy_from_slice(data);
                return;
            }
            self.buffer[used..].copy_from_slice(&data[..available]);
            data = &data[available..];
            let buffer = self.buffer;
            self.block(&buffer);
        }
        let mut blocks = data.chunks_exact(64);
        for block in blocks.by_ref() {
            self.block(block);
        }
        let rest = blocks.remainder();
        self.buffer[..rest.len()].copy_from_slice(rest);
    }

    /// The digest, from a copy of the state.
    fn digest(&self) -> [u8; 16] {
        let mut state = self.clone();
        let used = (self.lo & 0x3f) as usize;
        let padding = if used < 56 { 56 - used } else { 120 - used };
        let mut tail = vec![0u8; padding];
        tail[0] = 0x80;
        // The length is in bits, little-endian
        let length = (u64::from(self.hi) << 29 | u64::from(self.lo)) << 3;
        tail.extend_from_slice(&length.to_le_bytes());
        state.update(&tail);
        let mut digest = [0u8; 16];
        for (bytes, word) in digest.chunks_exact_mut(4).zip(state.words) {
            bytes.copy_from_slice(&word.to_le_bytes());
        }
        digest
    }

    /// The state array of `__serialize()`.
    fn to_array(&self) -> PhpArray {
        let mut state = vec![Value::Int(i64::from(self.lo)), Value::Int(i64::from(self.hi))];
        #[expect(
            clippy::cast_possible_wrap,
            reason = "PHP writes the words as signed 32-bit integers"
        )]
        state.extend(self.words.iter().map(|&w| Value::Int(i64::from(w as i32))));
        state.push(Value::String(PhpString::from(self.buffer.to_vec())));
        state.extend((0..16).map(|_| Value::Int(0)));
        PhpArray::list(state)
    }

    /// The state from what `to_array()` gives; `None` when it is not one.
    fn from_array(state: &PhpArray) -> Option<Self> {
        let values: Vec<&Value> = state.values().collect();
        if values.len() != 23 {
            return None;
        }
        let int = |i: usize| match values[i] {
            Value::Int(n) => Some(*n),
            _ => None,
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "PHP keeps 32-bit words; it reads back what it wrote"
        )]
        let word = |i: usize| int(i).map(|n| n as u32);
        let Value::String(buffer) = values[6] else {
            return None;
        };
        let buffer: [u8; 64] = buffer.as_bytes().try_into().ok()?;
        Some(Self {
            lo: word(0)?,
            hi: word(1)?,
            words: [word(2)?, word(3)?, word(4)?, word(5)?],
            buffer,
        })
    }
}

/// The `__serialize()` magic number of a context.
const MAGIC: i64 = 2;

/// A `HashContext` object.
#[derive(Debug)]
pub struct HashContext {
    state: RwLock<Option<Md5>>,
}

impl HashContext {
    pub const CLASS: &'static str = "HashContext";

    /// `hash_init($algo)`.
    ///
    /// # Errors
    ///
    /// PHP's `ValueError` for an algorithm that is not ported.
    pub fn init(algo: &str) -> Result<Self, Thrown> {
        if !algo.eq_ignore_ascii_case("md5") {
            return Err(Thrown::new(
                "ValueError",
                "hash_init(): Argument #1 ($algo) must be a valid hashing algorithm",
                0,
            ));
        }
        Ok(Self {
            state: RwLock::new(Some(Md5::new())),
        })
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "every write leaves the state whole, so a panic cannot leave it half-written"
    )]
    fn with<R>(&self, f: impl FnOnce(&mut Option<Md5>) -> R) -> R {
        f(&mut self.state.write().unwrap_or_else(PoisonError::into_inner))
    }

    fn finalized() -> Thrown {
        Thrown::new(
            "TypeError",
            "hash_update(): Argument #1 ($context) must be a valid, non-finalized HashContext",
            0,
        )
    }

    /// `hash_update($context, $data)`.
    ///
    /// # Errors
    ///
    /// PHP's `TypeError` once the context is finalized.
    pub fn update(&self, data: &[u8]) -> Result<(), Thrown> {
        self.with(|state| match state {
            Some(md5) => {
                md5.update(data);
                Ok(())
            }
            None => Err(Self::finalized()),
        })
    }

    /// `hash_final($context)`: the digest in lowercase hexadecimal; the
    /// context cannot be used again.
    ///
    /// # Errors
    ///
    /// PHP's `TypeError` once the context is finalized.
    pub fn finalize(&self) -> Result<String, Thrown> {
        let md5 = self.with(Option::take).ok_or_else(|| {
            Thrown::new(
                "TypeError",
                "hash_final(): Argument #1 ($context) must be a valid, non-finalized HashContext",
                0,
            )
        })?;
        let mut hex = String::with_capacity(32);
        for byte in md5.digest() {
            let _ = write!(hex, "{byte:02x}");
        }
        Ok(hex)
    }

    /// `hash_copy($context)`.
    ///
    /// # Errors
    ///
    /// PHP's `TypeError` once the context is finalized.
    pub fn copy(&self) -> Result<Self, Thrown> {
        let md5 = self.with(|state| state.clone()).ok_or_else(|| {
            Thrown::new(
                "TypeError",
                "hash_copy(): Argument #1 ($context) must be a valid, non-finalized HashContext",
                0,
            )
        })?;
        Ok(Self {
            state: RwLock::new(Some(md5)),
        })
    }

    /// `__serialize()`: `[algo, options, state, 2, members]`.
    ///
    /// # Errors
    ///
    /// PHP's `Exception` for a finalized context.
    pub fn serialize(&self) -> Result<PhpArray, Thrown> {
        let md5 = self.with(|state| state.clone()).ok_or_else(|| {
            Thrown::new(
                "Exception",
                "HashContext for algorithm \"md5\" cannot be serialized",
                0,
            )
        })?;
        Ok(PhpArray::list([
            Value::from("md5"),
            Value::Int(0),
            Value::Array(md5.to_array()),
            Value::Int(MAGIC),
            Value::Array(PhpArray::new()),
        ]))
    }

    /// The context `__unserialize($data)` makes; `None` for data that is
    /// not an md5 context's.
    pub fn unserialize(data: &PhpArray) -> Option<Self> {
        let get = |i: i64| data.get(&Key::Int(i));
        let algo_is_md5 = matches!(get(0), Some(Value::String(s)) if s.as_bytes().eq_ignore_ascii_case(b"md5"));
        if !algo_is_md5 || get(1) != Some(&Value::Int(0)) || get(3) != Some(&Value::Int(MAGIC)) {
            return None;
        }
        let Some(Value::Array(state)) = get(2) else {
            return None;
        };
        Some(Self {
            state: RwLock::new(Some(Md5::from_array(state)?)),
        })
    }
}

impl PhpObject for HashContext {
    fn class(&self) -> &str {
        Self::CLASS
    }

    fn properties(&self) -> PhpArray {
        PhpArray::new()
    }

    fn deep_clone(&self, _: &mut DeepCloner) -> Result<Object, NotInstantiable> {
        self.copy()
            .map(new_object)
            .map_err(|_| NotInstantiable::of_type(Self::CLASS))
    }

    fn call_method(&self, name: &str, _arguments: &[Value]) -> Option<Result<Value, Thrown>> {
        name.eq_ignore_ascii_case("__serialize")
            .then(|| self.serialize().map(Value::Array))
    }
}
