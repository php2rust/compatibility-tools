//! PHP's `version_compare()`, written from the PHP manual and checked
//! against PHP 8.4's answers on every pair of 40 versions with every
//! operator (`tests/version_compare.rs`, recorded by
//! `oracle/recorders/php_value_version_compare.php`).

use std::cmp::Ordering;

/// `version_compare($version1, $version2)`: -1, 0 or 1.
pub fn version_compare(version1: &[u8], version2: &[u8]) -> i32 {
    match (version1.is_empty(), version2.is_empty()) {
        (true, true) => return 0,
        (true, false) => return -1,
        (false, true) => return 1,
        (false, false) => {}
    }
    let v1 = canonical(version1);
    let v2 = canonical(version2);
    compare_canonical(&v1, &v2)
}

/// `version_compare($version1, $version2, $operator)` for `<`, `lt`,
/// `<=`, `le`, `>`, `gt`, `>=`, `ge`, `==`, `=`, `eq`, `!=`, `<>` and
/// `ne`; `None` for another operator (PHP's `ValueError`).
pub fn version_compare_op(version1: &[u8], version2: &[u8], operator: &str) -> Option<bool> {
    let c = version_compare(version1, version2);
    Some(match operator {
        "<" | "lt" => c == -1,
        "<=" | "le" => c != 1,
        ">" | "gt" => c == 1,
        ">=" | "ge" => c != -1,
        "==" | "=" | "eq" => c == 0,
        "!=" | "<>" | "ne" => c != 0,
        _ => return None,
    })
}

/// The canonical form: `-`, `_` and `+` become `.`, a `.` goes between
/// a digit and a non-digit, other non-alphanumeric characters become `.`,
/// and no two dots follow each other. A version that starts with `#` is
/// kept as it is.
fn canonical(version: &[u8]) -> Vec<u8> {
    if version.first() == Some(&b'#') {
        return version.to_vec();
    }
    let digit = |c: u8| c.is_ascii_digit() && c != b'.';
    let non_digit = |c: u8| !c.is_ascii_digit() && c != b'.';
    let mut out = Vec::with_capacity(version.len() * 2);
    let Some((&first, rest)) = version.split_first() else {
        return out;
    };
    out.push(first);
    let mut lp = first;
    for &c in rest {
        let last_is_dot = out.last() == Some(&b'.');
        if matches!(c, b'-' | b'_' | b'+') {
            if !last_is_dot {
                out.push(b'.');
            }
        } else if (non_digit(lp) && digit(c)) || (digit(lp) && non_digit(c)) {
            if !last_is_dot {
                out.push(b'.');
            }
            out.push(c);
        } else if !c.is_ascii_alphanumeric() {
            if !last_is_dot {
                out.push(b'.');
            }
        } else {
            out.push(c);
        }
        lp = c;
    }
    // PHP 8.4 drops a trailing dot (PHP 8.3 kept it: "1." < "1").
    if out.last() == Some(&b'.') {
        out.pop();
    }
    out
}

/// The order of a special form, by the longest name that starts it
/// (in PHP's list order); -6 for none.
fn special_form_order(form: &[u8]) -> i32 {
    const FORMS: [(&[u8], i32); 10] = [
        (b"dev", 0),
        (b"alpha", 1),
        (b"a", 1),
        (b"beta", 2),
        (b"b", 2),
        (b"RC", 3),
        (b"rc", 3),
        (b"#", 4),
        (b"pl", 5),
        (b"p", 5),
    ];
    FORMS
        .iter()
        .find(|(name, _)| form.starts_with(name))
        .map_or(-6, |(_, order)| *order)
}

fn compare_special(a: &[u8], b: &[u8]) -> i32 {
    match special_form_order(a).cmp(&special_form_order(b)) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `strtol($s, NULL, 10)` of a part that starts with a digit.
fn strtol(part: &[u8]) -> i64 {
    part.iter()
        .take_while(|c| c.is_ascii_digit())
        .fold(0_i64, |n, &c| {
            n.saturating_mul(10).saturating_add(i64::from(c - b'0'))
        })
}

const NUMBER: &[u8] = b"#N#";

/// PHP's walk over the two canonical versions: part by part while both
/// have text left and each part so far was followed by a dot; then, if
/// the parts were equal, what follows the last part decides.
fn compare_canonical(v1: &[u8], v2: &[u8]) -> i32 {
    let (mut p1, mut p2) = (v1, v2);
    let (mut n1, mut n2) = (true, true);
    let mut compare = 0;
    while !p1.is_empty() && !p2.is_empty() && n1 && n2 {
        let (part1, rest1) = split_part(p1);
        let (part2, rest2) = split_part(p2);
        n1 = rest1.is_some();
        n2 = rest2.is_some();
        let d1 = part1.first().is_some_and(u8::is_ascii_digit);
        let d2 = part2.first().is_some_and(u8::is_ascii_digit);
        compare = match (d1, d2) {
            (true, true) => match strtol(part1).cmp(&strtol(part2)) {
                Ordering::Less => -1,
                Ordering::Equal => 0,
                Ordering::Greater => 1,
            },
            (false, false) => compare_special(part1, part2),
            (true, false) => compare_special(NUMBER, part2),
            (false, true) => compare_special(part1, NUMBER),
        };
        if compare != 0 {
            return compare;
        }
        if let Some(rest) = rest1 {
            p1 = rest;
        }
        if let Some(rest) = rest2 {
            p2 = rest;
        }
    }
    if n1 {
        if p1.first().is_some_and(u8::is_ascii_digit) {
            1
        } else {
            version_compare(p1, NUMBER)
        }
    } else if n2 {
        if p2.first().is_some_and(u8::is_ascii_digit) {
            -1
        } else {
            version_compare(NUMBER, p2)
        }
    } else {
        compare
    }
}

/// The text up to the first dot, and what follows the dot if there is
/// one.
fn split_part(s: &[u8]) -> (&[u8], Option<&[u8]>) {
    s.iter()
        .position(|&c| c == b'.')
        .map_or((s, None), |i| (&s[..i], Some(&s[i + 1..])))
}
