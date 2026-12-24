//! `FILTER_VALIDATE_EMAIL` and `FILTER_VALIDATE_URL`, learned from PHP
//! 8.4.27's answers (`oracle/recorders/filter_var_address.php`,
//! `tests/data/filter_address.json`), no PHP source.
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
//! - URL: the bytes 0x21-0x7E only, which `parse_url()` reads, with a
//!   scheme. The host can be absent only with the schemes `mailto`,
//!   `news` and `file` (in lower case). With `http` and `https` (any
//!   case) the host is a host name (labels as above, a final dot allowed,
//!   253 bytes at most) or an IPv6 address in brackets; the host of
//!   another scheme is not looked at. User and password have letters,
//!   digits, ``!$&'()*+,-.:;=_~`` and `%` with two hexadecimal digits.
//!   `FILTER_FLAG_PATH_REQUIRED` needs a path and
//!   `FILTER_FLAG_QUERY_REQUIRED` a `?` (an empty query counts).
//!
//! Upstream: none

use super::{FILTER_FLAG_PATH_REQUIRED, FILTER_FLAG_QUERY_REQUIRED};
use crate::value::net::{parse_ipv4, parse_ipv6};
use crate::value::url::parse_url;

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

/// The number of characters of a local part, without the quotes; `None`
/// when it is not one.
fn local_part_length(mut rest: &[u8]) -> Option<usize> {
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
                    [0 | b'\t' | b'\n' | b'\r' | b' ' | b'\\' | 0x80.., ..] | [] => return None,
                    [_, after @ ..] => quoted = after,
                }
                length += 1;
            }
        } else {
            let atom = rest.iter().take_while(|&&b| is_atext(b)).count();
            if atom == 0 {
                return None;
            }
            length += atom;
            rest = &rest[atom..];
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

/// `filter_var($value, FILTER_VALIDATE_EMAIL)`.
pub(super) fn validate_email(bytes: &[u8]) -> bool {
    let Some(at) = bytes.iter().rposition(|&b| b == b'@') else {
        return false;
    };
    bytes.len() <= 254
        && local_part_length(&bytes[..at]).is_some_and(|length| length <= 64)
        && is_mail_domain(&bytes[at + 1..])
}

/// The host of an `http` or `https` URL.
fn is_http_host(host: &[u8]) -> bool {
    if let Some(address) = host
        .strip_prefix(b"[")
        .and_then(|rest| rest.strip_suffix(b"]"))
    {
        return parse_ipv6(address).is_some();
    }
    let host = host.strip_suffix(b".").unwrap_or(host);
    host.len() <= 253 && host.split(|&b| b == b'.').all(is_label)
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
