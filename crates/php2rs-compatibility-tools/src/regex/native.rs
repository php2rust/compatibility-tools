//! The patterns that the translator refuses, run by PCRE2 itself through
//! the crate `pcre2` (feature `regex-pcre2`): recursion, the backtracking
//! verbs, `\C`, branch reset, callouts, `/J` and `/r`. PCRE2 is also the
//! library that PHP uses, so nothing is approximated here. What the crate
//! has no function for goes into the text of the pattern, as PCRE2's
//! documentation (pcre2pattern) describes it: the limits, `(*UCP)`, the
//! modifiers `/U`, `/n`, `/J` and `/r`, and the anchor of `/A`.
//!
//! Upstream: none

use std::borrow::Cow;
#[expect(
    clippy::disallowed_types,
    reason = "a compiled pattern is shared by the cache and every caller on every thread"
)]
use std::sync::Arc;
use std::sync::OnceLock;

use pcre2::bytes::{Regex, RegexBuilder};

use super::{
    DEFAULT_BACKTRACK_LIMIT, Groups, MatchError, Modifiers, PREG_BACKTRACK_LIMIT_ERROR,
    PREG_BAD_UTF8_ERROR, PREG_BAD_UTF8_OFFSET_ERROR, PREG_INTERNAL_ERROR,
    PREG_JIT_STACKLIMIT_ERROR, PREG_RECURSION_LIMIT_ERROR, PcreError, ini,
};

/// `pcre.recursion_limit`'s default.
const RECURSION_LIMIT: u32 = 100_000;
/// The most memory PHP gives the stack of a JIT-compiled pattern.
const JIT_STACK: usize = 192 * 1024;

/// A pattern as PCRE2 compiled it.
#[derive(Debug, Clone)]
pub(super) struct Native(
    #[expect(
        clippy::disallowed_types,
        reason = "one compiled pattern, shared by the cache and every caller on every thread"
    )]
    Arc<Inner>,
);

#[derive(Debug)]
struct Inner {
    source: Source,
    regex: Regex,
    /// The pattern for a match that is not empty and starts at the offset,
    /// built when first needed.
    not_empty: OnceLock<Result<Regex, MatchError>>,
    limit: u64,
    names: Vec<Option<Vec<u8>>>,
}

/// Where a match can start and what it can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Anywhere,
    /// `/A`: at the offset of the search.
    AtOffset,
    /// At the offset, and not empty.
    NotEmptyAtOffset,
}

/// The text of a pattern, and what PHP compiles it with.
#[derive(Debug)]
struct Source {
    /// The verbs at the start of the pattern, such as `(*ANYCRLF)`.
    verbs: String,
    body: String,
    modifiers: Modifiers,
    jit: bool,
}

impl Source {
    /// The start of the pattern that stands before the body.
    fn prefix(&self, limit: u64) -> String {
        let mut prefix = format!("(*LIMIT_MATCH={limit})(*LIMIT_DEPTH={RECURSION_LIMIT})");
        if self.modifiers.utf8 {
            prefix.push_str("(*UCP)");
        }
        prefix.push_str(&self.verbs);
        let flags = self.modifiers.flags;
        let options: String = [
            (self.modifiers.dup_names, 'J'),
            (flags.ungreedy, 'U'),
            (flags.no_capture, 'n'),
            (self.modifiers.restrict, 'r'),
        ]
        .into_iter()
        .filter_map(|(is_on, letter)| is_on.then_some(letter))
        .collect();
        if !options.is_empty() {
            prefix.push_str("(?");
            prefix.push_str(&options);
            prefix.push(')');
        }
        prefix
    }

    fn compile(&self, text: &str) -> Result<Regex, pcre2::Error> {
        let flags = self.modifiers.flags;
        RegexBuilder::new()
            .caseless(flags.i)
            .multi_line(flags.m)
            .dotall(flags.s)
            .extended(flags.x)
            .utf(self.modifiers.utf8)
            .jit_if_available(self.jit)
            .max_jit_stack_size(Some(JIT_STACK))
            .build(text)
    }

    fn build(&self, limit: u64, place: Place) -> Result<Regex, pcre2::Error> {
        let prefix = self.prefix(limit.min(u64::from(u32::MAX)));
        // `(*ACCEPT)` ends a match before what follows the body is reached.
        let accept = r"(?:(?(R)|(?!\G))(*ACCEPT))";
        let body = match place {
            Place::NotEmptyAtOffset => Cow::Owned(self.body.replace("(*ACCEPT)", accept)),
            _ => Cow::Borrowed(&self.body),
        };
        // In a recursion into the whole pattern, the conditions on the place
        // of the match do not count.
        let end = match place {
            Place::Anywhere => return self.compile(&format!("{prefix}{body}")),
            Place::AtOffset => "",
            Place::NotEmptyAtOffset => r"(?(R)|(?!\G))",
        };
        let anchored =
            |close: &str| self.compile(&format!(r"{prefix}(?(R)|\G)(?:{body}{close}){end}"));
        // The body can end in a quoted text or in a comment.
        anchored("")
            .or_else(|_| anchored(r"\E"))
            .or_else(|_| anchored("\n"))
    }
}

impl Native {
    #[expect(
        clippy::disallowed_types,
        reason = "one compiled pattern, shared by the cache and every caller on every thread"
    )]
    pub(super) fn new(
        body: &[u8],
        modifiers: Modifiers,
        jit: bool,
        limit: u64,
    ) -> Result<Self, PcreError> {
        let (verbs, rest) = body.split_at(verbs_length(body));
        if verbs.array_windows().any(|w| w == b"(*LIMIT_") {
            return Err(PcreError::Unsupported("the verbs for limits".into()));
        }
        // A pattern with an error has its message for the text of the caller.
        let rewritten = as_php(rest, modifiers)?;
        let mut source = Source {
            verbs: verbs_of_php(verbs, jit),
            body: text_of(rest)?,
            modifiers,
            jit,
        };
        let compile_error = |e: &pcre2::Error| {
            let added = source.prefix(limit).len() - source.verbs.len();
            compile_error(e, added, body)
        };
        let regex = source
            .build(limit, Place::Anywhere)
            .map_err(|e| compile_error(&e))?;
        let regex = if rewritten == rest {
            regex
        } else {
            source.body = text_of(&rewritten)?;
            source
                .build(limit, Place::Anywhere)
                .map_err(|e| PcreError::Unsupported(e.to_string()))?
        };
        let names = regex
            .capture_names()
            .iter()
            .map(|name| name.as_ref().map(|name| name.clone().into_bytes()))
            .collect();
        let regex = if modifiers.anchored {
            // PCRE2 moves the start of an anchored match here.
            if source.body.contains("(*SKIP") {
                return Err(PcreError::Unsupported(
                    "(*SKIP) with the modifier 'A'".into(),
                ));
            }
            source
                .build(limit, Place::AtOffset)
                .map_err(|e| PcreError::Unsupported(format!("the modifier 'A' here ({e})")))?
        } else {
            regex
        };
        Ok(Self(Arc::new(Inner {
            source,
            regex,
            not_empty: OnceLock::new(),
            limit,
            names,
        })))
    }

    pub(super) fn is_compiled_with(&self, jit: bool, limit: u64) -> bool {
        self.0.source.jit == jit && self.0.limit == limit
    }

    pub(super) fn is_utf8(&self) -> bool {
        self.0.source.modifiers.utf8
    }

    pub(super) fn group_names(&self) -> Vec<Option<&[u8]>> {
        self.0.names.iter().map(Option::as_deref).collect()
    }

    pub(super) fn text(&self) -> &str {
        self.0.regex.as_str()
    }

    /// One search. Under a lowered `pcre.backtrack_limit`, only a search that
    /// exhausts it has an answer: another version of PCRE2 than PHP's can
    /// need fewer steps for the same search.
    pub(super) fn search(
        &self,
        not_empty: bool,
        subject: &[u8],
        offset: usize,
    ) -> Result<Option<Groups>, MatchError> {
        if offset > subject.len() {
            return Ok(None);
        }
        let limit = ini::backtrack_limit();
        let place = if not_empty {
            Place::NotEmptyAtOffset
        } else if self.0.source.modifiers.anchored {
            Place::AtOffset
        } else {
            Place::Anywhere
        };
        let build = |limit| {
            self.0
                .source
                .build(limit, place)
                .map_err(|e| MatchError(e.to_string()))
        };
        let rebuilt;
        let regex = if limit.max(DEFAULT_BACKTRACK_LIMIT) != self.0.limit
            || limit < DEFAULT_BACKTRACK_LIMIT
        {
            rebuilt = build(limit)?;
            &rebuilt
        } else if not_empty {
            self.0
                .not_empty
                .get_or_init(|| build(limit))
                .as_ref()
                .map_err(Clone::clone)?
        } else {
            &self.0.regex
        };
        let is_lowered = limit < DEFAULT_BACKTRACK_LIMIT;
        let mut locations = regex.capture_locations();
        let found = regex
            .captures_read_at(&mut locations, subject, offset)
            .map_err(|e| MatchError::from_code(match_error_code(e.code())))?;
        if is_lowered {
            return Err(MatchError::unsupported_limit(limit));
        }
        if found.is_none() {
            return Ok(None);
        }
        Ok(Some(
            (0..self.0.names.len()).map(|n| locations.get(n)).collect(),
        ))
    }
}

/// `preg_last_error()` for an error of PCRE2 (the numbers are in its
/// documentation, pcre2api).
const fn match_error_code(code: i32) -> i64 {
    match code {
        -47 => PREG_BACKTRACK_LIMIT_ERROR,
        -53 => PREG_RECURSION_LIMIT_ERROR,
        -46 => PREG_JIT_STACKLIMIT_ERROR,
        -36 => PREG_BAD_UTF8_OFFSET_ERROR,
        -22..=-3 => PREG_BAD_UTF8_ERROR,
        _ => PREG_INTERNAL_ERROR,
    }
}

/// The message as `preg_match()` gives it. `added` is the length of what
/// stands before the text of the caller.
fn compile_error(error: &pcre2::Error, added: usize, body: &[u8]) -> PcreError {
    let text = error.to_string();
    let message = text
        .strip_prefix("PCRE2: error compiling pattern at offset ")
        .and_then(|rest| rest.split_once(": "))
        .map_or(text.as_str(), |(_, message)| message);
    // The words and the places that PHP's version of PCRE2 gives.
    let message = message.replace(r"digits missing after \x or in ", "digits missing in ");
    let mut left = error.offset().unwrap_or_default().saturating_sub(added);
    let is_text = str::from_utf8(body).is_ok();
    // A byte that is not UTF-8 text was written with four characters.
    let offset = body
        .iter()
        .take_while(|byte| {
            let length = if is_text || byte.is_ascii() { 1 } else { 4 };
            let fits = left >= length;
            left = left.saturating_sub(length);
            fits
        })
        .count();
    let before = &body[..offset];
    let last = |texts: [&[u8; 2]; 2]| before.array_windows().rposition(|w| texts.contains(&w));
    let offset = if message.starts_with("unknown POSIX class name") {
        last([b"[:", b"[:"]).map_or(offset, |at| {
            at + 2 + usize::from(body.get(at + 2) == Some(&b'^'))
        })
    } else if message.starts_with("POSIX collating") {
        last([b"[.", b"[="]).unwrap_or(offset)
    } else if message.starts_with("invalid range")
        && let Some(hyphen) = before.iter().rposition(|&c| c == b'-')
    {
        match before[hyphen + 1..] {
            [] => hyphen,
            [b'[', ..] => hyphen + 2,
            [b'\\', b'p' | b'P', ..] => hyphen + 3,
            _ => offset,
        }
    } else {
        offset
    };
    PcreError::Compile(format!("Compilation failed: {message} at offset {offset}"))
}

/// The length of the verbs that count only at the start of a pattern.
fn verbs_length(body: &[u8]) -> usize {
    const VERBS: [&str; 20] = [
        "UTF",
        "UCP",
        "CR",
        "LF",
        "CRLF",
        "ANYCRLF",
        "ANY",
        "NUL",
        "BSR_ANYCRLF",
        "BSR_UNICODE",
        "NOTEMPTY",
        "NOTEMPTY_ATSTART",
        "NO_AUTO_POSSESS",
        "NO_DOTSTAR_ANCHOR",
        "NO_JIT",
        "NO_START_OPT",
        "LIMIT_HEAP",
        "LIMIT_MATCH",
        "LIMIT_DEPTH",
        "LIMIT_RECURSION",
    ];
    let mut length = 0;
    while let Some(rest) = body[length..].strip_prefix(b"(*") {
        let Some(end) = rest.iter().position(|&c| c == b')') else {
            break;
        };
        let name = rest[..end].split(|&c| c == b'=').next().unwrap_or_default();
        if !VERBS.iter().any(|verb| verb.as_bytes() == name) {
            break;
        }
        length += end + 3;
    }
    length
}

/// The verbs as PHP uses them: it starts a JIT-compiled pattern directly,
/// and then `(*NOTEMPTY)` and `(*NOTEMPTY_ATSTART)` have no effect.
fn verbs_of_php(verbs: &[u8], jit: bool) -> String {
    let verbs = String::from_utf8_lossy(verbs).into_owned();
    if jit && !verbs.contains("(*NO_JIT)") {
        verbs
            .replace("(*NOTEMPTY)", "")
            .replace("(*NOTEMPTY_ATSTART)", "")
    } else {
        verbs
    }
}

/// The pattern as text: without `/u`, a byte that is not ASCII stands for
/// itself, and PCRE2 reads the text as bytes too.
fn text_of(body: &[u8]) -> Result<String, PcreError> {
    if let Ok(text) = str::from_utf8(body) {
        return Ok(text.to_owned());
    }
    if body.array_windows().any(|w| w == br"\Q") {
        return Err(PcreError::Unsupported(
            "\\Q in a pattern that is not UTF-8 text".into(),
        ));
    }
    Ok(body
        .iter()
        .map(|&byte| {
            if byte.is_ascii() {
                char::from(byte).to_string()
            } else {
                format!(r"\x{byte:02X}")
            }
        })
        .collect())
}

/// A piece of a pattern: a character, an escape, a comment, a quoted text or
/// a POSIX class.
struct Piece<'a> {
    text: &'a [u8],
    in_class: bool,
}

/// The pieces of a pattern, in order.
fn pieces(body: &[u8]) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut in_class = false;
    let mut at = 0;
    let to = |rest: &[u8], end: &[u8]| {
        rest.windows(end.len())
            .position(|w| w == end)
            .map_or(rest.len(), |found| found + end.len())
    };
    while let Some(&byte) = body.get(at) {
        let rest = &body[at..];
        let was_in_class = in_class;
        let length = match rest {
            [b'\\', b'Q', ..] => to(rest, br"\E"),
            [b'\\', b'p' | b'P', b'{', ..] => to(rest, b"}"),
            [b'\\', b'p' | b'P', _, ..] => 3,
            [b'\\', _, ..] => 2,
            [b'(', b'?', b'#', ..] if !in_class => to(rest, b")"),
            [b'[', b':', ..] if in_class => {
                let length = to(rest, b":]");
                let is_name = rest[2..length]
                    .iter()
                    .all(|c| c.is_ascii_alphabetic() || matches!(c, b'^' | b':' | b']'));
                if is_name { length } else { 1 }
            }
            [b'[', next @ ..] if !in_class => {
                in_class = true;
                // A `]` directly after the start is a character.
                let negated = usize::from(next.first() == Some(&b'^'));
                1 + negated + usize::from(next.get(negated) == Some(&b']'))
            }
            _ => {
                in_class &= byte != b']';
                1
            }
        };
        pieces.push(Piece {
            text: &rest[..length],
            in_class: was_in_class,
        });
        at += length;
    }
    pieces
}

/// Whether the options inside a pattern can turn on one of `letters`.
fn has_inline_option(body: &[u8], letters: &[u8]) -> bool {
    body.array_windows()
        .enumerate()
        .filter(|(_, start)| *start == b"(?")
        .any(|(at, _)| {
            body[at + 2..]
                .iter()
                .take_while(|c| c.is_ascii_alphabetic() || matches!(c, b'^' | b'-'))
                .any(|c| letters.contains(c))
        })
}

/// The pattern with what the crate cannot set, and with what the PCRE2 of
/// PHP 8.4 does in another way than later versions:
///
/// - `/D`: a `$` matches only at the end, as `\z` does.
/// - `\p{Lu}`, `\p{Ll}` and `\p{Lt}`, and the POSIX classes for them under
///   `/u`, keep their case with `/i`.
/// - `\C` is an error with `/u`.
fn as_php(body: &[u8], modifiers: Modifiers) -> Result<Vec<u8>, PcreError> {
    let end_only = modifiers.dollar_endonly && !modifiers.flags.m;
    let caseless = modifiers.flags.i || has_inline_option(body, b"i");
    let mut out = Vec::with_capacity(body.len());
    for Piece { text, in_class } in pieces(body) {
        let has_case = match text {
            [b'\\', b'p' | b'P', name @ ..] => {
                let name: Vec<u8> = name
                    .iter()
                    .filter(|c| c.is_ascii_alphabetic())
                    .map(u8::to_ascii_lowercase)
                    .collect();
                matches!(&name[..], b"lu" | b"ll" | b"lt")
            }
            [b'[', b':', ..] if modifiers.utf8 => {
                text.ends_with(b"upper:]") || text.ends_with(b"lower:]")
            }
            _ => false,
        };
        match text {
            b"$" if end_only && !in_class => {
                if has_inline_option(body, b"mx") {
                    return Err(PcreError::Unsupported(
                        "the options (?m) and (?x) with the modifier 'D' here".into(),
                    ));
                }
                out.extend_from_slice(br"\z");
            }
            br"\C" if modifiers.utf8 => {
                return Err(PcreError::Compile(format!(
                    "Compilation failed: using \\C is incompatible with the 'u' modifier at offset {}",
                    out.len() + 2
                )));
            }
            _ if has_case && caseless => {
                if in_class {
                    return Err(PcreError::Unsupported(
                        "letters of one case in a class with the modifier 'i' here".into(),
                    ));
                }
                out.extend_from_slice(b"(?-i:");
                out.extend_from_slice(text);
                out.push(b')');
            }
            _ => out.extend_from_slice(text),
        }
    }
    Ok(out)
}
