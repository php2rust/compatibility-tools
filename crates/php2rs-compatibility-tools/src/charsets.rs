//! The charsets with one byte per character that libxml reads through
//! iconv, and the names of the others, as recorded from PHP (`data/dom/charsets.tsv`, written by
//! `scripts/dom_charsets.py`).
//!
//! Upstream: none

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// The characters of the bytes from 0x80 on, and the bytes in front of them
/// whose character iconv puts together with theirs.
pub struct Table([Option<(char, Vec<u8>)>; 128]);

/// What libxml finds under a name.
pub enum Charset {
    /// Nothing: libxml reports an unsupported encoding.
    Unknown,
    /// More than one byte per character, not ASCII below 0x80, or only
    /// ICU's, which libxml asks for the names iconv does not know.
    Other,
    OneByte(&'static Table),
}

struct Charsets {
    iconv: HashMap<&'static str, Option<Table>>,
    icu: HashSet<&'static str>,
}

static CHARSETS: LazyLock<Charsets> = LazyLock::new(|| {
    let mut iconv = HashMap::new();
    let mut lines = include_str!("../data/dom/charsets.tsv").lines();
    let icu = lines.next_back().unwrap_or_default().split(',').collect();
    for line in lines {
        let (names, chars) = line.split_once('\t').unwrap_or((line, ""));
        for name in names.split(',') {
            let table = (!chars.is_empty()).then(|| {
                let mut table = [const { None }; 128];
                for (to, code) in table.iter_mut().zip(chars.split(' ')) {
                    let (code, joined) = code.split_once('+').unwrap_or((code, ""));
                    let joined = joined.split('.').flat_map(|b| u8::from_str_radix(b, 16));
                    *to = u32::from_str_radix(code, 16)
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| (c, joined.collect()));
                }
                Table(table)
            });
            iconv.insert(name, table);
        }
    }
    Charsets { iconv, icu }
});

/// The charset of a name, in any case.
pub fn find(name: &str) -> Charset {
    match CHARSETS.iconv.get(name.to_ascii_uppercase().as_str()) {
        Some(Some(table)) => Charset::OneByte(table),
        Some(None) => Charset::Other,
        None if is_icu(name) => Charset::Other,
        None => Charset::Unknown,
    }
}

/// Whether ICU has a converter of this name, which may have `x-` in front.
fn is_icu(name: &str) -> bool {
    let has = |name: &str| CHARSETS.icu.contains(compared(name).as_str());
    has(name)
        || matches!(name.as_bytes(), [b'x' | b'X', b'-', ..]) && name.get(2..).is_some_and(has)
}

/// A name as ICU compares it: only letters and digits, in lower case and
/// without the zeros in front of a number.
fn compared(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars().filter(char::is_ascii_alphanumeric).peekable();
    while let Some(c) = chars.next() {
        let is_leading_zero = c == '0'
            && !out.ends_with(|c: char| c.is_ascii_digit())
            && chars.peek().is_some_and(char::is_ascii_digit);
        if !is_leading_zero {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

impl Table {
    /// `bytes` as text; `None` with a byte that has no character, or with
    /// two whose characters iconv puts together.
    pub fn decode(&self, bytes: &[u8]) -> Option<String> {
        let mut text = String::with_capacity(bytes.len());
        let mut before = 0;
        for &byte in bytes {
            text.push(match byte.checked_sub(0x80) {
                None => char::from(byte),
                Some(at) => match self.0.get(usize::from(at)) {
                    Some(Some((c, joined))) if !joined.contains(&before) => *c,
                    _ => return None,
                },
            });
            before = byte;
        }
        Some(text)
    }
}
