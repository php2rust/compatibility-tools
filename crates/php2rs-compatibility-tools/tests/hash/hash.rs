//! `hash()` and its family against PHP 8.4.27 (`tests/data/hash.json`,
//! recorded by `oracle/recorders/php_hash.php`).
//!
//! Upstream: none

#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use std::sync::LazyLock;

use php2rs_compatibility_tools::hash::{Hasher, Output, hash, hash_equals, hash_hmac};
use php2rs_compatibility_tools::value::url::{bin2hex, hex2bin};
use php2rs_compatibility_tools::value::{PhpString, Thrown};
use serde_json::Value as Json;

static RECORDED: LazyLock<Json> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/hash.json")).unwrap());

fn cases(name: &str) -> &'static [Json] {
    RECORDED[name].as_array().unwrap()
}

fn bytes(hex: &Json) -> Vec<u8> {
    hex2bin(hex.as_str().unwrap().as_bytes()).unwrap()
}

fn length(json: &Json) -> usize {
    usize::try_from(json.as_u64().unwrap()).unwrap()
}

/// The recorder's `data()`.
fn data(length: usize, from: usize) -> Vec<u8> {
    (from..from + length)
        .map(|i| u8::try_from((i * 167 + i / 251 * 13 + 5) & 255).unwrap())
        .collect()
}

/// Each algorithm with the digest recorded for it.
fn digests(recorded: &Json) -> impl Iterator<Item = (&'static str, &str)> {
    let names = cases("algorithms")
        .iter()
        .map(|name| name.as_str().unwrap());
    names.zip(
        recorded
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d.as_str().unwrap()),
    )
}

#[test]
fn hashes() {
    assert_ne!(cases("hash").len(), 0);
    for case in cases("hash") {
        let data = data(length(&case[0]), 0);
        for (algo, digest) in digests(&case[1]) {
            let got = hash(algo.as_bytes(), &data, Output::Hex).unwrap();
            assert_eq!(
                got,
                PhpString::from(digest),
                "{algo} of {} bytes",
                data.len()
            );
        }
    }
}

#[test]
fn macs() {
    assert_ne!(cases("hmac").len(), 0);
    for case in cases("hmac") {
        let (key, data) = (data(length(&case[0]), 1000), data(length(&case[1]), 0));
        // The cryptographic algorithms are the first of the list.
        for (algo, digest) in digests(&case[2]) {
            let got = hash_hmac(algo.as_bytes(), &data, &key, Output::Hex).unwrap();
            assert_eq!(
                got,
                PhpString::from(digest),
                "{algo} of {} bytes with a key of {}",
                data.len(),
                key.len()
            );
        }
    }
}

#[test]
fn data_in_parts() {
    for case in cases("parts") {
        let data = data(length(&case[1]), 0);
        for (algo, digest) in digests(&case[2]) {
            let mut hasher = Hasher::new(algo.as_bytes()).unwrap();
            for part in data.chunks(length(&case[0])) {
                hasher.update(part);
            }
            let got = bin2hex(hasher.finalize(Output::Binary).as_bytes());
            assert_eq!(got, digest.as_bytes(), "{algo}: {}, {}", case[0], case[1]);
        }
    }
}

/// PHP's answer, or the refusal of an algorithm that only this crate
/// lacks.
fn check(got: Result<PhpString, Thrown>, recorded: &Json, case: &Json) {
    let expected = recorded[1].as_str().unwrap();
    match got {
        Ok(digest) => {
            assert_eq!(recorded[0], "ok", "{case}");
            assert_eq!(digest, PhpString::from(expected), "{case}");
        }
        Err(thrown) if recorded[0] == "ok" => {
            let message = thrown.message.to_string_lossy();
            assert!(
                message.ends_with("is not supported by this port"),
                "{case}: {message}"
            );
        }
        Err(thrown) => {
            assert_eq!(recorded[0], thrown.class.as_str(), "{case}");
            assert_eq!(thrown.message, PhpString::from(expected), "{case}");
        }
    }
}

#[test]
fn names() {
    let ported: Vec<_> = digests(&cases("hash")[0][1])
        .map(|(algo, _)| algo)
        .collect();
    for case in cases("names") {
        let algo = bytes(&case[0]);
        let hashed = hash(&algo, b"x", Output::Hex);
        let name = String::from_utf8_lossy(&algo).to_ascii_lowercase();
        assert_eq!(hashed.is_ok(), ported.contains(&name.as_str()), "{case}");
        check(hashed, &case[2], case);
        check(hash_hmac(&algo, b"x", b"k", Output::Hex), &case[3], case);
        let started = Hasher::new(&algo).map(|hasher| hasher.finalize(Output::Hex));
        check(started, &case[4], case);
    }
}

#[test]
fn equality() {
    for case in cases("equals") {
        let got = hash_equals(&bytes(&case[0]), &bytes(&case[1]));
        assert_eq!(case[2], got, "{case}");
    }
}
