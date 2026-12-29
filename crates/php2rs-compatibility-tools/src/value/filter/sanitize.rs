//! The `FILTER_SANITIZE_*` filters and `FILTER_UNSAFE_RAW`, learned from
//! PHP 8.4.27's answers (`oracle/recorders/filter_var_more.php`), no PHP
//! source.
//!
//! Upstream: none

use super::{
    FILTER_FLAG_ALLOW_FRACTION, FILTER_FLAG_ALLOW_SCIENTIFIC, FILTER_FLAG_ALLOW_THOUSAND,
    FILTER_FLAG_EMPTY_STRING_NULL, FILTER_FLAG_ENCODE_AMP, FILTER_FLAG_ENCODE_HIGH,
    FILTER_FLAG_ENCODE_LOW, FILTER_FLAG_NO_ENCODE_QUOTES, FILTER_FLAG_STRIP_BACKTICK,
    FILTER_FLAG_STRIP_HIGH, FILTER_FLAG_STRIP_LOW,
};
use crate::value::html::{self, Quotes};
use crate::value::strip_tags::{Space, strip};

/// The bytes that the flags do not strip.
fn stripped(bytes: &[u8], flags: i64) -> Vec<u8> {
    let has = |flag| flags & flag != 0;
    let mut out = bytes.to_vec();
    out.retain(|byte| match byte {
        ..=0x1f => !has(FILTER_FLAG_STRIP_LOW),
        b'`' => !has(FILTER_FLAG_STRIP_BACKTICK),
        0x7f.. => !has(FILTER_FLAG_STRIP_HIGH),
        _ => true,
    });
    out
}

/// `&#` and the number of the byte for those that `encodes`.
fn encoded(bytes: &[u8], encodes: impl Fn(u8) -> bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &byte in bytes {
        if encodes(byte) {
            out.extend_from_slice(format!("&#{byte};").as_bytes());
        } else {
            out.push(byte);
        }
    }
    out
}

fn kept(bytes: &[u8], keeps: impl Fn(u8) -> bool) -> Vec<u8> {
    bytes.iter().copied().filter(|&byte| keeps(byte)).collect()
}

/// `FILTER_UNSAFE_RAW`; `None` is null.
pub(super) fn unsafe_raw(bytes: &[u8], flags: i64) -> Option<Vec<u8>> {
    if bytes.is_empty() && flags & FILTER_FLAG_EMPTY_STRING_NULL != 0 {
        return None;
    }
    Some(encoded(&stripped(bytes, flags), |byte| match byte {
        ..=0x1f => flags & FILTER_FLAG_ENCODE_LOW != 0,
        b'&' => flags & FILTER_FLAG_ENCODE_AMP != 0,
        0x7f.. => flags & FILTER_FLAG_ENCODE_HIGH != 0,
        _ => false,
    }))
}

/// `FILTER_SANITIZE_STRING`; `None` is null. Unlike `strip_tags()`, it takes
/// a `<` before a space as a tag.
pub(super) fn string(bytes: &[u8], flags: i64) -> Option<Vec<u8>> {
    let text = encoded(&stripped(bytes, flags), |byte| match byte {
        ..=0x1f => flags & FILTER_FLAG_ENCODE_LOW != 0,
        b'"' | b'\'' => flags & FILTER_FLAG_NO_ENCODE_QUOTES == 0,
        b'&' => flags & FILTER_FLAG_ENCODE_AMP != 0,
        0x7f.. => flags & FILTER_FLAG_ENCODE_HIGH != 0,
        _ => false,
    });
    let text = strip(&text, b"", Space::InTag);
    (!text.is_empty() || flags & FILTER_FLAG_EMPTY_STRING_NULL == 0).then_some(text)
}

/// `FILTER_SANITIZE_ENCODED`
pub(super) fn percent_encoded(bytes: &[u8], flags: i64) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for byte in stripped(bytes, flags) {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_') {
            out.push(byte);
        } else {
            out.extend_from_slice(format!("%{byte:02X}").as_bytes());
        }
    }
    out
}

/// `FILTER_SANITIZE_SPECIAL_CHARS`
pub(super) fn special_chars(bytes: &[u8], flags: i64) -> Vec<u8> {
    encoded(&stripped(bytes, flags), |byte| match byte {
        ..=0x1f | b'"' | b'&' | b'\'' | b'<' | b'>' => true,
        0x7f.. => flags & FILTER_FLAG_ENCODE_HIGH != 0,
        _ => false,
    })
}

/// `FILTER_SANITIZE_FULL_SPECIAL_CHARS`
pub(super) fn full_special_chars(bytes: &[u8], flags: i64) -> Vec<u8> {
    let quotes = if flags & FILTER_FLAG_NO_ENCODE_QUOTES == 0 {
        Quotes::Both
    } else {
        Quotes::None
    };
    html::htmlentities_once(bytes, quotes)
}

/// `FILTER_SANITIZE_EMAIL`
pub(super) fn email(bytes: &[u8]) -> Vec<u8> {
    kept(bytes, |byte| {
        byte.is_ascii_alphanumeric() || b"!#$%&'*+-=?^_`{|}~@.[]".contains(&byte)
    })
}

/// `FILTER_SANITIZE_URL`
pub(super) fn url(bytes: &[u8]) -> Vec<u8> {
    kept(bytes, |byte| byte.is_ascii_graphic())
}

/// `FILTER_SANITIZE_NUMBER_INT`
pub(super) fn number_int(bytes: &[u8]) -> Vec<u8> {
    kept(bytes, |byte| {
        byte.is_ascii_digit() || matches!(byte, b'+' | b'-')
    })
}

/// `FILTER_SANITIZE_NUMBER_FLOAT`
pub(super) fn number_float(bytes: &[u8], flags: i64) -> Vec<u8> {
    kept(bytes, |byte| match byte {
        b'0'..=b'9' | b'+' | b'-' => true,
        b'.' => flags & FILTER_FLAG_ALLOW_FRACTION != 0,
        b',' => flags & FILTER_FLAG_ALLOW_THOUSAND != 0,
        b'e' | b'E' => flags & FILTER_FLAG_ALLOW_SCIENTIFIC != 0,
        _ => false,
    })
}

/// `FILTER_SANITIZE_ADD_SLASHES`
pub(super) fn add_slashes(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    for &byte in bytes {
        match byte {
            0 => out.extend_from_slice(b"\\0"),
            b'"' | b'\'' | b'\\' => out.extend_from_slice(&[b'\\', byte]),
            byte => out.push(byte),
        }
    }
    out
}
