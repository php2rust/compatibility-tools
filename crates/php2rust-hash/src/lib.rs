//! PHP's `hash()`, `hash_hmac()`, `hash_equals()` and, for data that comes
//! in parts, `hash_init()`, `hash_update()` and `hash_final()`.
//!
//! The digests come from the `RustCrypto` crates, `twox-hash` and
//! `crc32fast`; this crate adds PHP's algorithm names, its order of the
//! digest's bytes and its errors, checked against PHP 8.4.27
//! (`tests/data/hash.json`).
//!
//! Upstream: none

use std::fmt;
use std::hash::Hasher as _;

use hmac::{Hmac, KeyInit, Mac};
use md5::Md5;
use php2rust_value::url::bin2hex;
use php2rust_value::{PhpString, Thrown};
use sha1::Sha1;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512, Sha512_224, Sha512_256};
use subtle::ConstantTimeEq;
use twox_hash::{XxHash3_64, XxHash3_128, XxHash64};

/// The names `hash_algos()` gives in PHP 8.4 that this crate does not
/// compute.
const NOT_PORTED: &[&str] = &[
    "md2",
    "md4",
    "sha3-224",
    "sha3-256",
    "sha3-384",
    "sha3-512",
    "ripemd128",
    "ripemd160",
    "ripemd256",
    "ripemd320",
    "whirlpool",
    "tiger128,3",
    "tiger160,3",
    "tiger192,3",
    "tiger128,4",
    "tiger160,4",
    "tiger192,4",
    "snefru",
    "snefru256",
    "gost",
    "gost-crypto",
    "adler32",
    "crc32",
    "crc32c",
    "fnv132",
    "fnv1a32",
    "fnv164",
    "fnv1a64",
    "joaat",
    "murmur3a",
    "murmur3c",
    "murmur3f",
    "xxh32",
    "haval128,3",
    "haval160,3",
    "haval192,3",
    "haval224,3",
    "haval256,3",
    "haval128,4",
    "haval160,4",
    "haval192,4",
    "haval224,4",
    "haval256,4",
    "haval128,5",
    "haval160,5",
    "haval192,5",
    "haval224,5",
    "haval256,5",
];

/// How a digest is returned: PHP's `$binary` argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// `false`, the default: lower-case hex digits.
    Hex,
    /// `true`: the bytes themselves.
    Binary,
}

impl Output {
    fn of(self, digest: &[u8]) -> PhpString {
        match self {
            Self::Hex => PhpString::from(bin2hex(digest)),
            Self::Binary => PhpString::from(digest),
        }
    }
}

/// A digest being computed.
trait Running: Send {
    fn update(&mut self, data: &[u8]);
    fn digest(self: Box<Self>) -> Vec<u8>;
}

impl<D: Digest + Send> Running for D {
    fn update(&mut self, data: &[u8]) {
        Digest::update(self, data);
    }

    fn digest(self: Box<Self>) -> Vec<u8> {
        (*self).finalize().to_vec()
    }
}

struct Crc32b(crc32fast::Hasher);

impl Running for Crc32b {
    fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    fn digest(self: Box<Self>) -> Vec<u8> {
        self.0.finalize().to_be_bytes().to_vec()
    }
}

struct Xxh64(XxHash64);

impl Running for Xxh64 {
    fn update(&mut self, data: &[u8]) {
        self.0.write(data);
    }

    fn digest(self: Box<Self>) -> Vec<u8> {
        self.0.finish().to_be_bytes().to_vec()
    }
}

struct Xxh3(XxHash3_64);

impl Running for Xxh3 {
    fn update(&mut self, data: &[u8]) {
        self.0.write(data);
    }

    fn digest(self: Box<Self>) -> Vec<u8> {
        self.0.finish().to_be_bytes().to_vec()
    }
}

struct Xxh128(XxHash3_128);

impl Running for Xxh128 {
    fn update(&mut self, data: &[u8]) {
        self.0.write(data);
    }

    fn digest(self: Box<Self>) -> Vec<u8> {
        self.0.finish_128().to_be_bytes().to_vec()
    }
}

/// `hash_init($algo)`, `hash_update()` and `hash_final()`, for data read in
/// parts. `php2rust_value::hash_context::HashContext` is the PHP object,
/// which can be serialized, for `md5` only.
pub struct Hasher(Box<dyn Running>);

impl fmt::Debug for Hasher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Hasher")
    }
}

impl Hasher {
    /// `hash_init($algo)`.
    ///
    /// # Errors
    ///
    /// PHP's `ValueError` for a name PHP does not have, and an `Error` for
    /// one that only this crate lacks.
    pub fn new(algo: &[u8]) -> Result<Self, Thrown> {
        Self::for_function("hash_init", algo)
    }

    fn for_function(function: &str, algo: &[u8]) -> Result<Self, Thrown> {
        Ok(Self(match algo.to_ascii_lowercase().as_slice() {
            b"md5" => Box::new(Md5::new()),
            b"sha1" => Box::new(Sha1::new()),
            b"sha224" => Box::new(Sha224::new()),
            b"sha256" => Box::new(Sha256::new()),
            b"sha384" => Box::new(Sha384::new()),
            b"sha512" => Box::new(Sha512::new()),
            b"sha512/224" => Box::new(Sha512_224::new()),
            b"sha512/256" => Box::new(Sha512_256::new()),
            b"crc32b" => Box::new(Crc32b(crc32fast::Hasher::new())),
            b"xxh64" => Box::new(Xxh64(XxHash64::with_seed(0))),
            b"xxh3" => Box::new(Xxh3(XxHash3_64::new())),
            b"xxh128" => Box::new(Xxh128(XxHash3_128::new())),
            name => return Err(refused(function, name, "a valid hashing algorithm")),
        }))
    }

    /// `hash_update($context, $data)`.
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    /// `hash_final($context, $binary)`.
    #[must_use]
    pub fn finalize(self, output: Output) -> PhpString {
        output.of(&self.0.digest())
    }
}

/// The error for an algorithm (in lower case) that cannot be used.
fn refused(function: &str, algo: &[u8], wanted: &str) -> Thrown {
    match NOT_PORTED.iter().find(|name| name.as_bytes() == algo) {
        Some(name) => Thrown::new(
            "Error",
            format!("{function}(): the algorithm \"{name}\" is not supported by this port"),
            0,
        ),
        None => Thrown::new(
            "ValueError",
            format!("{function}(): Argument #1 ($algo) must be {wanted}"),
            0,
        ),
    }
}

/// `hash($algo, $data, $binary)`.
///
/// # Errors
///
/// As [`Hasher::new`].
pub fn hash(algo: &[u8], data: &[u8], output: Output) -> Result<PhpString, Thrown> {
    let mut hasher = Hasher::for_function("hash", algo)?;
    hasher.update(data);
    Ok(hasher.finalize(output))
}

/// `hash_hmac($algo, $data, $key, $binary)`.
///
/// # Errors
///
/// PHP's `ValueError` for a name PHP does not have or a checksum (`crc32b`,
/// `xxh64`...), and an `Error` for an algorithm that only this crate lacks.
pub fn hash_hmac(
    algo: &[u8],
    data: &[u8],
    key: &[u8],
    output: Output,
) -> Result<PhpString, Thrown> {
    const FUNCTION: &str = "hash_hmac";
    let mac = match algo.to_ascii_lowercase().as_slice() {
        b"md5" => mac::<Hmac<Md5>>,
        b"sha1" => mac::<Hmac<Sha1>>,
        b"sha224" => mac::<Hmac<Sha224>>,
        b"sha256" => mac::<Hmac<Sha256>>,
        b"sha384" => mac::<Hmac<Sha384>>,
        b"sha512" => mac::<Hmac<Sha512>>,
        b"sha512/224" => mac::<Hmac<Sha512_224>>,
        b"sha512/256" => mac::<Hmac<Sha512_256>>,
        name => {
            let checksum = [
                &b"adler32"[..],
                b"crc32",
                b"fnv",
                b"joaat",
                b"murmur",
                b"xxh",
            ]
            .iter()
            .any(|prefix| name.starts_with(prefix));
            let name = if checksum { &b""[..] } else { name };
            return Err(refused(
                FUNCTION,
                name,
                "a valid cryptographic hashing algorithm",
            ));
        }
    };
    Ok(output.of(&mac(data, key)?))
}

fn mac<M: Mac + KeyInit>(data: &[u8], key: &[u8]) -> Result<Vec<u8>, Thrown> {
    // HMAC takes a key of any length; the trait is wider than HMAC.
    let mut mac = <M as KeyInit>::new_from_slice(key)
        .map_err(|error| Thrown::new("Error", error.to_string(), 0))?;
    mac.update(data);
    Ok(mac.finalize().into_bytes().to_vec())
}

/// `hash_equals($known_string, $user_string)`: in a time that depends on
/// the lengths only.
#[must_use]
pub fn hash_equals(known: &[u8], user: &[u8]) -> bool {
    known.ct_eq(user).into()
}
