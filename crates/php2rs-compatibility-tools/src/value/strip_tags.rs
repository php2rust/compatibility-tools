//! `strip_tags($string, $allowed_tags)`, written from the PHP manual and PHP
//! 8.4.27's recorded answers (`oracle/recorders/php_value_strip_tags.php`,
//! `tests/value/data/strip_tags.json`), no PHP source.
//!
//! Upstream: none

/// What the current byte is in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Text,
    /// `<a ...>`
    Tag,
    /// `<? ... ?>`
    Php,
    /// `<! ... >`
    Declaration,
    /// `<!-- ... -->`
    Comment,
}

/// What a `<` before a space is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Space {
    /// Text, as `strip_tags()` has it.
    AfterText,
    /// The start of a tag, as `FILTER_SANITIZE_STRING` has it.
    InTag,
}

/// `strip_tags($string, $allowed_tags)`: `allowed` is the list of tags as a
/// text (`<a><br>`), empty when no tag stays. PHP's other form, an array of
/// names, is the same text.
pub fn strip_tags(string: &[u8], allowed: &[u8]) -> Vec<u8> {
    strip(string, allowed, Space::AfterText)
}

pub(super) fn strip(string: &[u8], allowed: &[u8], space: Space) -> Vec<u8> {
    // Whether a `<` before `rest` is text.
    let starts_text = |rest: &[u8]| {
        space == Space::AfterText
            && rest
                .first()
                .is_some_and(|&next| next.is_ascii_whitespace() || next == b'\x0B')
    };
    let end = allowed.iter().position(|&byte| byte == 0);
    let allowed = allowed[..end.unwrap_or(allowed.len())].to_ascii_lowercase();
    let mut out = Vec::with_capacity(string.len());
    let mut tag: Vec<u8> = Vec::new();
    let mut state = State::Text;
    let mut quote = None;
    let mut depth = 0_usize;
    let mut parentheses = 0_i64;
    let mut is_xml = false;
    for (at, &byte) in string.iter().enumerate() {
        if byte == 0 {
            continue;
        }
        let before = &string[..at];
        let is_quote = matches!(byte, b'"' | b'\'') && quote.is_none_or(|open| open == byte);
        let next_quote = if quote.is_some() { None } else { Some(byte) };
        match (state, byte) {
            (State::Text, b'<') if !starts_text(&string[at + 1..]) => {
                state = State::Tag;
                tag.clear();
                tag.push(byte);
            }
            (State::Comment, b'>') if quote.is_none() && before.ends_with(b"--") => {
                state = State::Text;
            }
            (State::Comment, _) => {}
            // A nested `<` counts, also after a comment has ended the tag.
            (_, b'>') if depth > 0 => depth -= 1,
            (State::Text, _) => out.push(byte),
            (_, b'<' | b'>') if quote.is_some() => {}
            (State::Tag, b'<') if !starts_text(&string[at + 1..]) => depth += 1,
            (State::Tag, b'>') if is_xml && before.ends_with(b"-") => {}
            (State::Tag, b'>') => {
                tag.push(byte);
                if !allowed.is_empty() && is_allowed(&tag, &allowed) {
                    out.append(&mut tag);
                }
                state = State::Text;
                is_xml = false;
            }
            (State::Tag, b'!') if before.ends_with(b"<") => state = State::Declaration,
            (State::Tag, b'?') if before.ends_with(b"<") => state = State::Php,
            (State::Tag, _) => {
                tag.push(byte);
                if is_quote {
                    quote = next_quote;
                }
            }
            (State::Php, b'(') if quote.is_none() => parentheses += 1,
            (State::Php, b')') if quote.is_none() => parentheses -= 1,
            (State::Php, b'>') if parentheses == 0 && before.ends_with(b"?") => state = State::Text,
            // At the start of the text, `<?xml` is PHP code.
            (State::Php, b'l' | b'L') if at > 4 && ends_with(before, b"<?xm") => {
                state = State::Tag;
                is_xml = true;
            }
            (State::Declaration, b'-') if before.ends_with(b"!-") => state = State::Comment,
            (State::Declaration, b'e' | b'E') if ends_with(before, b"doctyp") => {
                state = State::Tag;
            }
            (State::Declaration, b'>') => state = State::Text,
            (State::Php | State::Declaration, _) if is_quote && !before.ends_with(b"\\") => {
                quote = next_quote;
            }
            (State::Php | State::Declaration, _) => {}
        }
    }
    out
}

/// Whether `text` ends with `end`, in any case.
fn ends_with(text: &[u8], end: &[u8]) -> bool {
    text.len()
        .checked_sub(end.len())
        .is_some_and(|start| text[start..].eq_ignore_ascii_case(end))
}

/// Whether `allowed` has the name of `tag`.
fn is_allowed(tag: &[u8], allowed: &[u8]) -> bool {
    let Some(inner) = tag.strip_prefix(b"<") else {
        return false;
    };
    let mut name = vec![b'<'];
    let mut rest = inner
        .strip_prefix(b"/")
        .unwrap_or_else(|| inner.trim_ascii_start());
    while let [byte, after @ ..] = rest
        && !byte.is_ascii_whitespace()
        && *byte != b'>'
        && rest != b"/>"
    {
        name.push(byte.to_ascii_lowercase());
        rest = after;
    }
    name.push(b'>');
    allowed
        .windows(name.len())
        .any(|candidate| candidate == name)
}
