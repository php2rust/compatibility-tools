//! PHP's `preg_*` patterns (delimiter, PCRE2 body, modifiers), translated
//! into `fancy-regex` syntax for symfony/finder and symfony/string (PLAN.md
//! decision 5 and the Finder stack row). Written from PHP's and PCRE2's
//! documentation and checked against PHP 8.4.27 (tests/data/pcre.json);
//! no PHP or PCRE source is used.
//!
//! The translation keeps PCRE's meaning where the two dialects differ:
//! without `/u` the subject and the pattern are bytes and classes are
//! ASCII (`BytesMode::Ascii`); `$` matches at the end or before a final
//! newline (`/D` and `/m` as in PCRE); `^` under `/m` does not match
//! after a final newline; `/x`, `/U` and `/n` are applied here; a `{`
//! that does not start a quantifier is a literal; `(*LF)`, `(*CR)` and
//! `(*ANYCRLF)` at the start of a pattern choose what `^`, `$`, `.`, `\N`
//! and `\Z` take for a newline.
//! Under `/u` a POSIX class and a property have Unicode's characters, a
//! script has its `Script_Extensions`, and `/i` changes none of them (as in
//! PCRE2 10.44). What is not translated
//! (recursion, other verbs, `\C`, branch reset, callouts, most conditions
//! that are not a group, references under `/J`, `/r` with `/i`) goes to
//! PCRE2 itself with the feature `regex-pcre2`, and is refused with
//! [`PcreError::Unsupported`] without it.
//!
//! Upstream: none

#[expect(
    clippy::disallowed_types,
    reason = "a compiled pattern is shared by the cache and every caller on every thread"
)]
use std::sync::Arc;
use std::sync::{LazyLock, OnceLock};
use std::{error, str};
mod cache;
mod ini;
#[cfg(feature = "regex-pcre2")]
mod native;
mod nesting;

use std::fmt;
use std::fmt::Write as _;

use fancy_regex::{BytesMode, Input, RegexBuilder, RegexInput};
pub use ini::{
    DEFAULT_BACKTRACK_LIMIT, PREG_BACKTRACK_LIMIT_ERROR, PREG_BAD_UTF8_ERROR,
    PREG_BAD_UTF8_OFFSET_ERROR, PREG_INTERNAL_ERROR, PREG_JIT_STACKLIMIT_ERROR, PREG_NO_ERROR,
    PREG_RECURSION_LIMIT_ERROR, backtrack_limit, ini_get, ini_set, jit, preg_last_error,
    preg_last_error_msg,
};

/// Why a pattern cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PcreError {
    /// PHP rejects it too: `preg_match()` warns and returns `false`.
    Compile(String),
    /// PHP accepts it but this port does not translate it.
    Unsupported(String),
}

impl fmt::Display for PcreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compile(m) => write!(f, "preg compilation failed: {m}"),
            Self::Unsupported(m) => write!(f, "PCRE feature not supported by this port: {m}"),
        }
    }
}

impl error::Error for PcreError {}

/// `preg_match()` returned `false` while matching: a subject that is not
/// UTF-8 under `/u`, or the backtracking limit; the message is
/// `preg_last_error_msg()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchError(pub String);

impl fmt::Display for MatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl error::Error for MatchError {}

impl MatchError {
    fn from_code(code: i64) -> Self {
        Self(ini::error_msg(code).to_owned())
    }

    fn unsupported_limit(limit: u64) -> Self {
        Self(format!(
            "pcre.backtrack_limit={limit} is not supported by this port for this search"
        ))
    }

    /// `preg_last_error()` after this failure.
    pub fn code(&self) -> i64 {
        (0..=ini::PREG_JIT_STACKLIMIT_ERROR)
            .find(|&code| ini::error_msg(code) == self.0)
            .unwrap_or(PREG_INTERNAL_ERROR)
    }
}

/// Whether a match can start between a CR and an LF. It always can where the
/// search starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BetweenCrlf {
    Tried,
    Skipped,
}

/// A compiled `preg_*` pattern.
///
/// A clone shares the compiled pattern. [`Pcre::new`] keeps the patterns it
/// compiled, as PHP keeps the compiled form of the patterns of a process, so
/// a pattern that a function compiles on each call is compiled once.
#[derive(Debug, Clone)]
pub struct Pcre(Engine);

/// What runs a pattern.
#[derive(Debug, Clone)]
enum Engine {
    Translated(Translated),
    /// PCRE2, for a pattern that is not translated.
    #[cfg(feature = "regex-pcre2")]
    Native(native::Native),
}

/// A pattern that was translated for `fancy-regex`.
#[derive(Debug, Clone)]
struct Translated(
    #[expect(
        clippy::disallowed_types,
        reason = "one compiled pattern, shared by the cache and every caller on every thread"
    )]
    Arc<Compiled>,
);

/// What [`Pcre::new`] compiles a pattern to.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "two independent facts: the pattern's /u modifier, and the pcre.jit setting it was compiled under"
)]
struct Compiled {
    regex: fancy_regex::Regex,
    /// The pattern anchored at the search offset and refusing an empty
    /// match (PCRE's `NOTEMPTY_ATSTART | ANCHORED`), built when first
    /// needed.
    /// `None` for a pattern that only matches the empty string.
    not_empty: OnceLock<Result<Option<fancy_regex::Regex>, String>>,
    /// The pattern for a search that tries one start position at a time,
    /// built when a search first hits the limit. `\G` can be told not to
    /// match there, which makes `^` and `$` slower.
    one_start: OnceLock<Result<fancy_regex::Regex, String>>,
    utf8: bool,
    /// The backtracking limit `regex` was built with.
    limit: u64,
    /// The highest `pcre.backtrack_limit` every match is known to exhaust
    /// in PHP: 1 without the JIT; with it 0, if every match repeats an item
    /// (a `*`, `+` or `?` outside any group, and no alternative to it).
    /// `pcre.jit` counts when the pattern is compiled, not when it runs.
    exhausts: Option<u64>,
    /// `pcre.jit` when the pattern was compiled.
    jit: bool,
    between_crlf: BetweenCrlf,
    translated: String,
    /// The named groups: their number and name, in pattern order.
    names: Vec<(usize, Vec<u8>)>,
}

/// Byte ranges of the groups of a match (index 0 is the whole match).
pub type Groups = Vec<Option<(usize, usize)>>;

/// A subject that was checked for its pattern.
#[derive(Clone, Copy)]
enum Subject<'s> {
    /// UTF-8, for a pattern with `/u`.
    Text(&'s str),
    Bytes(&'s [u8]),
}

impl<'s> Subject<'s> {
    const fn bytes(self) -> &'s [u8] {
        match self {
            Self::Text(text) => text.as_bytes(),
            Self::Bytes(bytes) => bytes,
        }
    }

    /// The groups of the first match of a search that starts at `offset`,
    /// or of the match at `only_at`.
    fn search(
        self,
        regex: &fancy_regex::Regex,
        offset: usize,
        only_at: Option<usize>,
    ) -> Result<Option<Groups>, fancy_regex::Error> {
        fn run<'t, S: Input + ?Sized>(
            regex: &fancy_regex::Regex,
            haystack: &'t S,
            offset: usize,
            only_at: Option<usize>,
            range: impl Fn(S::Match<'t>) -> (usize, usize),
        ) -> Result<Option<Groups>, fancy_regex::Error> {
            let start = only_at.unwrap_or(offset);
            let input = RegexInput::new(haystack)
                .from_pos(start)
                .anchored(only_at.is_some())
                .continue_from_previous_match_end(start == offset);
            Ok(regex
                .captures_input(input)?
                .map(|caps| (0..caps.len()).map(|i| caps.get(i).map(&range)).collect()))
        }

        match self {
            Self::Text(text) => run(regex, text, offset, only_at, |m| (m.start(), m.end())),
            Self::Bytes(bytes) => run(regex, bytes, offset, only_at, |m| (m.start(), m.end())),
        }
    }

    /// The offsets from `offset` on where a match can start: each
    /// character's, and the end of the subject.
    fn start_positions(self, offset: usize) -> impl Iterator<Item = usize> {
        let bytes = self.bytes();
        (offset..=bytes.len()).filter(move |&position| match self {
            Self::Text(text) => text.is_char_boundary(position),
            Self::Bytes(_) => true,
        })
    }
}

const fn is_limit_error(e: &fancy_regex::Error) -> bool {
    matches!(
        e,
        fancy_regex::Error::RuntimeError(fancy_regex::RuntimeError::BacktrackLimitExceeded)
    )
}

impl Pcre {
    /// Compiles a delimited pattern, e.g. `/\.php$/i`.
    ///
    /// A pattern compiled before, under the same `pcre.jit` and
    /// `pcre.backtrack_limit`, is not compiled again.
    pub fn new(pattern: &[u8]) -> Result<Self, PcreError> {
        let jit = ini::jit();
        let limit = ini::backtrack_limit().max(DEFAULT_BACKTRACK_LIMIT);
        if let Some(compiled) = cache::get(pattern, jit, limit) {
            return Ok(compiled);
        }
        let compiled = Self::compile(pattern, jit, limit)?;
        cache::insert(pattern, &compiled);
        Ok(compiled)
    }

    /// Whether the pattern was compiled under these settings.
    fn is_compiled_with(&self, jit: bool, limit: u64) -> bool {
        match &self.0 {
            Engine::Translated(translated) => {
                translated.0.jit == jit && translated.0.limit == limit
            }
            #[cfg(feature = "regex-pcre2")]
            Engine::Native(native) => native.is_compiled_with(jit, limit),
        }
    }

    #[cfg(not(feature = "regex-pcre2"))]
    fn compile(pattern: &[u8], jit: bool, limit: u64) -> Result<Self, PcreError> {
        let (body, modifiers) = Modifiers::split(pattern)?;
        Translated::new(body, modifiers, jit, limit).map(|t| Self(Engine::Translated(t)))
    }

    /// PCRE2 gets the patterns that are not translated, and those with an
    /// error: it knows PHP's message.
    #[cfg(feature = "regex-pcre2")]
    fn compile(pattern: &[u8], jit: bool, limit: u64) -> Result<Self, PcreError> {
        let (body, modifiers) = Modifiers::split(pattern)?;
        let engine = match Translated::new(body, modifiers, jit, limit) {
            Ok(translated) => Engine::Translated(translated),
            Err(_) => Engine::Native(native::Native::new(body, modifiers, jit, limit)?),
        };
        Ok(Self(engine))
    }

    /// The number of groups, the whole match included.
    pub fn group_count(&self) -> usize {
        self.group_names().len()
    }

    /// Each group's name, indexed by group number (index 0, the whole
    /// match, has none): `preg_match()` reports a named group under its
    /// name and then under its number. With `/J`, groups can share a
    /// name; the one that matched gives its value.
    pub fn group_names(&self) -> Vec<Option<&[u8]>> {
        match &self.0 {
            Engine::Translated(translated) => {
                let mut names = vec![None; translated.0.regex.captures_len()];
                for (number, name) in &translated.0.names {
                    if let Some(slot) = names.get_mut(*number) {
                        *slot = Some(name.as_slice());
                    }
                }
                names
            }
            #[cfg(feature = "regex-pcre2")]
            Engine::Native(native) => native.group_names(),
        }
    }

    /// The `fancy-regex` pattern this was translated to, or the pattern
    /// that PCRE2 runs.
    pub fn translated(&self) -> &str {
        match &self.0 {
            Engine::Translated(translated) => &translated.0.translated,
            #[cfg(feature = "regex-pcre2")]
            Engine::Native(native) => native.text(),
        }
    }

    fn is_utf8(&self) -> bool {
        match &self.0 {
            Engine::Translated(translated) => translated.0.utf8,
            #[cfg(feature = "regex-pcre2")]
            Engine::Native(native) => native.is_utf8(),
        }
    }

    /// One search, which sets `preg_last_error()`. `not_empty` is the search
    /// of [`Self::captures_not_empty_at`].
    fn next_captures(
        &self,
        not_empty: bool,
        subject: Subject<'_>,
        offset: usize,
    ) -> Result<Option<Groups>, MatchError> {
        let result = match &self.0 {
            Engine::Translated(translated) => translated.search(not_empty, subject, offset),
            #[cfg(feature = "regex-pcre2")]
            Engine::Native(native) => native.search(not_empty, subject.bytes(), offset),
        };
        ini::set_last_error(
            result
                .as_ref()
                .map_or_else(MatchError::code, |_| PREG_NO_ERROR),
        );
        result
    }

    /// `preg_match($pattern, $subject)`: `Ok(true)` for 1, `Ok(false)` for
    /// 0, `Err` for `false`.
    pub fn is_match(&self, subject: &[u8]) -> Result<bool, MatchError> {
        Ok(self.captures_from(subject, 0)?.is_some())
    }

    /// The groups of the first match at or after `offset`.
    pub fn captures_from(
        &self,
        subject: &[u8],
        offset: usize,
    ) -> Result<Option<Groups>, MatchError> {
        self.next_captures(false, self.subject(subject)?, offset)
    }

    /// The groups of a non-empty match that starts its search at `offset`
    /// (PCRE's `NOTEMPTY_ATSTART | ANCHORED`, which `preg_match_all()` and
    /// `preg_replace()` use after an empty match). With `\K` the reported
    /// start may lie before `offset`.
    pub fn captures_not_empty_at(
        &self,
        subject: &[u8],
        offset: usize,
    ) -> Result<Option<Groups>, MatchError> {
        self.next_captures(true, self.subject(subject)?, offset)
    }

    /// Every match, as `preg_match_all()` and `preg_replace()` find them:
    /// after an empty match the search tries again at the same offset for
    /// a non-empty match, and only then moves on one character.
    pub fn captures_all(&self, subject: &[u8]) -> Result<Vec<Groups>, MatchError> {
        // Checked once: a check for each match makes a long subject slow.
        let subject = self.subject(subject)?;
        let bytes = subject.bytes();
        let mut found = Vec::new();
        let mut pos = 0;
        let mut not_empty = false;
        while pos <= bytes.len() {
            let groups = if not_empty {
                self.next_captures(true, subject, pos)?
            } else {
                self.next_captures(false, subject, pos)?
            };
            let Some((start, end)) = groups.as_ref().and_then(|g| g.first().copied().flatten())
            else {
                if !not_empty {
                    break;
                }
                // Nothing but the empty match here: move on one character
                not_empty = false;
                pos += if self.is_utf8() {
                    bytes[pos..]
                        .iter()
                        .skip(1)
                        .position(|b| b & 0xc0 != 0x80)
                        .map_or(bytes.len() - pos, |n| n + 1)
                        .max(1)
                } else {
                    1
                };
                continue;
            };
            not_empty = end == start;
            pos = end;
            found.extend(groups);
        }
        Ok(found)
    }

    /// The subject as a search takes it: under `/u` it must be UTF-8.
    fn subject<'s>(&self, subject: &'s [u8]) -> Result<Subject<'s>, MatchError> {
        if !self.is_utf8() {
            return Ok(Subject::Bytes(subject));
        }
        str::from_utf8(subject).map(Subject::Text).map_err(|_| {
            ini::set_last_error(PREG_BAD_UTF8_ERROR);
            MatchError::from_code(PREG_BAD_UTF8_ERROR)
        })
    }

    /// `preg_replace_callback($pattern, $callback, $subject)`.
    pub fn replace_callback(
        &self,
        subject: &[u8],
        mut callback: impl FnMut(&[Option<&[u8]>]) -> Vec<u8>,
    ) -> Result<Vec<u8>, MatchError> {
        let mut out = Vec::with_capacity(subject.len());
        let mut last = 0;
        for groups in self.captures_all(subject)? {
            let Some((start, end)) = groups[0] else {
                continue;
            };
            let texts: Vec<Option<&[u8]>> = groups
                .iter()
                .map(|g| g.map(|(s, e)| &subject[s..e]))
                .collect();
            // With `\K` a match may start before the previous one ended
            out.extend_from_slice(subject.get(last..start).unwrap_or_default());
            out.extend(callback(&texts));
            last = end;
        }
        out.extend_from_slice(&subject[last.min(subject.len())..]);
        Ok(out)
    }

    /// `preg_replace($pattern, $replacement, $subject)`; [`expand`] says
    /// what the replacement can have.
    pub fn replace(&self, subject: &[u8], replacement: &[u8]) -> Result<Vec<u8>, MatchError> {
        self.replace_callback(subject, |groups| expand(replacement, groups))
    }

    /// `preg_replace($pattern, $replacement, $subject, $limit, $count)`: the
    /// text and the number of replacements. A limit of `None` is PHP's `-1`.
    pub fn replace_limited(
        &self,
        subject: &[u8],
        replacement: &[u8],
        limit: Option<usize>,
    ) -> Result<(Vec<u8>, usize), MatchError> {
        let mut count = 0;
        let text = self.replace_callback(subject, |groups| {
            if limit.is_some_and(|limit| count >= limit) {
                return groups[0].unwrap_or_default().to_vec();
            }
            count += 1;
            expand(replacement, groups)
        })?;
        Ok((text, count))
    }
}

/// The replacement of `preg_replace()` for a match: `$1`, `\1` and `${1}`
/// with one or two digits are the text of a group. A backslash before a
/// backslash or a `$` is not written, and that character has no meaning then.
pub fn expand(replacement: &[u8], groups: &[Option<&[u8]>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(replacement.len());
    let mut rest = replacement;
    let mut after_backslash = false;
    while let Some((&first, following)) = rest.split_first() {
        if matches!(first, b'\\' | b'$') {
            if after_backslash {
                out.pop();
                out.push(first);
                rest = following;
                after_backslash = false;
                continue;
            }
            if let Some((group, length)) = reference(rest) {
                out.extend_from_slice(groups.get(group).copied().flatten().unwrap_or_default());
                rest = &rest[length..];
                continue;
            }
        }
        out.push(first);
        after_backslash = first == b'\\';
        rest = following;
    }
    out
}

/// `preg_get_backref()`: the number of the group and the length of the
/// reference at the start of a text that starts with `$` or `\`.
fn reference(text: &[u8]) -> Option<(usize, usize)> {
    let in_braces = text.starts_with(b"${");
    let start = if in_braces { 2 } else { 1 };
    let digits = text[start..].iter().take(2);
    let digits: Vec<u8> = digits.copied().take_while(u8::is_ascii_digit).collect();
    let number = str::from_utf8(&digits).ok()?.parse().ok()?;
    let end = start + digits.len();
    if !in_braces {
        return Some((number, end));
    }
    (text.get(end) == Some(&b'}')).then_some((number, end + 1))
}

impl Translated {
    #[expect(
        clippy::disallowed_types,
        reason = "one compiled pattern, shared by the cache and every caller on every thread"
    )]
    fn new(body: &[u8], modifiers: Modifiers, jit: bool, limit: u64) -> Result<Self, PcreError> {
        let Modifiers {
            flags,
            anchored,
            dollar_endonly,
            utf8,
            dup_names,
            restrict,
        } = modifiers;
        if restrict && flags.i {
            return unsupported("the modifiers 'i', 'u' and 'r' together");
        }
        // fancy-regex parses at most 64 nested groups, PCRE 250
        let flattened = if flags.x { None } else { nesting::reduce(body) };
        let body = flattened.as_deref().unwrap_or(body);
        let (newline, body) = Newline::split(body);
        let translate = |guard_groups: bool| -> Result<Translator<'_>, PcreError> {
            let mut t = Translator {
                p: body,
                pos: 0,
                utf8,
                dollar_endonly,
                newline,
                has_newline: false,
                out: String::new(),
                flags,
                stack: Vec::new(),
                guard_groups,
                prev: Prev::None,
                starts: Vec::new(),
                last_capture: None,
                captures: 0,
                names: Vec::new(),
                dup_names,
                restrict,
                top_level_repeat: false,
                top_level_alternation: false,
            };
            let start = t.flag_prefix();
            t.out.push_str(&start);
            // `/A` is PCRE's ANCHORED: the match starts where the search does
            // (the offset, or the end of the previous match), as `\G` does.
            if anchored {
                t.out.push_str(r"\G(?:");
            }
            t.translate()?;
            if anchored {
                t.out.push(')');
            }
            Ok(t)
        };
        let mut t = translate(false)?;
        let regex = match build(&t.out, utf8, limit) {
            Err(e) if e.contains(NOT_REPEATABLE) => {
                t = translate(true)?;
                build(&t.out, utf8, limit)
            }
            regex => regex,
        }
        .map_err(PcreError::Compile)?;
        let exhausts = if jit {
            (t.top_level_repeat && !t.top_level_alternation).then_some(0)
        } else {
            Some(1)
        };
        let between_crlf = if newline == Newline::AnyCrlf && !anchored && !t.has_newline {
            BetweenCrlf::Skipped
        } else {
            BetweenCrlf::Tried
        };
        let names = t.names;
        let translated = t.out;
        Ok(Self(Arc::new(Compiled {
            regex,
            not_empty: OnceLock::new(),
            one_start: OnceLock::new(),
            utf8,
            limit,
            exhausts,
            jit,
            between_crlf,
            translated,
            names,
        })))
    }

    /// The pattern as [`Pcre::captures_not_empty_at`] runs it, with a
    /// backtracking limit; `None` when it only matches the empty string.
    fn build_not_empty(&self, limit: u64) -> Result<Option<fancy_regex::Regex>, String> {
        let anchored = format!(r"\G(?:{})", self.0.translated);
        let mut builder = builder(&anchored, self.0.utf8, limit);
        builder.find_not_empty(true);
        match builder.build() {
            Ok(regex) => Ok(Some(regex)),
            Err(fancy_regex::Error::CompileError(e))
                if matches!(*e, fancy_regex::CompileError::PatternCanNeverMatch) =>
            {
                Ok(None)
            }
            Err(e) => Err(e.to_string()),
        }
    }

    /// The pattern as [`Self::search_each_start`] runs it.
    fn build_one_start(&self, limit: u64) -> Result<fancy_regex::Regex, String> {
        let mut builder = builder(&self.0.translated, self.0.utf8, limit);
        builder.allow_input_assertion_overrides(true);
        builder.build().map_err(|e| e.to_string())
    }

    /// One search. `not_empty` is the search of
    /// [`Pcre::captures_not_empty_at`].
    fn search(
        &self,
        not_empty: bool,
        subject: Subject<'_>,
        offset: usize,
    ) -> Result<Option<Groups>, MatchError> {
        let regex = if not_empty {
            self.0
                .not_empty
                .get_or_init(|| self.build_not_empty(self.0.limit))
                .as_ref()
                .map_err(|e| MatchError(e.clone()))?
                .as_ref()
        } else {
            Some(&self.0.regex)
        };
        regex.map_or(Ok(None), |regex| {
            let mut from = offset;
            loop {
                let result = self.run(regex, not_empty, subject, from);
                match &result {
                    Ok(Some(groups))
                        if self.0.between_crlf == BetweenCrlf::Skipped && !not_empty =>
                    {
                        let start = groups.first().copied().flatten();
                        let Some((start, _)) = start.filter(|&(start, _)| {
                            start > offset && subject.bytes()[start - 1..].starts_with(b"\r\n")
                        }) else {
                            break result;
                        };
                        from = start + 1;
                    }
                    _ => break result,
                }
            }
        })
    }

    fn run(
        &self,
        regex: &fancy_regex::Regex,
        not_empty: bool,
        subject: Subject<'_>,
        offset: usize,
    ) -> Result<Option<Groups>, MatchError> {
        // A lowered limit still searches with the default one, to learn
        // whether PCRE has a match to reach
        let lowered = ini::backtrack_limit();
        let limit = lowered.max(DEFAULT_BACKTRACK_LIMIT);
        let rebuilt;
        let regex = if limit == self.0.limit {
            regex
        } else {
            let built = if not_empty {
                self.build_not_empty(limit)
            } else {
                build(&self.0.translated, self.0.utf8, limit).map(Some)
            };
            match built.map_err(MatchError)? {
                Some(regex) => {
                    rebuilt = regex;
                    &rebuilt
                }
                None => return Ok(None),
            }
        };
        let mut result = subject.search(regex, offset, None);
        if !not_empty && matches!(&result, Err(e) if is_limit_error(e)) {
            result = self.search_each_start(subject, offset, limit)?;
        }
        let groups = result.map_err(|e| {
            if is_limit_error(&e) {
                MatchError::from_code(PREG_BACKTRACK_LIMIT_ERROR)
            } else {
                MatchError(e.to_string())
            }
        })?;
        if lowered < DEFAULT_BACKTRACK_LIMIT {
            return Err(self.lowered_limit_error(lowered, groups.is_some()));
        }
        Ok(groups)
    }

    /// The first match at or after `offset`, with the limit for each start
    /// position on its own. PCRE counts like this, and fancy-regex counts
    /// the steps of the whole search, so this is for a search that hit the
    /// limit: a long subject alone does not exhaust it in PHP.
    fn search_each_start(
        &self,
        subject: Subject<'_>,
        offset: usize,
        limit: u64,
    ) -> Result<Result<Option<Groups>, fancy_regex::Error>, MatchError> {
        let rebuilt;
        let regex = if limit == self.0.limit {
            self.0.one_start.get_or_init(|| self.build_one_start(limit))
        } else {
            rebuilt = self.build_one_start(limit);
            &rebuilt
        };
        let regex = regex.as_ref().map_err(|e| MatchError(e.clone()))?;
        Ok(subject
            .start_positions(offset)
            .map(|start| subject.search(regex, offset, Some(start)))
            .find(|result| !matches!(result, Ok(None)))
            .unwrap_or(Ok(None)))
    }

    /// The failure of a search under a limit below the default one. Where
    /// PHP is known to exhaust the limit, that error; PCRE's count for any
    /// other search is its own, so the search is refused.
    fn lowered_limit_error(&self, limit: u64, matches: bool) -> MatchError {
        if matches && self.0.exhausts.is_some_and(|known| limit <= known) {
            MatchError::from_code(PREG_BACKTRACK_LIMIT_ERROR)
        } else {
            MatchError::unsupported_limit(limit)
        }
    }
}

const fn bytes_mode(utf8: bool) -> BytesMode {
    if utf8 {
        BytesMode::Unicode
    } else {
        BytesMode::Ascii
    }
}

/// The builder of a translated pattern with a backtracking limit.
fn builder(translated: &str, utf8: bool, limit: u64) -> RegexBuilder {
    let mut builder = RegexBuilder::new(translated);
    builder.bytes_mode(bytes_mode(utf8));
    builder.backtrack_limit(usize::try_from(limit).unwrap_or(usize::MAX));
    builder
}

/// fancy-regex's message for a quantifier after a group that it does not
/// repeat.
const NOT_REPEATABLE: &str = "Target of repeat operator is invalid";

/// A translated pattern with a backtracking limit.
fn build(translated: &str, utf8: bool, limit: u64) -> Result<fancy_regex::Regex, String> {
    builder(translated, utf8, limit)
        .build()
        .map_err(|e| e.to_string())
}

/// `preg_quote($str, $delimiter)`.
pub fn preg_quote(s: &[u8], delimiter: Option<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        match c {
            0 => out.extend_from_slice(b"\\000"),
            b'.' | b'\\' | b'+' | b'*' | b'?' | b'[' | b'^' | b']' | b'$' | b'(' | b')' | b'{'
            | b'}' | b'=' | b'!' | b'<' | b'>' | b'|' | b':' | b'-' | b'#' => {
                out.push(b'\\');
                out.push(c);
            }
            _ if Some(c) == delimiter => {
                out.push(b'\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// What the letters after a pattern stand for.
#[derive(Debug, Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one field per PCRE modifier letter"
)]
struct Modifiers {
    flags: Flags,
    anchored: bool,
    dollar_endonly: bool,
    utf8: bool,
    dup_names: bool,
    /// `/r` with `/u`: it keeps an ASCII character from matching a
    /// non-ASCII one without regard to case, which only `/u` lets it do.
    restrict: bool,
}

impl Modifiers {
    /// The pattern between the delimiters, and its modifiers.
    fn split(pattern: &[u8]) -> Result<(&[u8], Self), PcreError> {
        let (body, letters) = split_delimiters(pattern)?;
        let mut modifiers = Self::default();
        let flags = &mut modifiers.flags;
        for &m in letters {
            match m {
                b'i' => flags.i = true,
                b'm' => flags.m = true,
                b's' => flags.s = true,
                b'x' => flags.x = true,
                b'U' => flags.ungreedy = true,
                b'n' => flags.no_capture = true,
                b'A' => modifiers.anchored = true,
                b'D' => modifiers.dollar_endonly = true,
                b'u' => modifiers.utf8 = true,
                b'S' | b'X' | b' ' | b'\n' | b'\r' => {}
                b'e' => {
                    return Err(PcreError::Compile(
                        "The /e modifier is no longer supported".into(),
                    ));
                }
                b'J' => modifiers.dup_names = true,
                b'r' => modifiers.restrict = true,
                0 => {
                    return Err(PcreError::Compile(
                        "NUL byte is not a valid modifier".into(),
                    ));
                }
                _ => {
                    return Err(PcreError::Compile(format!(
                        "Unknown modifier '{}'",
                        m as char
                    )));
                }
            }
        }
        modifiers.restrict &= modifiers.utf8;
        if modifiers.utf8
            && let Err(e) = str::from_utf8(body)
        {
            let offset = e.valid_up_to();
            return Err(PcreError::Compile(format!(
                "Compilation failed: UTF-8 error: {} at offset {offset}",
                utf8_error(&body[offset..])
            )));
        }
        Ok((body, modifiers))
    }
}

const fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// PCRE2's message for bytes that do not start with a UTF-8 character. PCRE2
/// reads up to six bytes for a character, as the first UTF-8 had them.
fn utf8_error(bytes: &[u8]) -> String {
    let Some((&first, rest)) = bytes.split_first() else {
        return String::new();
    };
    let more = match first {
        ..0xc0 => return "isolated byte with 0x80 bit set".to_owned(),
        0xc0..0xe0 => 1,
        0xe0..0xf0 => 2,
        0xf0..0xf8 => 3,
        0xf8..0xfc => 4,
        0xfc..0xfe => 5,
        0xfe.. => return "illegal byte (0xfe or 0xff)".to_owned(),
    };
    if rest.len() < more {
        let missing = more - rest.len();
        let s = if missing == 1 { "" } else { "s" };
        return format!("{missing} byte{s} missing at end");
    }
    if let Some(at) = rest[..more].iter().position(|byte| byte & 0xc0 != 0x80) {
        return format!("byte {} top bits not 0x80", at + 2);
    }
    let second = rest[0];
    let is_overlong = match first {
        0xc0 | 0xc1 => true,
        0xe0 => second < 0xa0,
        0xf0 => second < 0x90,
        0xf8 => second < 0x88,
        0xfc => second < 0x84,
        _ => false,
    };
    match (more, first) {
        _ if is_overlong => format!("overlong {}-byte sequence", more + 1),
        (4 | 5, _) => format!("{}-byte character is not allowed (RFC 3629)", more + 1),
        (2, _) => "code points 0xd800-0xdfff are not defined".to_owned(),
        _ => "code points greater than 0x10ffff are not defined".to_owned(),
    }
}

/// The pattern between the delimiters, and the modifiers after them.
fn split_delimiters(pattern: &[u8]) -> Result<(&[u8], &[u8]), PcreError> {
    let start = pattern.iter().take_while(|&&c| is_space(c)).count();
    let p = &pattern[start..];
    let Some(&delimiter) = p.first() else {
        return Err(PcreError::Compile("Empty regular expression".into()));
    };
    if delimiter.is_ascii_alphanumeric() || delimiter == b'\\' || delimiter == 0 {
        return Err(PcreError::Compile(
            "Delimiter must not be alphanumeric, backslash, or NUL byte".into(),
        ));
    }
    let closing = match delimiter {
        b'(' => Some(b')'),
        b'[' => Some(b']'),
        b'{' => Some(b'}'),
        b'<' => Some(b'>'),
        _ => None,
    };
    let mut i = 1;
    match closing {
        None => {
            while i < p.len() && p[i] != delimiter {
                if p[i] == b'\\' && i + 1 < p.len() {
                    i += 1;
                }
                i += 1;
            }
            if i >= p.len() {
                return Err(PcreError::Compile(format!(
                    "No ending delimiter '{}' found",
                    delimiter as char
                )));
            }
        }
        Some(end) => {
            let mut depth = 1;
            while i < p.len() {
                if p[i] == b'\\' && i + 1 < p.len() {
                    i += 2;
                    continue;
                }
                if p[i] == end {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                } else if p[i] == delimiter {
                    depth += 1;
                }
                i += 1;
            }
            if i >= p.len() {
                return Err(PcreError::Compile(format!(
                    "No ending matching delimiter '{}' found",
                    end as char
                )));
            }
        }
    }
    Ok((&p[1..i], &p[i + 1..]))
}

/// The capturing groups of a pattern body (plain and named), for telling
/// a back reference from an octal escape.
fn count_groups(p: &[u8]) -> usize {
    let mut n = 0;
    let mut i = 0;
    let mut in_class = false;
    while i < p.len() {
        match p[i] {
            b'\\' => i += 1,
            b'[' if !in_class => {
                in_class = true;
                if p.get(i + 1) == Some(&b'^') {
                    i += 1;
                }
                if p.get(i + 1) == Some(&b']') {
                    i += 1;
                }
            }
            b']' if in_class => in_class = false,
            b'(' if p[i..].starts_with(b"(?(") && !in_class => {
                // The parentheses of a condition; `(?(?=` is a lookaround.
                i += if p.get(i + 3) == Some(&b'?') { 1 } else { 2 };
            }
            b'(' if !in_class => {
                let rest = &p[i + 1..];
                if !rest.starts_with(b"?") && !rest.starts_with(b"*")
                    || (rest.starts_with(b"?<")
                        && !rest.starts_with(b"?<=")
                        && !rest.starts_with(b"?<!"))
                    || rest.starts_with(b"?P<")
                    || rest.starts_with(b"?'")
                {
                    n += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    n
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one field per PCRE modifier letter"
)]
struct Flags {
    i: bool,
    m: bool,
    s: bool,
    x: bool,
    ungreedy: bool,
    no_capture: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prev {
    /// Start of the pattern, a group or an alternative: nothing to repeat.
    None,
    /// A repeatable item.
    Atom,
    /// A lookaround, and where it starts in the output.
    Lookaround(usize),
    /// A quantified item or an assertion: a quantifier here is an error.
    NotRepeatable,
}

/// What an open group is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Capturing,
    NotCapturing,
    /// A lookaround, and where it starts in the output.
    Lookaround(usize),
    /// `(?(1)…|…)`, in its first or in its second branch.
    ConditionalYes,
    ConditionalNo,
}

/// Whether a place in a character class is between `\Q` and `\E`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quote {
    On,
    Off,
}

/// What a pattern takes for the end of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Newline {
    /// `(*LF)`, which is also PHP's default.
    #[default]
    Lf,
    /// `(*CR)`.
    Cr,
    /// `(*ANYCRLF)`: a CR, an LF, or both as one.
    AnyCrlf,
}

impl Newline {
    /// Reads the newline verbs at the start of a pattern: the last one
    /// counts.
    fn split(mut body: &[u8]) -> (Self, &[u8]) {
        const VERBS: [(&[u8], Newline); 3] = [
            (b"(*LF)", Newline::Lf),
            (b"(*CR)", Newline::Cr),
            (b"(*ANYCRLF)", Newline::AnyCrlf),
        ];
        let mut newline = Self::default();
        while let Some((rest, verb)) = VERBS
            .iter()
            .find_map(|&(name, verb)| Some((body.strip_prefix(name)?, verb)))
        {
            newline = verb;
            body = rest;
        }
        (newline, body)
    }

    /// `^` under `/m`.
    const fn line_start(self) -> &'static str {
        match self {
            Self::Lf => r"(?:\A|(?<=\n)(?!\z))",
            Self::Cr => r"(?:\A|(?<=\r)(?!\z))",
            Self::AnyCrlf => r"(?:\A|(?<=[\r\n])(?!\z))",
        }
    }

    /// `$` under `/m`.
    const fn line_end(self) -> &'static str {
        match self {
            Self::Lf => r"(?=\n|\z)",
            Self::Cr => r"(?=\r|\z)",
            Self::AnyCrlf => r"(?=[\r\n]|\z)",
        }
    }

    /// `\Z`, and `$` without `/m` and `/D`.
    const fn subject_end(self) -> &'static str {
        match self {
            Self::Lf => r"(?=\n?\z)",
            Self::Cr => r"(?=\r?\z)",
            Self::AnyCrlf => r"(?=(?:\r\n?|\n)?\z)",
        }
    }

    /// `\N`.
    const fn not_newline(self) -> &'static str {
        match self {
            Self::Lf => r"[^\n]",
            Self::Cr => r"[^\r]",
            Self::AnyCrlf => r"[^\r\n]",
        }
    }
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "the pattern's /u and /D modifiers as PHP gives them, independent of each other"
)]
struct Translator<'a> {
    p: &'a [u8],
    pos: usize,
    utf8: bool,
    dollar_endonly: bool,
    newline: Newline,
    /// The pattern names a CR or an LF.
    has_newline: bool,
    out: String,
    flags: Flags,
    /// The flags to restore at each open group's `)`, and what the group is.
    stack: Vec<(Flags, Group)>,
    /// Gives each group that does not capture an alternative that never
    /// matches: fancy-regex refuses to repeat a group with only an assertion
    /// in it, such as `(?:^)*`.
    guard_groups: bool,
    prev: Prev,
    /// Where each open group starts in the output, and the number of groups
    /// that capture before it.
    starts: Vec<(usize, usize)>,
    /// The last closed group with a capture in it: its text in the output.
    last_capture: Option<(usize, usize)>,
    captures: usize,
    /// The named groups: their number and name.
    names: Vec<(usize, Vec<u8>)>,
    /// `/J`: groups can share a name.
    dup_names: bool,
    /// `/r` with `/u`.
    restrict: bool,
    /// A `*`, `+` or `?` outside any group.
    top_level_repeat: bool,
    /// A `|` outside any group.
    top_level_alternation: bool,
}

/// What a non-ASCII character is in a group name under `/u`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NameChar {
    /// `\p{L}`.
    Letter,
    /// `\p{Nd}`.
    Digit,
}

/// `[\p{L}]` and `[\p{Nd}]`, from fancy-regex's Unicode tables.
static NAME_CLASSES: LazyLock<Option<(fancy_regex::Regex, fancy_regex::Regex)>> =
    LazyLock::new(|| {
        Some((
            fancy_regex::Regex::new(r"^\p{L}$").ok()?,
            fancy_regex::Regex::new(r"^\p{Nd}$").ok()?,
        ))
    });

/// The length and class of the UTF-8 character at the start of `bytes`,
/// if it may appear in a group name.
fn name_char(bytes: &[u8]) -> Option<(usize, NameChar)> {
    let len = match bytes.first()? {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => return None,
    };
    let c = str::from_utf8(bytes.get(..len)?).ok()?;
    let (letter, digit) = NAME_CLASSES.as_ref()?;
    if letter.is_match(c).unwrap_or(false) {
        Some((len, NameChar::Letter))
    } else if digit.is_match(c).unwrap_or(false) {
        Some((len, NameChar::Digit))
    } else {
        None
    }
}

/// One item of a character class.
enum ClassItem {
    /// The same for a set that `/i` does not change: a POSIX class under
    /// `/u`, or a property.
    Unfolded(String),
    Char(u32),
    /// Emitted as is (`\d`, `[:alpha:]`, an expanded set).
    Raw(String),
}

/// Whether a translated group can match without a character. When this is not
/// known, the answer is yes.
fn can_be_empty(group: &str) -> bool {
    group.contains(r"\b")
        || group.contains(r"\B")
        || fancy_regex::Regex::new(group)
            .and_then(|regex| regex.is_match(""))
            .unwrap_or(true)
}

/// What a POSIX class matches under `/u`, as the contents of a class.
const fn posix_unicode(name: &[u8]) -> &'static str {
    match name {
        b"alpha" => r"\p{L}",
        b"lower" => r"\p{Ll}",
        b"upper" => r"\p{Lu}",
        b"alnum" => r"\p{L}\p{N}",
        b"digit" => r"\p{Nd}",
        b"word" => r"\p{L}\p{N}\p{Mn}\p{Pc}",
        b"space" => SPACE_U,
        b"blank" => HSPACE_U,
        b"cntrl" => r"\p{Cc}",
        b"graph" => GRAPH_U,
        b"print" => PRINT_U,
        b"punct" => r"\p{P}$+<=>\^`|\~",
        b"xdigit" => r"0-9A-Fa-f\x{FF10}-\x{FF19}\x{FF21}-\x{FF26}\x{FF41}-\x{FF46}",
        // ascii
        _ => r"\x00-\x7F",
    }
}

fn compile_err<T>(m: &str) -> Result<T, PcreError> {
    Err(PcreError::Compile(m.into()))
}

fn unsupported<T>(m: &str) -> Result<T, PcreError> {
    Err(PcreError::Unsupported(m.into()))
}

const SPACE_U: &str =
    r"\t-\r \x{85}\x{A0}\x{1680}\x{180E}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}";
/// `[:graph:]` and `[:print:]` under `/u`: every letter, mark, number,
/// punctuation character and symbol, and most format characters.
const GRAPH_U: &str = r"\p{L}\p{M}\p{N}\p{P}\p{S}[\p{Cf}--[\x{61C}\x{180E}\x{2066}-\x{2069}]]";
const PRINT_U: &str = r"\p{L}\p{M}\p{N}\p{P}\p{S}\p{Zs}[\p{Cf}--[\x{61C}\x{2066}-\x{2069}]]";
/// `\X` under `/u`: a grapheme cluster, by the rules of Unicode's UAX #29
/// without the one for Indic conjuncts, which PCRE2 10.44 does not have.
/// Regional indicators make pairs from the first one on, also when the
/// match starts after it.
static GRAPHEME: LazyLock<String> = LazyLock::new(|| {
    const FLAG: &str = r"[\x{1F1E6}-\x{1F1FF}]";
    const HANGUL: &str = concat!(
        r"(?:\p{gcb=L}*(?:\p{gcb=V}+|\p{gcb=LV}\p{gcb=V}*|\p{gcb=LVT})\p{gcb=T}*",
        r"|\p{gcb=L}+|\p{gcb=T}+)"
    );
    const PICTURE: &str =
        r"\p{Extended_Pictographic}(?:\p{gcb=Extend}*\x{200D}\p{Extended_Pictographic})*";
    const CONTROL: &str = r"\p{gcb=CN}\r\n";
    let flags = format!("{FLAG}(?:(?<=(?<!{FLAG})(?:{FLAG}{FLAG})*{FLAG}){FLAG})?");
    format!(
        "(?-i:(?>\\r\\n|[{CONTROL}]|\\p{{gcb=PP}}*(?:{flags}|{HANGUL}|{PICTURE}|[^{CONTROL}])\
         [\\p{{gcb=Extend}}\\x{{200D}}\\p{{gcb=SM}}]*))"
    )
});

const HSPACE_B: &str = r"\t\x20\xA0";
const HSPACE_U: &str = r"\t\x20\x{A0}\x{1680}\x{180E}\x{2000}-\x{200A}\x{202F}\x{205F}\x{3000}";
const VSPACE_B: &str = r"\n\x0B\x0C\r\x85";
const VSPACE_U: &str = r"\n\x0B\x0C\r\x{85}\x{2028}\x{2029}";

impl Translator<'_> {
    fn peek(&self) -> Option<u8> {
        self.p.get(self.pos).copied()
    }

    fn peek_at(&self, n: usize) -> Option<u8> {
        self.p.get(self.pos + n).copied()
    }

    fn flag_prefix(&self) -> String {
        let mut on = String::new();
        if self.flags.i {
            on.push('i');
        }
        if self.flags.s {
            on.push('s');
        }
        if on.is_empty() {
            String::new()
        } else {
            format!("(?{on})")
        }
    }

    /// The next literal character (a byte, or a UTF-8 character with `/u`).
    fn take_char(&mut self) -> u32 {
        if self.utf8 {
            let rest = &self.p[self.pos..];
            let len = match rest[0] {
                0x00..=0x7f => 1,
                0xc0..=0xdf => 2,
                0xe0..=0xef => 3,
                _ => 4,
            }
            .min(rest.len());
            let c = str::from_utf8(&rest[..len])
                .ok()
                .and_then(|s| s.chars().next())
                .map_or(0xfffd, u32::from);
            self.pos += len;
            c
        } else {
            let c = self.p[self.pos];
            self.pos += 1;
            u32::from(c)
        }
    }

    fn lit(&mut self, c: u32) -> String {
        self.has_newline |= matches!(c, 0x0a | 0x0d);
        match char::from_u32(c) {
            Some(ch) if ch.is_ascii_alphanumeric() || ch == '_' => ch.to_string(),
            _ if c <= 0xff && !self.utf8 => format!(r"\x{c:02X}"),
            _ => format!(r"\x{{{c:X}}}"),
        }
    }

    fn skip_extended(&mut self) {
        if !self.flags.x {
            return;
        }
        while let Some(c) = self.peek() {
            if is_space(c) {
                self.pos += 1;
            } else if c == b'#' {
                while let Some(c) = self.peek() {
                    self.pos += 1;
                    if c == b'\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
    }

    fn translate(&mut self) -> Result<(), PcreError> {
        loop {
            self.skip_extended();
            let Some(c) = self.peek() else { break };
            match c {
                b'\\' => self.escape()?,
                b'[' => self.class()?,
                b'(' => self.group_open()?,
                b')' => {
                    self.pos += 1;
                    self.group_close()?;
                }
                b'|' => {
                    self.pos += 1;
                    self.out.push('|');
                    if let Some((_, group)) = self.stack.last_mut() {
                        match group {
                            Group::ConditionalYes => *group = Group::ConditionalNo,
                            Group::ConditionalNo => {
                                return compile_err(
                                    "conditional subpattern contains more than two branches",
                                );
                            }
                            _ => {}
                        }
                    }
                    self.top_level_alternation |= self.stack.is_empty();
                    self.prev = Prev::None;
                }
                b'^' => {
                    self.pos += 1;
                    self.out.push_str(if self.flags.m {
                        self.newline.line_start()
                    } else {
                        r"\A"
                    });
                    self.prev = Prev::NotRepeatable;
                }
                b'$' => {
                    self.pos += 1;
                    self.out.push_str(if self.flags.m {
                        self.newline.line_end()
                    } else if self.dollar_endonly {
                        r"\z"
                    } else {
                        self.newline.subject_end()
                    });
                    self.prev = Prev::NotRepeatable;
                }
                b'.' => {
                    self.pos += 1;
                    self.out
                        .push_str(if self.flags.s || self.newline == Newline::Lf {
                            "."
                        } else {
                            self.newline.not_newline()
                        });
                    self.prev = Prev::Atom;
                }
                b'*' | b'+' | b'?' => {
                    self.pos += 1;
                    let q = (c as char).to_string();
                    self.quantifier(&q)?;
                    self.top_level_repeat |= self.stack.is_empty();
                }
                b'{' => {
                    if let Some(q) = self.brace_quantifier()? {
                        self.quantifier(&q)?;
                    } else {
                        self.pos += 1;
                        self.out.push_str(r"\x7B");
                        self.prev = Prev::Atom;
                    }
                }
                _ => {
                    let ch = self.take_char();
                    let l = self.lit(ch);
                    self.out.push_str(&l);
                    self.prev = Prev::Atom;
                }
            }
        }
        if !self.stack.is_empty() {
            return compile_err("missing closing parenthesis");
        }
        Ok(())
    }

    /// Closes a group; the parenthesis is read.
    fn group_close(&mut self) -> Result<(), PcreError> {
        let Some((saved, group)) = self.stack.pop() else {
            return compile_err("unmatched closing parenthesis");
        };
        self.flags = saved;
        if group == Group::NotCapturing && self.guard_groups {
            self.out.push_str("|(?!)");
        }
        self.out.push(')');
        if let Some((start, captures)) = self.starts.pop()
            && captures < self.captures
        {
            self.last_capture = Some((start, self.out.len()));
        }
        self.prev = match group {
            Group::Lookaround(start) => Prev::Lookaround(start),
            _ => Prev::Atom,
        };
        Ok(())
    }

    /// `{n}`, `{n,}`, `{n,m}` or `{,m}` at the cursor (consumed), or None
    /// when the `{` is a literal.
    fn brace_quantifier(&mut self) -> Result<Option<String>, PcreError> {
        let rest = &self.p[self.pos + 1..];
        let Some(close) = rest.iter().position(|&c| c == b'}') else {
            return Ok(None);
        };
        let inner = &rest[..close];
        let parse = |s: &[u8]| -> Option<u32> {
            if s.is_empty() || !s.iter().all(u8::is_ascii_digit) {
                return None;
            }
            str::from_utf8(s).ok()?.parse().ok()
        };
        let (min, max) = match inner.iter().position(|&c| c == b',') {
            None => match parse(inner) {
                Some(n) => (n, Some(n)),
                None => return Ok(None),
            },
            Some(comma) => {
                let (a, b) = (&inner[..comma], &inner[comma + 1..]);
                match (a.is_empty(), b.is_empty()) {
                    (true, true) => return Ok(None),
                    (true, false) => match parse(b) {
                        Some(m) => (0, Some(m)),
                        None => return Ok(None),
                    },
                    (false, true) => match parse(a) {
                        Some(n) => (n, None),
                        None => return Ok(None),
                    },
                    (false, false) => match (parse(a), parse(b)) {
                        (Some(n), Some(m)) => (n, Some(m)),
                        _ => return Ok(None),
                    },
                }
            }
        };
        if min > 65535 || max.is_some_and(|m| m > 65535) {
            return compile_err("number too big in {} quantifier");
        }
        if max.is_some_and(|m| m < min) {
            return compile_err("numbers out of order in {} quantifier");
        }
        self.pos += close + 2;
        Ok(Some(match max {
            Some(m) if m == min => format!("{{{min}}}"),
            Some(m) => format!("{{{min},{m}}}"),
            None => format!("{{{min},}}"),
        }))
    }

    fn quantifier(&mut self, q: &str) -> Result<(), PcreError> {
        // PCRE repeats a lookaround at most once: it is tried with and
        // without it when it can be absent, and one time otherwise.
        // fancy-regex takes no quantifier after a lookaround.
        if let Prev::Lookaround(start) = self.prev {
            let lazy = match self.peek() {
                Some(b'?') => {
                    self.pos += 1;
                    !self.flags.ungreedy
                }
                Some(b'+') => {
                    self.pos += 1;
                    false
                }
                _ => self.flags.ungreedy,
            };
            let absent = q == "{0}";
            if absent {
                // Its groups keep their numbers.
                self.out.insert_str(start, "(?:(?!)");
                self.out.push_str("|)");
            } else if matches!(q, "*" | "?") || q.starts_with("{0,") {
                self.out
                    .insert_str(start, if lazy { "(?:|" } else { "(?:" });
                self.out.push_str(if lazy { ")" } else { "|)" });
            }
            self.prev = Prev::NotRepeatable;
            return Ok(());
        }
        if self.prev != Prev::Atom {
            return compile_err("quantifier does not follow a repeatable item");
        }
        // In a lookbehind, PCRE2 needs the most characters that can match.
        if (matches!(q, "*" | "+") || q.ends_with(",}")) && self.is_in_lookbehind() {
            return compile_err("length of lookbehind assertion is not limited");
        }
        if !matches!(q, "?" | "{1}" | "{0,1}" | "{0}")
            && let Some((start, end)) = self.last_capture
            && end == self.out.len()
            && can_be_empty(&self.out[start..])
        {
            // The last iteration can be empty, and its captures count. The
            // engine that fancy-regex gives a simple group to stops before
            // it; a lookahead keeps the group away from that engine.
            self.out.insert_str(end - 1, "(?=)");
        }
        self.out.push_str(q);
        let mut lazy = self.flags.ungreedy;
        match self.peek() {
            Some(b'?') => {
                self.pos += 1;
                lazy.toggle();
                if lazy {
                    self.out.push('?');
                }
            }
            Some(b'+') => {
                self.pos += 1;
                self.out.push('+');
                lazy = false;
            }
            _ => {
                if lazy {
                    self.out.push('?');
                }
            }
        }
        let _ = lazy;
        self.prev = Prev::NotRepeatable;
        Ok(())
    }

    /// Reads `\x..`, `\o{..}`, `\0..`, `\c.` and the single-letter escapes
    /// that stand for one character. The cursor is after the backslash.
    fn escaped_char(&mut self, c: u8) -> Result<Option<u32>, PcreError> {
        Ok(Some(match c {
            b'a' => 0x07,
            b'e' => 0x1b,
            b'f' => 0x0c,
            b'n' => 0x0a,
            b'r' => 0x0d,
            b't' => 0x09,
            b'x' => {
                if self.peek() == Some(b'{') {
                    let rest = &self.p[self.pos + 1..];
                    let Some(close) = rest.iter().position(|&c| c == b'}') else {
                        return compile_err("missing terminating } in \\x{}");
                    };
                    let hex = &rest[..close];
                    if hex.is_empty() || !hex.iter().all(u8::is_ascii_hexdigit) {
                        return compile_err("non-hex character in \\x{}");
                    }
                    let v = u32::from_str_radix(str::from_utf8(hex).unwrap_or("0"), 16)
                        .unwrap_or(u32::MAX);
                    self.pos += close + 2;
                    self.check_code_point(v)?
                } else {
                    let mut v = 0;
                    for _ in 0..2 {
                        match self.peek() {
                            Some(h) if h.is_ascii_hexdigit() => {
                                v = v * 16 + (h as char).to_digit(16).unwrap_or(0);
                                self.pos += 1;
                            }
                            _ => break,
                        }
                    }
                    v
                }
            }
            b'o' => {
                if self.peek() != Some(b'{') {
                    return compile_err("missing opening brace after \\o");
                }
                let rest = &self.p[self.pos + 1..];
                let Some(close) = rest.iter().position(|&c| c == b'}') else {
                    return compile_err("missing terminating } in \\o{}");
                };
                let oct = &rest[..close];
                if oct.is_empty() || !oct.iter().all(|c| (b'0'..=b'7').contains(c)) {
                    return compile_err("non-octal character in \\o{}");
                }
                let v =
                    u32::from_str_radix(str::from_utf8(oct).unwrap_or("0"), 8).unwrap_or(u32::MAX);
                self.pos += close + 2;
                self.check_code_point(v)?
            }
            b'0' => {
                let mut v = 0;
                for _ in 0..2 {
                    match self.peek() {
                        Some(d @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(d - b'0');
                            self.pos += 1;
                        }
                        _ => break,
                    }
                }
                v
            }
            b'c' => {
                let Some(x) = self.peek() else {
                    return compile_err("\\c at end of pattern");
                };
                if !x.is_ascii() {
                    return compile_err("\\c must be followed by a printable ASCII character");
                }
                self.pos += 1;
                u32::from(x.to_ascii_uppercase() ^ 0x40)
            }
            _ => return Ok(None),
        }))
    }

    fn check_code_point(&self, v: u32) -> Result<u32, PcreError> {
        if (!self.utf8 && v > 0xff)
            || v > 0x0010_ffff
            || (self.utf8 && (0xd800..=0xdfff).contains(&v))
        {
            return compile_err("character code point value in \\x{} or \\o{} is too large");
        }
        Ok(v)
    }

    fn shorthand(&self, c: u8) -> Option<String> {
        Some(match c {
            b's' if self.utf8 => format!("[{SPACE_U}]"),
            b'S' if self.utf8 => format!("[^{SPACE_U}]"),
            b'd' | b'D' | b'w' | b'W' | b's' | b'S' => format!("\\{}", c as char),
            b'h' => format!("[{}]", if self.utf8 { HSPACE_U } else { HSPACE_B }),
            b'H' => format!("[^{}]", if self.utf8 { HSPACE_U } else { HSPACE_B }),
            b'v' => format!("[{}]", if self.utf8 { VSPACE_U } else { VSPACE_B }),
            b'V' => format!("[^{}]", if self.utf8 { VSPACE_U } else { VSPACE_B }),
            _ => return None,
        })
    }

    /// The contents to put in a class for a shorthand (`\d` or `[...]`).
    fn class_shorthand(&self, c: u8) -> Option<String> {
        // a negated set cannot be nested as a range list; it stays a class
        self.shorthand(c)
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one arm per PCRE escape letter, kept as a single table"
    )]
    fn escape(&mut self) -> Result<(), PcreError> {
        self.pos += 1;
        let Some(c) = self.peek() else {
            return compile_err("\\ at end of pattern");
        };
        self.pos += 1;
        if let Some(s) = self.shorthand(c) {
            self.out.push_str(&s);
            self.prev = Prev::Atom;
            return Ok(());
        }
        match c {
            b'b' | b'B' => {
                self.out.push('\\');
                self.out.push(c as char);
                self.prev = Prev::NotRepeatable;
            }
            b'A' => {
                self.out.push_str(r"\A");
                self.prev = Prev::NotRepeatable;
            }
            // fancy-regex's `\G` anchors at the start offset of the search,
            // as PCRE's does: `\A` would anchor at the subject's start only.
            b'G' => {
                self.out.push_str(r"\G");
                self.prev = Prev::NotRepeatable;
            }
            b'z' => {
                self.out.push_str(r"\z");
                self.prev = Prev::NotRepeatable;
            }
            b'Z' => {
                self.out.push_str(self.newline.subject_end());
                self.prev = Prev::NotRepeatable;
            }
            b'R' => {
                self.out.push_str(if self.utf8 {
                    r"(?>\r\n|[\n\x0B\x0C\r\x{85}\x{2028}\x{2029}])"
                } else {
                    r"(?>\r\n|[\n\x0B\x0C\r\x85])"
                });
                self.prev = Prev::Atom;
            }
            b'N' => {
                if self.p[self.pos..].starts_with(b"{U+") {
                    return self.code_point();
                }
                // `\N{2}` is `\N` two times.
                if self.peek() == Some(b'{') && !self.peek_at(1).is_some_and(|c| c.is_ascii_digit())
                {
                    return unsupported("\\N{...}");
                }
                self.out.push_str(self.newline.not_newline());
                self.prev = Prev::Atom;
            }
            b'Q' => {
                let rest = &self.p[self.pos..];
                let end = rest
                    .array_windows()
                    .position(|w| w == b"\\E")
                    .unwrap_or(rest.len());
                let stop = self.pos + end;
                while self.pos < stop {
                    let ch = self.take_char();
                    let l = self.lit(ch);
                    self.out.push_str(&l);
                    self.prev = Prev::Atom;
                }
                self.pos = (stop + 2).min(self.p.len());
            }
            b'E' => {}
            b'1'..=b'9' => {
                let start = self.pos;
                let mut n = u32::from(c - b'0');
                while let Some(d @ b'0'..=b'9') = self.peek() {
                    n = n * 10 + u32::from(d - b'0');
                    self.pos += 1;
                }
                if n >= 10 && n as usize > count_groups(self.p) {
                    // not a group number: up to three octal digits
                    self.pos = start - 1;
                    if !(b'1'..=b'7').contains(&c) {
                        return compile_err("a numbered reference must not be zero");
                    }
                    let mut v = 0u32;
                    for _ in 0..3 {
                        match self.peek() {
                            Some(d @ b'0'..=b'7') => {
                                v = v * 8 + u32::from(d - b'0');
                                self.pos += 1;
                            }
                            _ => break,
                        }
                    }
                    let v = self.check_code_point(v)?;
                    let l = self.lit(v);
                    self.out.push_str(&l);
                } else {
                    let _ = write!(self.out, "\\{n}");
                }
                self.prev = Prev::Atom;
            }
            b'g' if self.peek() == Some(b'{')
                && self
                    .peek_at(1)
                    .is_some_and(|c| !c.is_ascii_digit() && !matches!(c, b'-' | b'+')) =>
            {
                self.pos += 1;
                let name = self.group_name(b'}')?;
                self.named_reference(&name)?;
            }
            b'g' => {
                let n = self.group_reference()?;
                let _ = write!(self.out, "\\{n}");
                self.prev = Prev::Atom;
            }
            b'k' => {
                let close = match self.peek() {
                    Some(b'<') => b'>',
                    Some(b'\'') => b'\'',
                    Some(b'{') => b'}',
                    _ => return compile_err("\\k is not followed by a group name"),
                };
                self.pos += 1;
                let name = self.group_name(close)?;
                self.named_reference(&name)?;
            }
            b'p' | b'P' => {
                let set = self.property(c)?;
                let (open, close) = if self.flags.i {
                    ("(?-i:[", "])")
                } else {
                    ("[", "]")
                };
                self.out.push_str(open);
                self.out.push_str(&set);
                self.out.push_str(close);
                self.prev = Prev::Atom;
            }
            // fancy-regex's `\K` resets the reported start of the match, as
            // PCRE's does (also inside a look-behind)
            b'K' => {
                self.out.push_str(r"\K");
                self.prev = Prev::NotRepeatable;
            }
            b'X' if self.is_in_lookbehind() => {
                return compile_err("length of lookbehind assertion is not limited");
            }
            b'X' => {
                self.out.push_str(if self.utf8 {
                    &GRAPHEME
                } else {
                    r"(?>\r\n|(?s:.))"
                });
                self.prev = Prev::Atom;
            }
            b'C' => return unsupported("\\C"),
            _ => match self.escaped_char(c)? {
                Some(v) => {
                    let l = self.lit(v);
                    self.out.push_str(&l);
                    self.prev = Prev::Atom;
                }
                None if c.is_ascii_alphanumeric() => {
                    return compile_err("unrecognized character follows \\");
                }
                None => {
                    // a non-alphanumeric character stands for itself
                    self.pos -= 1;
                    let ch = self.take_char();
                    let l = self.lit(ch);
                    self.out.push_str(&l);
                    self.prev = Prev::Atom;
                }
            },
        }
        Ok(())
    }

    /// `\N{U+hh}`; the cursor is at the brace.
    fn code_point(&mut self) -> Result<(), PcreError> {
        if !self.utf8 {
            return compile_err("\\N{U+dddd} is supported only in Unicode (UTF) mode");
        }
        let hex = &self.p[self.pos + 3..];
        let length = hex.iter().take_while(|c| c.is_ascii_hexdigit()).count();
        if length == 0 || hex.get(length) != Some(&b'}') {
            return compile_err("non-hex character in \\x{} (closing brace missing?)");
        }
        let value = str::from_utf8(&hex[..length])
            .ok()
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .unwrap_or(u32::MAX);
        self.pos += length + 4;
        let value = self.check_code_point(value)?;
        let literal = self.lit(value);
        self.out.push_str(&literal);
        self.prev = Prev::Atom;
        Ok(())
    }

    /// `(?(1)`, `(?(-1)`, `(?(<name>)`, `(?('name')` or `(?(name)`: a group
    /// that depends on whether another one has matched. The cursor is at the
    /// second parenthesis.
    fn conditional(&mut self) -> Result<(), PcreError> {
        self.pos += 1;
        let rest = &self.p[self.pos..];
        let condition = match rest.first() {
            Some(b'0'..=b'9' | b'-' | b'+') => {
                let end = rest.iter().position(|&c| c == b')').unwrap_or(rest.len());
                let sign = rest[0];
                let digits = &rest[usize::from(!sign.is_ascii_digit())..end];
                let Some(n) = str::from_utf8(digits)
                    .ok()
                    .and_then(|digits| digits.parse::<usize>().ok())
                    .filter(|&n| n > 0)
                else {
                    return unsupported("conditional groups with this condition");
                };
                let number = match sign {
                    b'-' => (self.captures + 1).checked_sub(n).filter(|&n| n > 0),
                    b'+' => Some(self.captures + n),
                    _ => Some(n),
                };
                self.pos += end + 1;
                number.filter(|&n| n <= count_groups(self.p))
            }
            Some(open @ (b'<' | b'\'')) => {
                let close = if *open == b'<' { b'>' } else { b'\'' };
                self.pos += 1;
                let name = self.group_name(close)?;
                if self.peek() != Some(b')') {
                    return compile_err("missing closing parenthesis for condition");
                }
                self.pos += 1;
                self.number_of(&name)?
            }
            // `R` and `DEFINE` are for recursion, and `VERSION` asks PCRE2.
            Some(c) if c.is_ascii_lowercase() => {
                let name = self.group_name(b')')?;
                self.number_of(&name)?
            }
            _ => return unsupported("conditional groups with this condition"),
        };
        let Some(number) = condition else {
            return compile_err("reference to non-existent subpattern");
        };
        self.starts.push((self.out.len(), self.captures));
        self.stack.push((self.flags, Group::ConditionalYes));
        let _ = write!(self.out, "(?({number})");
        self.prev = Prev::None;
        Ok(())
    }

    /// The number of a group that comes before the cursor. The number of a
    /// later one is not known yet.
    fn number_of(&self, name: &[u8]) -> Result<Option<usize>, PcreError> {
        if self.dup_names {
            return unsupported("a condition on a named group with the modifier 'J'");
        }
        self.names
            .iter()
            .find(|(_, known)| known == name)
            .map_or_else(
                || unsupported("a condition on a named group that comes later"),
                |&(number, _)| Ok(Some(number)),
            )
    }

    /// `\g` references to numbered groups: `\gN`, `\g{N}`, `\g{-N}`.
    fn group_reference(&mut self) -> Result<usize, PcreError> {
        let braced = self.peek() == Some(b'{');
        if braced {
            self.pos += 1;
        }
        let negative = self.peek() == Some(b'-');
        if negative || self.peek() == Some(b'+') {
            self.pos += 1;
        }
        let start = self.pos;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.pos += 1;
        }
        if start == self.pos {
            return unsupported("\\g with a group name or \\g<...>");
        }
        let n: usize = str::from_utf8(&self.p[start..self.pos])
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        if braced {
            if self.peek() != Some(b'}') {
                return compile_err(
                    "\\g is not followed by a braced, angle-bracketed, or quoted name/number or by a plain number",
                );
            }
            self.pos += 1;
        }
        let n = if negative {
            match (self.captures + 1).checked_sub(n) {
                Some(v) if n > 0 && v > 0 => v,
                _ => return compile_err("a relative value of zero is not allowed"),
            }
        } else {
            n
        };
        if n == 0 {
            return compile_err("a relative value of zero is not allowed");
        }
        Ok(n)
    }

    /// A group name: ASCII letters, digits and `_`; under `/u` also
    /// Unicode letters and decimal digits (PCRE2 10.44, as PHP 8.4.27
    /// bundles it). It does not start with a digit.
    fn group_name(&mut self, close: u8) -> Result<Vec<u8>, PcreError> {
        let start = self.pos;
        let mut first_is_digit = None;
        loop {
            let rest = &self.p[self.pos..];
            let (len, word, digit) = match rest.first() {
                Some(&c) if c.is_ascii() => (
                    1,
                    c.is_ascii_alphanumeric() || c == b'_',
                    c.is_ascii_digit(),
                ),
                Some(_) if self.utf8 => match name_char(rest) {
                    Some((len, class)) => (len, true, class == NameChar::Digit),
                    None => (0, false, false),
                },
                _ => (0, false, false),
            };
            if !word {
                break;
            }
            first_is_digit.get_or_insert(digit);
            self.pos += len;
        }
        let name = self.p[start..self.pos].to_vec();
        if name.is_empty() {
            return compile_err("group name expected");
        }
        if first_is_digit == Some(true) {
            return compile_err("subpattern name must start with a non-digit");
        }
        if name.len() > 32 {
            return compile_err("subpattern name is too long (maximum 32 code units)");
        }
        if self.peek() != Some(close) {
            return compile_err("syntax error in subpattern name (missing terminator?)");
        }
        self.pos += 1;
        Ok(name)
    }

    fn open(&mut self, text: &str) {
        let group =
            if text.starts_with("(?") && !text.starts_with("(?<") && !text.starts_with("(?P") {
                Group::NotCapturing
            } else {
                Group::Capturing
            };
        let itself = usize::from(group == Group::Capturing);
        self.starts
            .push((self.out.len(), self.captures.saturating_sub(itself)));
        self.stack.push((self.flags, group));
        self.out.push_str(text);
        self.prev = Prev::None;
    }

    /// Whether the innermost open lookaround is a lookbehind.
    fn is_in_lookbehind(&self) -> bool {
        self.stack
            .iter()
            .rev()
            .find_map(|(_, group)| match group {
                Group::Lookaround(start) => Some(self.out[*start..].starts_with("(?<")),
                _ => None,
            })
            .unwrap_or(false)
    }

    /// Opens a lookaround.
    fn open_lookaround(&mut self, text: &str) {
        self.starts.push((self.out.len(), self.captures));
        self.stack
            .push((self.flags, Group::Lookaround(self.out.len())));
        self.out.push_str(text);
        self.prev = Prev::None;
    }

    fn group_open(&mut self) -> Result<(), PcreError> {
        self.pos += 1;
        match self.peek() {
            Some(b'*') => {
                if self
                    .peek_at(1)
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == b':')
                {
                    return unsupported("verbs and named assertions");
                }
                return compile_err("quantifier does not follow a repeatable item");
            }
            Some(b'?') => {}
            _ => {
                if self.flags.no_capture {
                    self.open("(?:");
                } else {
                    self.captures += 1;
                    self.open("(");
                }
                return Ok(());
            }
        }
        self.pos += 1;
        let Some(c) = self.peek() else {
            return compile_err("unrecognized character after (? or (?-");
        };
        match c {
            b'#' => {
                let Some(close) = self.p[self.pos..].iter().position(|&c| c == b')') else {
                    return compile_err("missing ) after (?# comment");
                };
                self.pos += close + 1;
            }
            b':' => {
                self.pos += 1;
                self.open("(?:");
            }
            b'=' | b'!' => {
                self.pos += 1;
                self.open_lookaround(&format!("(?{}", c as char));
            }
            b'>' => {
                self.pos += 1;
                self.open("(?>");
            }
            b'|' => return unsupported("branch reset groups"),
            b'<' if matches!(self.peek_at(1), Some(b'=' | b'!')) => {
                let kind = self.peek_at(1).unwrap_or(b'=');
                self.pos += 2;
                self.open_lookaround(&format!("(?<{}", kind as char));
            }
            b'<' | b'\'' => {
                self.pos += 1;
                let name = self.group_name(if c == b'<' { b'>' } else { b'\'' })?;
                self.named(name)?;
            }
            b'P' => match self.peek_at(1) {
                Some(b'<') => {
                    self.pos += 2;
                    let name = self.group_name(b'>')?;
                    self.named(name)?;
                }
                Some(b'=') => {
                    self.pos += 2;
                    let name = self.group_name(b')')?;
                    self.named_reference(&name)?;
                }
                Some(b'>') => return unsupported("recursion"),
                _ => return compile_err("unrecognized character after (?P"),
            },
            b'-' if self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) => {
                return unsupported("recursion");
            }
            b'R' | b'&' | b'+' | b'0'..=b'9' => return unsupported("recursion"),
            b'(' => self.conditional()?,
            b'C' => return unsupported("callouts"),
            _ => self.inline_flags()?,
        }
        Ok(())
    }

    /// `\k<name>`. Under `/J` it can mean any of the groups with the
    /// name, also one that comes later in the pattern.
    fn named_reference(&mut self, name: &[u8]) -> Result<(), PcreError> {
        if self.dup_names {
            return unsupported("a reference to a named group with the modifier 'J'");
        }
        let _ = write!(self.out, "\\k<{}>", String::from_utf8_lossy(name));
        self.prev = Prev::Atom;
        Ok(())
    }

    fn named(&mut self, name: Vec<u8>) -> Result<(), PcreError> {
        let duplicate = self.names.iter().any(|(_, n)| *n == name);
        if duplicate && !self.dup_names {
            return compile_err(
                "two named subpatterns have the same name (PCRE2_DUPNAMES not set)",
            );
        }
        self.captures += 1;
        // fancy-regex has no shared names: only the first group is named
        let text = if duplicate {
            "(".to_owned()
        } else {
            format!("(?P<{}>", String::from_utf8_lossy(&name))
        };
        self.names.push((self.captures, name));
        self.open(&text);
        Ok(())
    }

    fn inline_flags(&mut self) -> Result<(), PcreError> {
        let mut flags = self.flags;
        let mut negate = false;
        let is_reset = self.peek() == Some(b'^');
        if is_reset {
            self.pos += 1;
            flags = Flags {
                ungreedy: flags.ungreedy,
                ..Flags::default()
            };
        }
        loop {
            let Some(c) = self.peek() else {
                return compile_err("missing closing parenthesis");
            };
            self.pos += 1;
            match c {
                b'-' if is_reset => return compile_err("invalid hyphen in option setting"),
                b'-' if !negate => negate = true,
                b'i' if !negate && self.restrict => {
                    return unsupported("(?i) with the modifiers 'u' and 'r'");
                }
                b'i' => flags.i = !negate,
                b'm' => flags.m = !negate,
                b's' => flags.s = !negate,
                b'x' => flags.x = !negate,
                b'U' => flags.ungreedy = !negate,
                b'n' => flags.no_capture = !negate,
                b'J' | b'r' | b'a' => return unsupported(&format!("(?{})", char::from(c))),
                b')' | b':' => {
                    let mut on = String::new();
                    let mut off = String::new();
                    for (was, now, letter) in
                        [(self.flags.i, flags.i, 'i'), (self.flags.s, flags.s, 's')]
                    {
                        if was != now {
                            if now {
                                on.push(letter);
                            } else {
                                off.push(letter);
                            }
                        }
                    }
                    let mut spec = on;
                    if !off.is_empty() {
                        spec.push('-');
                        spec.push_str(&off);
                    }
                    if c == b')' {
                        if !spec.is_empty() {
                            let _ = write!(self.out, "(?{spec})");
                        }
                        self.flags = flags;
                        // an option setting leaves nothing to repeat
                        if self.prev == Prev::Atom {
                            self.prev = Prev::NotRepeatable;
                        }
                    } else {
                        self.open(&format!("(?{spec}:"));
                        self.flags = flags;
                    }
                    return Ok(());
                }
                _ => return compile_err("unrecognized character after (? or (?-"),
            }
        }
    }

    /// `\p` or `\P` (the letter is read): the contents of a class for it.
    fn property(&mut self, letter: u8) -> Result<String, PcreError> {
        if !self.utf8 {
            return unsupported("\\p without /u");
        }
        let malformed = || compile_err("malformed \\P or \\p sequence");
        let Some(first) = self.peek() else {
            return malformed();
        };
        self.pos += 1;
        let mut name = if first == b'{' {
            let rest = &self.p[self.pos..];
            let Some(close) = rest.iter().position(|&c| c == b'}') else {
                return malformed();
            };
            self.pos += close + 1;
            // Spaces, hyphens, underscores and case do not count.
            String::from_utf8_lossy(&rest[..close])
                .to_lowercase()
                .replace([' ', '-', '_'], "")
        } else {
            String::from(char::from(first))
        };
        let mut negated = letter == b'P';
        if let Some(rest) = name.strip_prefix('^') {
            negated = !negated;
            name = rest.to_owned();
        }
        let name = name.to_lowercase();
        let set = match name.as_str() {
            "l&" | "lc" => r"\p{Lu}\p{Ll}\p{Lt}".to_owned(),
            "xan" => r"\p{L}\p{N}".to_owned(),
            "xwd" => r"\p{L}\p{N}\p{Mn}\p{Pc}".to_owned(),
            "xsp" | "xps" => SPACE_U.to_owned(),
            // A script stands for its Script_Extensions.
            _ => match name.split_once([':', '=']) {
                Some(("sc" | "script", script)) => format!(r"\p{{sc={script}}}"),
                Some(("scx" | "scriptextensions", script)) => format!(r"\p{{scx={script}}}"),
                Some(_) => return unsupported(&format!("\\p{{{name}}}")),
                None if name.len() <= 2 || name == "any" => format!(r"\p{{{name}}}"),
                None => {
                    let script = format!(r"\p{{scx={name}}}");
                    if fancy_regex::Regex::new(&script).is_ok() {
                        script
                    } else {
                        format!(r"\p{{{name}}}")
                    }
                }
            },
        };
        Ok(if negated { format!("[^{set}]") } else { set })
    }

    fn class(&mut self) -> Result<(), PcreError> {
        self.pos += 1;
        let negated = self.peek() == Some(b'^');
        if negated {
            self.pos += 1;
        }
        let mut items: Vec<ClassItem> = Vec::new();
        let mut quote = Quote::Off;
        let mut first = true;
        loop {
            self.class_quotes(&mut quote);
            let Some(c) = self.peek() else {
                return compile_err("missing terminating ] for character class");
            };
            if c == b']' && !first && quote == Quote::Off {
                self.pos += 1;
                break;
            }
            first = false;
            let from = self.class_item(quote)?;
            self.class_quotes(&mut quote);
            if quote == Quote::On || self.peek() != Some(b'-') {
                items.push(from);
                continue;
            }
            // a range?
            let hyphen = self.pos;
            self.pos += 1;
            self.class_quotes(&mut quote);
            if quote == Quote::Off && matches!(self.peek(), None | Some(b']')) {
                self.pos = hyphen;
                items.push(from);
                continue;
            }
            let ClassItem::Char(from) = from else {
                return compile_err("invalid range in character class");
            };
            let ClassItem::Char(to) = self.class_item(quote)? else {
                return compile_err("invalid range in character class");
            };
            if to < from {
                return compile_err("range out of order in character class");
            }
            if (from..=to).contains(&0x0a) || (from..=to).contains(&0x0d) {
                self.has_newline = true;
            }
            items.push(ClassItem::Raw(format!(
                "{}-{}",
                self.class_lit(from),
                self.class_lit(to)
            )));
        }
        let mut out = String::from("[");
        let mut unfolded = String::new();
        for item in items {
            match item {
                ClassItem::Char(c) => out.push_str(&self.class_lit(c)),
                ClassItem::Unfolded(s) if self.flags.i => unfolded.push_str(&s),
                ClassItem::Raw(s) | ClassItem::Unfolded(s) => out.push_str(&s),
            }
        }
        out.push(']');
        if !unfolded.is_empty() {
            unfolded = format!("(?-i:[{unfolded}])");
            out = if out == "[]" {
                unfolded
            } else {
                format!("(?:{unfolded}|{out})")
            };
            if negated {
                out = format!("(?:(?!{out})(?s:.))");
            }
        } else if negated {
            out.insert(1, '^');
        }
        self.out.push_str(&out);
        self.prev = Prev::Atom;
        Ok(())
    }

    fn class_lit(&mut self, c: u32) -> String {
        self.has_newline |= matches!(c, 0x0a | 0x0d);
        if c <= 0xff && !self.utf8 {
            format!(r"\x{c:02X}")
        } else {
            format!(r"\x{{{c:X}}}")
        }
    }

    /// Skips the `\Q` and `\E` at the cursor in a class: they add nothing
    /// to it.
    fn class_quotes(&mut self, quote: &mut Quote) {
        while self.peek() == Some(b'\\') {
            match (self.peek_at(1), *quote) {
                (Some(b'E'), _) => *quote = Quote::Off,
                (Some(b'Q'), Quote::Off) => *quote = Quote::On,
                _ => break,
            }
            self.pos += 2;
        }
    }

    /// One item inside `[...]`.
    fn class_item(&mut self, quote: Quote) -> Result<ClassItem, PcreError> {
        const NAMES: [&[u8]; 14] = [
            b"alpha", b"lower", b"upper", b"alnum", b"ascii", b"blank", b"cntrl", b"digit",
            b"graph", b"print", b"punct", b"space", b"word", b"xdigit",
        ];
        if quote == Quote::On {
            return Ok(ClassItem::Char(self.take_char()));
        }
        let c = self.p[self.pos];
        if c == b'[' {
            if let Some(next @ (b':' | b'.' | b'=')) = self.peek_at(1) {
                // a POSIX class needs its terminator before the class ends
                let rest = &self.p[self.pos + 2..];
                let end = rest.iter().position(|&c| c == b']');
                let term = rest
                    .array_windows()
                    .position(|&[first, second]| first == next && second == b']');
                if let Some(t) = term.filter(|&t| end.is_none_or(|e| t < e)) {
                    if next != b':' {
                        return compile_err("POSIX collating elements are not supported");
                    }
                    let mut name = &rest[..t];
                    let negate = name.first() == Some(&b'^');
                    if negate {
                        name = &name[1..];
                    }
                    if !NAMES.contains(&name) {
                        return compile_err("unknown POSIX class name");
                    }
                    self.pos += 2 + t + 2;
                    if self.utf8 {
                        let set = posix_unicode(name);
                        return Ok(ClassItem::Unfolded(if negate {
                            format!("[^{set}]")
                        } else {
                            set.to_owned()
                        }));
                    }
                    let name = String::from_utf8_lossy(name);
                    return Ok(ClassItem::Raw(format!(
                        "[:{}{}:]",
                        if negate { "^" } else { "" },
                        name
                    )));
                }
            }
            self.pos += 1;
            return Ok(ClassItem::Char(u32::from(b'[')));
        }
        if c != b'\\' {
            return Ok(ClassItem::Char(self.take_char()));
        }
        self.pos += 1;
        let Some(e) = self.peek() else {
            return compile_err("\\ at end of pattern");
        };
        self.pos += 1;
        if let Some(s) = self.class_shorthand(e) {
            let s = match s.strip_prefix('[') {
                // a positive set is spliced in; a negated one stays nested
                Some(inner) if !inner.starts_with('^') => {
                    inner.strip_suffix(']').unwrap_or(inner).to_string()
                }
                _ => s,
            };
            return Ok(ClassItem::Raw(s));
        }
        match e {
            b'b' => Ok(ClassItem::Char(0x08)),
            b'p' | b'P' => Ok(ClassItem::Unfolded(self.property(e)?)),
            b'N' | b'R' | b'X' | b'B' | b'A' | b'z' | b'Z' | b'G' | b'K' | b'C' | b'g' | b'k' => {
                compile_err("escape sequence is invalid in character class")
            }
            b'1'..=b'7' => {
                // octal in a class
                let mut v = u32::from(e - b'0');
                for _ in 0..2 {
                    match self.peek() {
                        Some(d @ b'0'..=b'7') => {
                            v = v * 8 + u32::from(d - b'0');
                            self.pos += 1;
                        }
                        _ => break,
                    }
                }
                Ok(ClassItem::Char(self.check_code_point(v)?))
            }
            _ => match self.escaped_char(e)? {
                Some(v) => Ok(ClassItem::Char(v)),
                None if e.is_ascii_alphanumeric() => {
                    compile_err("unrecognized character follows \\")
                }
                None => {
                    self.pos -= 1;
                    Ok(ClassItem::Char(self.take_char()))
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pcre;

    #[test]
    fn group_names_follow_group_numbers() {
        let pcre = Pcre::new(b"#^/(x)?(?P<b>y)(?<c>z)?(?:w)('q')?(?'d'e)$#").unwrap();
        assert_eq!(
            pcre.group_names(),
            [
                None,
                None,
                Some(&b"b"[..]),
                Some(&b"c"[..]),
                None,
                Some(&b"d"[..])
            ]
        );
    }
}

#[cfg(test)]
mod group_name_tests {
    use super::{Pcre, PcreError};

    /// PHP 8.4.27: `/J` lets groups share a name, and `/r` changes nothing
    /// without both `/i` and `/u`.
    #[test]
    fn duplicate_names_and_caseless_restrict() {
        let same = "/(?<n>a)|(?<n>b)";
        assert!(matches!(
            Pcre::new(format!("{same}/").as_bytes()),
            Err(PcreError::Compile(_))
        ));
        let pcre = Pcre::new(format!("{same}/J").as_bytes()).unwrap();
        assert!(pcre.is_match(b"a").unwrap());
        assert_eq!(
            pcre.captures_from(b"b", 0).unwrap().unwrap(),
            [Some((0, 1)), None, Some((0, 1))]
        );
        let n = Some(b"n".as_slice());
        assert_eq!(pcre.group_names(), [None, n, n]);

        assert!(Pcre::new(b"/k/ir").unwrap().is_match(b"K").unwrap());
        assert!(Pcre::new(b"/k/ru").unwrap().is_match(b"k").unwrap());
        for pattern in [&b"/k/iur"[..], b"/(?i)k/ur", br"/(?<n>a)\k<n>/J"] {
            let is_refused = matches!(Pcre::new(pattern), Err(PcreError::Unsupported(_)));
            assert_eq!(is_refused, !cfg!(feature = "regex-pcre2"));
        }
    }

    /// PHP 8.4.27 (PCRE2 10.44) on `{^/(?P<name>x)$}u`: compiles or not.
    #[test]
    fn unicode_group_names_follow_pcre2() {
        for (name, ok) in [
            ("bär", true),
            ("ä1", true),
            ("日本", true),
            ("ab٣", true),
            ("éa", true),
            ("a_é", true),
            ("_1", true),
            ("ǅ", true),
            ("aª", true),
            ("1ä", false),
            ("٣a", false),
            ("a·b", false),
            ("a½", false),
            ("aⅣ", false),
            ("Ⅳa", false),
            ("a\u{327}", false),
            ("a〇", false),
        ] {
            let pattern = format!("{{^/(?P<{name}>x)$}}u");
            assert_eq!(Pcre::new(pattern.as_bytes()).is_ok(), ok, "{name}");
        }
        // Without /u a name is ASCII.
        assert!(Pcre::new("{^/(?P<bär>x)$}".as_bytes()).is_err());
        let pcre = Pcre::new("{^/(?P<bär>x)$}u".as_bytes()).unwrap();
        assert_eq!(pcre.group_names(), [None, Some("bär".as_bytes())]);
    }
}
