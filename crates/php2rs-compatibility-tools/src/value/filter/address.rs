//! `FILTER_VALIDATE_EMAIL`, `FILTER_VALIDATE_URL`, `FILTER_VALIDATE_IP`,
//! `FILTER_VALIDATE_DOMAIN` and `FILTER_VALIDATE_MAC`, learned from PHP
//! 8.4.27's answers (`oracle/recorders/filter_var_address.php`,
//! `filter_var_more.php`), no PHP source.
//!
//! The recorded rules:
//!
//! - E-mail: a local part, `@` and a domain, 254 bytes at most in all.
//!   The local part has words with one dot between them, 64 characters at
//!   most (the quotes do not count, an escaped pair is one). A word is an
//!   atom (letters, digits and ``!#$%&'*+/=?^_`{|}~-``) or a quoted string:
//!   the bytes 0x01-0x7F without tab, line feed, carriage return, space
//!   and `"`, or a backslash and any byte up to 0x7F. The domain is a
//!   host name of at least two labels (letters, digits and `-`, 1 to 63
//!   bytes, no `-` at either end; the last label not all digits), or
//!   `[...]` with an IPv4 address, or an IPv6 address after `IPv6:` (any
//!   case; `::` stands for two or more groups). Comments and all other bytes fail.
//!   With `FILTER_FLAG_EMAIL_UNICODE` an atom and a quoted string can also
//!   have the characters of `\pL` and `\pN`.
//! - URL: the bytes 0x21-0x7E only, which `parse_url()` reads, with a
//!   scheme. The host can be absent only with the schemes `mailto`,
//!   `news` and `file` (in lower case). With `http` and `https` (any
//!   case) the host is a host name (labels as above, a final dot allowed,
//!   253 bytes at most) or an IPv6 address in brackets; the host of
//!   another scheme is not looked at. User and password have letters,
//!   digits, ``!$&'()*+,-.:;=_~`` and `%` with two hexadecimal digits.
//!   `FILTER_FLAG_PATH_REQUIRED` needs a path and
//!   `FILTER_FLAG_QUERY_REQUIRED` a `?` (an empty query counts).
//! - IP: the ranges of the flags are in [`is_reserved()`], [`is_private()`]
//!   and [`is_global()`]. An IPv6 address that ends as an IPv4 one is
//!   always reserved and never private.
//! - Domain: labels of 1 to 63 bytes, 253 in all without a final dot, or
//!   `''`; with `FILTER_FLAG_HOSTNAME` labels as above, and not `''`.
//! - MAC: six groups of two hexadecimal digits with `-` or `:`, or three of
//!   four with `.`.
//!
//! Upstream: none

use std::str;

use super::{
    FILTER_FLAG_EMAIL_UNICODE, FILTER_FLAG_GLOBAL_RANGE, FILTER_FLAG_HOSTNAME, FILTER_FLAG_IPV4,
    FILTER_FLAG_IPV6, FILTER_FLAG_NO_PRIV_RANGE, FILTER_FLAG_NO_RES_RANGE,
    FILTER_FLAG_PATH_REQUIRED, FILTER_FLAG_QUERY_REQUIRED, Options, letters,
};
use crate::value::net::{parse_ipv4, parse_ipv6};
use crate::value::url::parse_url;
use crate::value::value::Thrown;

/// `atext` of RFC 5322: the bytes of an unquoted local part's atoms.
const fn is_atext(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'/'
                | b'='
                | b'?'
                | b'^'
                | b'_'
                | b'`'
                | b'{'
                | b'|'
                | b'}'
                | b'~'
                | b'-'
        )
}

/// A host name label: letters, digits and `-`, 1 to 63 bytes, no `-` at
/// either end.
fn is_label(label: &[u8]) -> bool {
    (1..=63).contains(&label.len())
        && label
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || b == b'-')
        && label.first() != Some(&b'-')
        && label.last() != Some(&b'-')
}

/// The length of the character of `\pL` or `\pN` outside ASCII at the start
/// of `bytes`.
fn letter_length(bytes: &[u8]) -> Option<usize> {
    let length = match bytes.first()? {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return None,
    };
    let c = str::from_utf8(bytes.get(..length)?).ok()?.chars().next()?;
    letters::is_letter_or_number(c).then_some(length)
}

/// The number of characters of a local part, without the quotes; `None`
/// when it is not one.
fn local_part_length(mut rest: &[u8], is_unicode: bool) -> Option<usize> {
    let letter = |bytes| letter_length(bytes).filter(|_| is_unicode);
    let mut length = 0;
    loop {
        if let Some(mut quoted) = rest.strip_prefix(b"\"") {
            loop {
                match quoted {
                    [b'"', after @ ..] => {
                        rest = after;
                        break;
                    }
                    [b'\\', 0..=0x7f, after @ ..] => quoted = after,
                    [0x80..=0xff, ..] => quoted = &quoted[letter(quoted)?..],
                    [0 | b'\t' | b'\n' | b'\r' | b' ' | b'\\', ..] | [] => return None,
                    [_, after @ ..] => quoted = after,
                }
                length += 1;
            }
        } else {
            let before = length;
            while let Some(size) = match rest.first() {
                Some(&byte) if is_atext(byte) => Some(1),
                _ => letter(rest),
            } {
                rest = &rest[size..];
                length += 1;
            }
            if length == before {
                return None;
            }
        }
        match rest {
            [] => return Some(length),
            [b'.', after @ ..] => {
                length += 1;
                rest = after;
            }
            _ => return None,
        }
    }
}

/// An IPv6 address in which `::` stands for two or more groups.
fn is_mail_ipv6(address: &[u8]) -> bool {
    let groups: usize = address
        .split(|&b| b == b':')
        .map(|group| match group {
            [] => 0,
            group if group.contains(&b'.') => 2,
            _ => 1,
        })
        .sum();
    parse_ipv6(address).is_some() && (groups == 8 || groups <= 6)
}

/// `[127.0.0.1]` or `[IPv6:::1]`, without the brackets.
fn is_address_literal(literal: &[u8]) -> bool {
    match literal.split_at_checked(5) {
        Some((prefix, address)) if prefix.eq_ignore_ascii_case(b"ipv6:") => is_mail_ipv6(address),
        _ => parse_ipv4(literal).is_some(),
    }
}

fn is_mail_domain(domain: &[u8]) -> bool {
    if let Some(literal) = domain
        .strip_prefix(b"[")
        .and_then(|rest| rest.strip_suffix(b"]"))
    {
        return is_address_literal(literal);
    }
    let labels: Vec<&[u8]> = domain.split(|&b| b == b'.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| is_label(label))
        && labels
            .last()
            .is_some_and(|tld| !tld.iter().all(u8::is_ascii_digit))
}

/// `filter_var($value, FILTER_VALIDATE_EMAIL, $flags)`.
pub(super) fn validate_email(bytes: &[u8], flags: i64) -> bool {
    let is_unicode = flags & FILTER_FLAG_EMAIL_UNICODE != 0;
    let Some(at) = bytes.iter().rposition(|&b| b == b'@') else {
        return false;
    };
    bytes.len() <= 254
        && local_part_length(&bytes[..at], is_unicode).is_some_and(|length| length <= 64)
        && is_mail_domain(&bytes[at + 1..])
}

/// A host name: labels, 253 bytes at most without a final dot. The label
/// before a final dot can end with `-`.
fn is_host_name(name: &[u8]) -> bool {
    let (name, start) = match name.strip_suffix(b".") {
        Some(name) => {
            let hyphens = name.iter().rev().take_while(|&&b| b == b'-').count();
            (name, &name[..name.len() - hyphens])
        }
        None => (name, name),
    };
    name.len() <= 253
        && name.split(|&b| b == b'.').all(|label| label.len() <= 63)
        && start.split(|&b| b == b'.').all(is_label)
}

/// The host of an `http` or `https` URL.
fn is_http_host(host: &[u8]) -> bool {
    if let Some(address) = host
        .strip_prefix(b"[")
        .and_then(|rest| rest.strip_suffix(b"]"))
    {
        return parse_ipv6(address).is_some();
    }
    is_host_name(host)
}

/// A user or a password of a URL.
fn is_user_info(mut rest: &[u8]) -> bool {
    loop {
        rest = match rest {
            [] => return true,
            [b'%', high, low, after @ ..]
                if high.is_ascii_hexdigit() && low.is_ascii_hexdigit() =>
            {
                after
            }
            [byte, after @ ..]
                if byte.is_ascii_alphanumeric() || b"!$&'()*+,-.:;=_~".contains(byte) =>
            {
                after
            }
            _ => return false,
        };
    }
}

/// `filter_var($value, FILTER_VALIDATE_URL, $flags)`.
pub(super) fn validate_url(bytes: &[u8], flags: i64) -> bool {
    if !bytes.iter().all(u8::is_ascii_graphic) {
        return false;
    }
    let Some(url) = parse_url(bytes) else {
        return false;
    };
    let Some(scheme) = &url.scheme else {
        return false;
    };
    let is_http = scheme.eq_ignore_ascii_case(b"http") || scheme.eq_ignore_ascii_case(b"https");
    let host_ok = match &url.host {
        Some(host) => !is_http || is_http_host(host),
        None => matches!(scheme.as_slice(), b"mailto" | b"news" | b"file"),
    };
    host_ok
        && [&url.user, &url.pass]
            .into_iter()
            .flatten()
            .all(|text| is_user_info(text))
        && (flags & FILTER_FLAG_PATH_REQUIRED == 0 || url.path.is_some())
        && (flags & FILTER_FLAG_QUERY_REQUIRED == 0 || url.query.is_some())
}

/// `filter_var($value, FILTER_VALIDATE_DOMAIN, $flags)`.
pub(super) fn validate_domain(bytes: &[u8], flags: i64) -> bool {
    if flags & FILTER_FLAG_HOSTNAME != 0 {
        return is_host_name(bytes);
    }
    let domain = bytes.strip_suffix(b".").unwrap_or(bytes);
    bytes.is_empty()
        || (domain.len() <= 253
            && domain
                .split(|&b| b == b'.')
                .all(|label| (1..=63).contains(&label.len())))
}

/// `filter_var($value, FILTER_VALIDATE_MAC, $options)`.
pub(super) fn validate_mac(bytes: &[u8], options: &Options) -> Result<bool, Thrown> {
    let wanted = match options.text("separator") {
        None => None,
        Some(&[separator]) => Some(separator),
        Some(_) => return Err(options.value_error("separator", "must be one character long")),
    };
    let Some(&separator) = bytes.iter().find(|byte| !byte.is_ascii_hexdigit()) else {
        return Ok(false);
    };
    let (groups, digits) = match separator {
        b'-' | b':' => (6, 2),
        b'.' => (3, 4),
        _ => return Ok(false),
    };
    let mut parts = bytes.split(|&byte| byte == separator);
    Ok(wanted.is_none_or(|wanted| wanted == separator)
        && parts.clone().count() == groups
        && parts.all(|part| part.len() == digits && part.iter().all(u8::is_ascii_hexdigit)))
}

const fn is_private(address: [u8; 4]) -> bool {
    matches!(address, [10, ..] | [172, 16..=31, ..] | [192, 168, ..])
}

const fn is_reserved(address: [u8; 4]) -> bool {
    matches!(address, [0 | 127 | 240.., ..] | [169, 254, ..])
}

const fn is_global(address: [u8; 4]) -> bool {
    !is_private(address)
        && !is_reserved(address)
        && !matches!(
            address,
            [100, 64..=127, ..]
                | [192, 0, 0 | 2, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        )
}

/// `fc00::/7`
const fn is_private_v6(address: [u8; 16]) -> bool {
    address[0] & 0xfe == 0xfc
}

/// `::`, `::1`, `::ffff:0:0/96` and `fe80::/10`.
fn is_reserved_v6(address: [u8; 16]) -> bool {
    match address {
        [0xfe, second, ..] => second & 0xc0 == 0x80,
        [.., 0xff, 0xff, _, _, _, _] => address[..10] == [0; 10],
        _ => address[..15] == [0; 15] && address[15] <= 1,
    }
}

fn is_global_v6(address: [u8; 16]) -> bool {
    !is_private_v6(address)
        && !is_reserved_v6(address)
        && !matches!(
            address,
            [0x01, 0, 0, 0, 0, 0, 0, 0, ..]
                | [0x20, 0x01, 0 | 1, ..]
                | [0x20, 0x01, 0x0d, 0xb8, ..]
                | [0x20, 0x02, ..]
        )
}

/// `filter_var($value, FILTER_VALIDATE_IP, $flags)`.
pub(super) fn validate_ip(bytes: &[u8], flags: i64) -> bool {
    let any = flags & (FILTER_FLAG_IPV4 | FILTER_FLAG_IPV6) == 0;
    // The family of the address, and whether it is private, reserved and
    // global.
    let (family, private, reserved, global) = if let Some(address) = parse_ipv4(bytes) {
        (
            FILTER_FLAG_IPV4,
            is_private(address),
            is_reserved(address),
            is_global(address),
        )
    } else if let Some(address) = parse_ipv6(bytes) {
        if bytes.contains(&b'.') {
            (FILTER_FLAG_IPV6, false, true, false)
        } else {
            (
                FILTER_FLAG_IPV6,
                is_private_v6(address),
                is_reserved_v6(address),
                is_global_v6(address),
            )
        }
    } else {
        return false;
    };
    (any || flags & family != 0)
        && [
            (FILTER_FLAG_NO_PRIV_RANGE, private),
            (FILTER_FLAG_NO_RES_RANGE, reserved),
            (FILTER_FLAG_GLOBAL_RANGE, !global),
        ]
        .into_iter()
        .all(|(flag, refused)| flags & flag == 0 || !refused)
}
