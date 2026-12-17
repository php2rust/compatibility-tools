//! `FILTER_VALIDATE_EMAIL` and `FILTER_VALIDATE_URL` for a subset of
//! their inputs, learned from PHP 8.4.27's answers
//! (`oracle/recorders/filter_var_address.php`, `tests/data/filter_address.json`),
//! no PHP source.
//!
//! An input is answered only where the recording shows PHP's rule:
//!
//! - E-mail: a dot-atom local part (letters, digits and
//!   ``!#$%&'*+/=?^_`{|}~-``, one dot between atoms, at most 64 bytes), `@`,
//!   then a host name of at least two labels (letters, digits and `-`, 1
//!   to 63 bytes, no `-` at either end; the last label not all digits),
//!   254 bytes at most in all. It fails without an `@`, with a space, a
//!   byte over 0x7F, a dot at an end of the local part or two together, a
//!   character that is not allowed outside quotes, an empty or wrong
//!   label, a one-label domain or more than 254 bytes. Quoted local parts,
//!   comments, backslashes and `[...]` domains are refused.
//! - URL: `http` or `https` (any case), `//`, a host name (labels as
//!   above, a final dot allowed, 253 bytes at most), an optional port
//!   (empty, or digits up to 65535; digits then other bytes are refused), then any path, query and fragment of
//!   the bytes 0x21-0x7E. It fails without a `:`, with an empty host, an
//!   empty or wrong label, a bad port, or a space or a byte over 0x7F
//!   after the host. `FILTER_FLAG_PATH_REQUIRED` needs a path and
//!   `FILTER_FLAG_QUERY_REQUIRED` a `?` (an empty query counts). Other
//!   schemes, user info, `[...]` hosts, control bytes and a second `#`
//!   are refused.
//!
//! Upstream: none

use super::{FILTER_FLAG_PATH_REQUIRED, FILTER_FLAG_QUERY_REQUIRED, Unsupported};

/// The answer for one input: valid, failed, or refused.
type Answer = Result<bool, Unsupported>;

fn refuse(what: &str) -> Answer {
    Err(Unsupported(what.to_owned()))
}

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

/// `filter_var($value, FILTER_VALIDATE_EMAIL)`.
pub(super) fn validate_email(bytes: &[u8]) -> Answer {
    if bytes
        .iter()
        .any(|&b| matches!(b, b'"' | b'\\' | b'(' | b')' | b'['))
    {
        return refuse("an e-mail address with quotes, comments or a domain literal");
    }
    if bytes.iter().any(|&b| b < b' ' || b == 0x7f) {
        return refuse("an e-mail address with control bytes");
    }
    if bytes.iter().any(|&b| b == b' ' || b >= 0x80) {
        return Ok(false);
    }
    let Some(at) = bytes.iter().rposition(|&b| b == b'@') else {
        return Ok(false);
    };
    let (local, domain) = (&bytes[..at], &bytes[at + 1..]);
    if bytes.len() > 254 || local.is_empty() || local.len() > 64 {
        return Ok(false);
    }
    let local_ok = local
        .split(|&b| b == b'.')
        .all(|atom| !atom.is_empty() && atom.iter().all(|&b| is_atext(b)));
    if !local_ok {
        return Ok(false);
    }
    let labels: Vec<&[u8]> = domain.split(|&b| b == b'.').collect();
    let domain_ok = labels.len() >= 2
        && labels.iter().all(|label| is_label(label))
        && labels
            .last()
            .is_some_and(|tld| !tld.iter().all(u8::is_ascii_digit));
    Ok(domain_ok)
}

/// `filter_var($value, FILTER_VALIDATE_URL, $flags)`.
pub(super) fn validate_url(bytes: &[u8], flags: i64) -> Answer {
    let Some(colon) = bytes.iter().position(|&b| b == b':') else {
        return Ok(false);
    };
    let scheme = &bytes[..colon];
    if !scheme.eq_ignore_ascii_case(b"http") && !scheme.eq_ignore_ascii_case(b"https") {
        return refuse("a URL whose scheme is not http or https");
    }
    let Some(rest) = bytes[colon + 1..].strip_prefix(b"//") else {
        return refuse("an http URL without //");
    };
    let end = rest
        .iter()
        .position(|&b| matches!(b, b'/' | b'?' | b'#'))
        .unwrap_or(rest.len());
    let (authority, tail) = rest.split_at(end);
    if authority.iter().any(|&b| matches!(b, b'@' | b'[' | b']')) {
        return refuse("a URL with user info or an IP literal");
    }
    if tail.iter().any(|&b| b < b' ' || b == 0x7f) {
        return refuse("a URL with control bytes");
    }
    if tail
        .iter()
        .position(|&b| b == b'#')
        .is_some_and(|first| tail[first + 1..].contains(&b'#'))
    {
        return refuse("a URL with a second #");
    }
    if authority.iter().any(|&b| b >= 0x80) {
        return refuse("a URL with a non-ASCII host");
    }
    if tail.iter().any(|&b| b == b' ' || b >= 0x80) || authority.contains(&b' ') {
        return Ok(false);
    }
    let (host, port) = match authority.iter().position(|&b| b == b':') {
        Some(i) => (&authority[..i], Some(&authority[i + 1..])),
        None => (authority, None),
    };
    if host.len() > 253 {
        return refuse("a host name over 253 bytes");
    }
    let host = host.strip_suffix(b".").unwrap_or(host);
    if host.is_empty() || !host.split(|&b| b == b'.').all(is_label) {
        return Ok(false);
    }
    if let Some(port) = port
        && !port.is_empty()
    {
        if port[0].is_ascii_digit() && !port.iter().all(u8::is_ascii_digit) {
            return refuse("a port of digits then other bytes");
        }
        let valid = port.len() <= 5
            && port.iter().all(u8::is_ascii_digit)
            && port
                .iter()
                .fold(0_u32, |n, &b| n * 10 + u32::from(b - b'0'))
                <= 65_535;
        if !valid {
            return Ok(false);
        }
    }
    let before_fragment = tail.split(|&b| b == b'#').next().unwrap_or_default();
    let (path, query) = match before_fragment.iter().position(|&b| b == b'?') {
        Some(i) => (&before_fragment[..i], Some(&before_fragment[i + 1..])),
        None => (before_fragment, None),
    };
    if flags & FILTER_FLAG_PATH_REQUIRED != 0 && path.is_empty() {
        return Ok(false);
    }
    if flags & FILTER_FLAG_QUERY_REQUIRED != 0 && query.is_none() {
        return Ok(false);
    }
    Ok(true)
}
