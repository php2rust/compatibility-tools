//! `Locale::getDefault()`, `Locale::setDefault()`, `locale_parse()` and
//! `locale_compose()`.
//!
//! Written from what PHP 8.4.27 on ICU 78.3 answers (`tests/data/intl.json`),
//! not from ICU's or PHP's source.

use std::cell::RefCell;
use std::env;
use std::error::Error;
use std::fmt::{self, Display, Formatter};

use crate::intl::iso3::{LANGUAGES3, REGIONS3};

/// PHP's `INTL_MAX_LOCALE_LEN`: `locale_parse()` returns `null` for longer
/// locale strings.
pub const MAX_LOCALE_LEN: usize = 156;

/// The longest language subtag ICU reads; a longer one makes the whole
/// locale unreadable (`locale_parse()` returns `[]`).
const MAX_LANGUAGE_LEN: usize = 11;

/// The tags RFC 5646 lists as grandfathered, which `locale_parse()` returns
/// whole (matched in any case).
const GRANDFATHERED: [&str; 26] = [
    "art-lojban",
    "cel-gaulish",
    "en-GB-oed",
    "i-ami",
    "i-bnn",
    "i-default",
    "i-enochian",
    "i-hak",
    "i-klingon",
    "i-lux",
    "i-mingo",
    "i-navajo",
    "i-pwn",
    "i-tao",
    "i-tay",
    "i-tsu",
    "no-bok",
    "no-nyn",
    "sgn-BE-FR",
    "sgn-BE-NL",
    "sgn-CH-DE",
    "zh-guoyu",
    "zh-hakka",
    "zh-min",
    "zh-min-nan",
    "zh-xiang",
];

thread_local! {
    /// `Locale::setDefault()`'s value, per thread as PHP keeps it per
    /// request (and as `php2rs_compatibility_tools::value` keeps the default time zone); `None`
    /// until set, when ICU's default from the environment applies.
    static DEFAULT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// PHP's `Locale` class: the default locale (per thread).
#[derive(Debug, Clone, Copy)]
pub struct Locale;

impl Locale {
    /// `Locale::getDefault()`: the locale `Locale::setDefault()` set, else
    /// ICU's default, read from the environment as ICU reads it on Linux
    /// ([`Locale::environment_default`]).
    pub fn get_default() -> String {
        DEFAULT
            .with_borrow(Clone::clone)
            .unwrap_or_else(|| Self::environment_default(|name| env::var(name).ok()))
    }

    /// `Locale::canonicalize($locale)`: see [`locale_canonicalize`].
    pub fn canonicalize(locale: &str) -> Result<Option<String>, UnsupportedLocale> {
        locale_canonicalize(locale)
    }

    /// `Locale::setDefault($locale)`: always `true`. The string is kept as
    /// written; `""` goes back to ICU's default.
    pub fn set_default(locale: &str) -> bool {
        DEFAULT.set((!locale.is_empty()).then(|| locale.to_owned()));
        true
    }

    /// ICU's default locale from the environment: the first of `LC_ALL`,
    /// `LC_MESSAGES` and `LANG` that is set (even to `""`), without its
    /// `.codeset`; an `@modifier` becomes a variant (`sr_RS.UTF-8@latin` ->
    /// `sr_RS_LATIN`), `-` becomes `_`. `C`, `POSIX` (any codeset) and no
    /// variable at all give `en_US_POSIX`.
    pub fn environment_default(var: impl Fn(&str) -> Option<String>) -> String {
        let Some(value) = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|name| var(name))
        else {
            return "en_US_POSIX".to_owned();
        };
        if value.is_empty() {
            return String::new();
        }
        let (base, modifier) = match value.split_once('@') {
            Some((base, modifier)) => (base, Some(modifier)),
            None => (value.as_str(), None),
        };
        let base = base.split_once('.').map_or(base, |(base, _codeset)| base);
        if base == "C" || base == "POSIX" {
            return "en_US_POSIX".to_owned();
        }
        let mut locale = base.replace('-', "_");
        if let Some(modifier) = modifier.filter(|m| !m.is_empty()) {
            locale.push('_');
            locale.push_str(&modifier.to_ascii_uppercase());
        }
        locale
    }
}

const fn is_separator(c: u8) -> bool {
    c == b'_' || c == b'-'
}

const fn is_terminator(s: &[u8], i: usize) -> bool {
    i >= s.len() || matches!(s[i], b'@' | b'.' | 0)
}

/// The end of the subtag that starts at `i`.
const fn subtag_end(s: &[u8], mut i: usize) -> usize {
    while !is_terminator(s, i) && !is_separator(s[i]) {
        i += 1;
    }
    i
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The language, script, region and variant string ICU reads from `s`.
struct Subtags {
    language: String,
    script: String,
    region: String,
    variant: String,
}

fn read_subtags(s: &[u8]) -> Subtags {
    let mut i = subtag_end(s, 0);
    let mut language = lossy(&s[..i].to_ascii_lowercase());
    if language.len() == 3
        && let Ok(at) = LANGUAGES3.binary_search_by(|(code, _)| (*code).cmp(&language))
    {
        LANGUAGES3[at].1.clone_into(&mut language);
    }
    if language == "und" {
        language.clear();
    }
    let mut subtags = Subtags {
        language,
        script: String::new(),
        region: String::new(),
        variant: String::new(),
    };
    if is_terminator(s, i) || !is_separator(s[i]) {
        return subtags;
    }
    // Script: four ASCII letters.
    let end = subtag_end(s, i + 1);
    let token = &s[i + 1..end];
    if token.len() == 4 && token.iter().all(u8::is_ascii_alphabetic) {
        let mut script = token.to_ascii_lowercase();
        script[0] = script[0].to_ascii_uppercase();
        subtags.script = lossy(&script);
        i = end;
    }
    // Region: two or three bytes; three-letter ISO codes become two-letter.
    if !is_terminator(s, i) && is_separator(s[i]) {
        let end = subtag_end(s, i + 1);
        let token = &s[i + 1..end];
        if token.len() == 2 || token.len() == 3 {
            let region = lossy(&token.to_ascii_uppercase());
            subtags.region = REGIONS3
                .binary_search_by(|(code, _)| (*code).cmp(region.as_str()))
                .map_or(region, |at| REGIONS3[at].1.to_owned());
            i = end;
        }
    }
    // Variants: the rest, upper-cased, one extra separator skipped,
    // separator runs collapsed to `_`.
    if !is_terminator(s, i) && is_separator(s[i]) {
        let mut b = i + 1;
        if !is_terminator(s, b) && is_separator(s[b]) {
            b += 1;
        }
        let mut variant = Vec::new();
        let mut separator = false;
        while !is_terminator(s, b) {
            if is_separator(s[b]) {
                separator = true;
            } else {
                if separator {
                    variant.push(b'_');
                    separator = false;
                }
                variant.push(s[b].to_ascii_uppercase());
            }
            b += 1;
        }
        subtags.variant = lossy(&variant);
    }
    subtags
}

/// The subtags of a `_`/`-` list, up to the first empty one or the first
/// one-character one after the first.
fn listed(list: &str) -> impl Iterator<Item = &str> {
    list.split(['_', '-'])
        .enumerate()
        .take_while(|(n, v)| !v.is_empty() && (*n == 0 || v.chars().count() != 1))
        .map(|(_, v)| v)
}

/// `locale_parse($locale)`: the subtags as PHP's array (`language`,
/// `script`, `region`, `variant0`.., `private0`.., or `grandfathered`), in
/// PHP's order; `None` (PHP's `null`) above [`MAX_LOCALE_LEN`] bytes. `""`
/// parses the default locale.
pub fn locale_parse(locale: &str) -> Option<Vec<(String, String)>> {
    if locale.is_empty() {
        return locale_parse(&Locale::get_default());
    }
    if locale.len() > MAX_LOCALE_LEN {
        return None;
    }
    if GRANDFATHERED.iter().any(|g| g.eq_ignore_ascii_case(locale)) {
        return Some(vec![("grandfathered".to_owned(), locale.to_owned())]);
    }
    let bytes = locale.as_bytes();
    // Subtags as byte ranges.
    let mut tokens = Vec::new();
    let mut start = 0;
    for (j, &c) in bytes.iter().enumerate() {
        if is_separator(c) {
            tokens.push((start, j));
            start = j + 1;
        }
    }
    tokens.push((start, bytes.len()));
    // A singleton (a one-character subtag followed by another subtag)
    // starts an extension, or with `x` the private-use part; ICU reads the
    // locale only up to it.
    let singleton = |&(a, b): &(usize, usize)| locale[a..b].chars().count() == 1;
    let mut main = locale;
    let mut private = None;
    let last = tokens.len() - 1;
    if let Some(k) = tokens[..last].iter().position(singleton) {
        main = &locale[..tokens[k].0];
        private = tokens[k..last]
            .iter()
            .find(|&&(a, b)| singleton(&(a, b)) && locale[a..b].eq_ignore_ascii_case("x"))
            .map(|&(_, b)| &locale[b + 1..]);
    }
    let main_bytes = main.as_bytes();
    let subtags = read_subtags(main_bytes);
    let mut out = Vec::new();
    if subtags.language.len() > MAX_LANGUAGE_LEN
        || (subtags.language.is_empty()
            && main_bytes.len() > 1
            && is_separator(main_bytes[0])
            && is_separator(main_bytes[1]))
    {
        return Some(out);
    }
    if !subtags.language.is_empty() && !main.eq_ignore_ascii_case("root") {
        out.push(("language".to_owned(), subtags.language));
    }
    if !subtags.script.is_empty() {
        out.push(("script".to_owned(), subtags.script));
    }
    if !subtags.region.is_empty() {
        out.push(("region".to_owned(), subtags.region));
    }
    for (n, v) in listed(&subtags.variant).enumerate() {
        out.push((format!("variant{n}"), v.to_owned()));
    }
    for (n, v) in private.map(listed).into_iter().flatten().enumerate() {
        out.push((format!("private{n}"), v.to_owned()));
    }
    Some(out)
}

/// A value of `locale_compose()`'s array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subtag {
    /// A string.
    String(String),
    /// A list of strings (`variant`, `extlang`, `private`).
    List(Vec<String>),
    /// Any other PHP value (int, null, ...).
    Other,
}

/// `locale_compose()`'s `ValueError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError;

impl Display for ValueError {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("locale_compose(): Argument #1 ($subtags) must contain a \"language\" key")
    }
}

impl Error for ValueError {}

/// How many numbered keys (`variant0`..) `locale_compose()` reads.
const MAX_NUMBERED: usize = 15;

/// `locale_compose($subtags)`: `Ok(None)` is PHP's `false` (an empty array,
/// or a subtag that is not a string). Values are joined with `_` as given,
/// empty ones included: `language`, `extlang`, `script`, `region`,
/// variants, then `x` and the private subtags. `grandfathered` wins over
/// all. Other keys are ignored.
pub fn locale_compose(subtags: &[(&str, Subtag)]) -> Result<Option<String>, ValueError> {
    if subtags.is_empty() {
        return Ok(None);
    }
    let get = |key: &str| subtags.iter().find(|(k, _)| *k == key).map(|(_, v)| v);
    if let Some(Subtag::String(tag)) = get("grandfathered") {
        return Ok(Some(tag.clone()));
    }
    let Some(language) = get("language") else {
        return Err(ValueError);
    };
    let Subtag::String(language) = language else {
        return Ok(None);
    };
    let mut out = language.clone();
    // A list key (`variant`) or numbered keys (`variant0`..).
    let list = |key: &str| -> Option<Vec<String>> {
        match get(key) {
            Some(Subtag::List(values)) => Some(values.clone()),
            Some(_) => None,
            None => {
                let mut values = Vec::new();
                for n in 0..MAX_NUMBERED {
                    match get(&format!("{key}{n}")) {
                        Some(Subtag::String(v)) => values.push(v.clone()),
                        Some(_) => return None,
                        None => {}
                    }
                }
                Some(values)
            }
        }
    };
    let Some(extlang) = list("extlang") else {
        return Ok(None);
    };
    for value in extlang {
        out.push('_');
        out.push_str(&value);
    }
    for key in ["script", "region"] {
        match get(key) {
            Some(Subtag::String(value)) => {
                out.push('_');
                out.push_str(value);
            }
            Some(_) => return Ok(None),
            None => {}
        }
    }
    let Some(variants) = list("variant") else {
        return Ok(None);
    };
    for value in variants {
        out.push('_');
        out.push_str(&value);
    }
    let Some(private) = list("private") else {
        return Ok(None);
    };
    if !private.is_empty() {
        out.push_str("_x");
        for value in private {
            out.push('_');
            out.push_str(&value);
        }
    }
    Ok(Some(out))
}

/// A locale string `Locale::canonicalize()` is not ported for: ICU reads
/// it (BCP 47 extensions and private use, grandfathered tags, empty
/// subtags, keywords without a value, characters other than ASCII letters
/// and digits, the default locale for `""`), but its answers there were
/// not all learned, so it is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedLocale(pub String);

impl Display for UnsupportedLocale {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "Locale::canonicalize({:?}) is not supported", self.0)
    }
}

impl Error for UnsupportedLocale {}

/// The `@keywords` part: `key=value` items separated by `;`, keys in
/// lower case and sorted (the first of the same key wins), values as
/// written, spaces around both dropped; `None` for a form not read.
fn canonical_keywords(keywords: &str) -> Option<String> {
    let mut items: Vec<(String, &str)> = Vec::new();
    for item in keywords.split(';') {
        if item.trim().is_empty() {
            continue;
        }
        let (key, value) = item.split_once('=')?;
        let (key, value) = (key.trim(), value.trim());
        if key.is_empty()
            || value.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric())
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return None;
        }
        let key = key.to_ascii_lowercase();
        if !items.iter().any(|(k, _)| *k == key) {
            items.push((key, value));
        }
    }
    if items.is_empty() {
        return None;
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let joined: Vec<String> = items.iter().map(|(k, v)| format!("{k}={v}")).collect();
    Some(joined.join(";"))
}

/// `locale_canonicalize($locale)` (`Locale::canonicalize()`): the subtags as `locale_parse()` reads
/// them (language in lower case, three-letter ISO codes as two-letter,
/// `und` dropped; script in title case; region in upper case; variants in
/// upper case after `__` when there is no region), the `.codeset`
/// dropped, `@keywords` sorted; `""` for `root`. `Ok(None)` is PHP's
/// `null`: longer than [`MAX_LOCALE_LEN`] bytes or a language longer than
/// eleven.
pub fn locale_canonicalize(locale: &str) -> Result<Option<String>, UnsupportedLocale> {
    let unsupported = || UnsupportedLocale(locale.to_owned());
    if locale.len() > MAX_LOCALE_LEN {
        return Ok(None);
    }
    if locale.is_empty() || GRANDFATHERED.iter().any(|g| g.eq_ignore_ascii_case(locale)) {
        return Err(unsupported());
    }
    if locale.eq_ignore_ascii_case("root") {
        return Ok(Some(String::new()));
    }
    let (main, keywords) = match locale.split_once('@') {
        Some((main, keywords)) => (main, Some(keywords)),
        None => (locale, None),
    };
    let (main, codeset) = match main.split_once('.') {
        Some((main, codeset)) => (main, Some(codeset)),
        None => (main, None),
    };
    if codeset.is_some_and(|c| {
        !c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    }) {
        return Err(unsupported());
    }
    if !main
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || is_separator(b))
    {
        return Err(unsupported());
    }
    let fields: Vec<&str> = main.split(['_', '-']).collect();
    let last = fields.len() - 1;
    if fields.iter().any(|f| f.is_empty())
        || fields
            .iter()
            .enumerate()
            .any(|(n, f)| f.len() == 1 && n < last)
    {
        return Err(unsupported());
    }
    if fields[0].len() > MAX_LANGUAGE_LEN {
        return Ok(None);
    }
    let subtags = read_subtags(main.as_bytes());
    let mut out = subtags.language;
    if !subtags.script.is_empty() {
        out.push('_');
        out.push_str(&subtags.script);
    }
    if !subtags.region.is_empty() {
        out.push('_');
        out.push_str(&subtags.region);
    }
    if !subtags.variant.is_empty() {
        out.push_str(if subtags.region.is_empty() { "__" } else { "_" });
        out.push_str(&subtags.variant);
    }
    if let Some(keywords) = keywords {
        let keywords = canonical_keywords(keywords).ok_or_else(unsupported)?;
        out.push('@');
        out.push_str(&keywords);
    }
    Ok(Some(out))
}
