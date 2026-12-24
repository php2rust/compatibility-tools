//! `idn_to_ascii()` and `idn_to_utf8()`: UTS 46 processing as ICU's
//! `uidna` does it for PHP, with the options that turn each rule on and
//! `$idna_info`.
//!
//! The mapping, the normalisation and the character properties come from
//! ICU4X, Punycode from the `idna` crate. This module is what neither has:
//! the rules that depend on an option, transitional processing, and one
//! flag for each kind of error. Those are the rules of ICU 72.1, the ICU of
//! the PHP that was recorded (`oracle/recorders/intl_idn.php`). The
//! characters are those of ICU4X 2.3, Unicode 17: ones that Unicode has
//! allowed since ICU 72 are allowed here.

use icu_normalizer::uts46::Uts46MapperBorrowed;
use icu_properties::props::{
    BidiClass, GeneralCategory, GeneralCategoryGroup, JoiningType, Script,
};
use icu_properties::{CodePointMapData, CodePointMapDataBorrowed};
use idna::punycode;

use crate::value::{PhpArray, Thrown, Value};

/// `INTL_IDNA_VARIANT_UTS46`, the only variant PHP 8 takes.
pub const INTL_IDNA_VARIANT_UTS46: i64 = 1;

/// No option.
pub const IDNA_DEFAULT: i64 = 0;
/// Without effect in UTS 46, as in ICU.
pub const IDNA_ALLOW_UNASSIGNED: i64 = 1;
/// Of ASCII, only letters, digits and the hyphen are allowed.
pub const IDNA_USE_STD3_RULES: i64 = 2;
/// Check the rules for labels with right-to-left characters (RFC 5893).
pub const IDNA_CHECK_BIDI: i64 = 4;
/// Check where a joiner may stand (RFC 5892, A.1 and A.2).
pub const IDNA_CHECK_CONTEXTJ: i64 = 8;
/// [`idn_to_ascii`] keeps `ß`, `ς` and the joiners.
pub const IDNA_NONTRANSITIONAL_TO_ASCII: i64 = 16;
/// [`idn_to_utf8`] keeps `ß`, `ς` and the joiners.
pub const IDNA_NONTRANSITIONAL_TO_UNICODE: i64 = 32;
/// ICU's `UIDNA_CHECK_CONTEXTO`: check where the characters of RFC 5892,
/// A.3 to A.9 may stand. PHP passes it on, but has no constant for it.
pub const IDNA_CHECK_CONTEXTO: i64 = 64;

/// A label is empty.
pub const IDNA_ERROR_EMPTY_LABEL: i64 = 1;
/// A label has more than 63 bytes in ASCII.
pub const IDNA_ERROR_LABEL_TOO_LONG: i64 = 2;
/// The domain has more than 253 bytes in ASCII.
pub const IDNA_ERROR_DOMAIN_NAME_TOO_LONG: i64 = 4;
/// A label starts with a hyphen.
pub const IDNA_ERROR_LEADING_HYPHEN: i64 = 8;
/// A label ends with a hyphen.
pub const IDNA_ERROR_TRAILING_HYPHEN: i64 = 16;
/// A label has hyphens in its third and fourth place.
pub const IDNA_ERROR_HYPHEN_3_4: i64 = 32;
/// A label starts with a combining mark.
pub const IDNA_ERROR_LEADING_COMBINING_MARK: i64 = 64;
/// A label has a character that is not allowed.
pub const IDNA_ERROR_DISALLOWED: i64 = 128;
/// What follows `xn--` is not Punycode.
pub const IDNA_ERROR_PUNYCODE: i64 = 256;
/// A label has a dot. UTS 46 processing never sets it.
pub const IDNA_ERROR_LABEL_HAS_DOT: i64 = 512;
/// An `xn--` label that no valid label is written as.
pub const IDNA_ERROR_INVALID_ACE_LABEL: i64 = 1024;
/// [`IDNA_CHECK_BIDI`] found an error.
pub const IDNA_ERROR_BIDI: i64 = 2048;
/// [`IDNA_CHECK_CONTEXTJ`] found an error.
pub const IDNA_ERROR_CONTEXTJ: i64 = 4096;
/// [`IDNA_CHECK_CONTEXTO`] found a misplaced punctuation character. PHP has
/// no constant for it.
pub const IDNA_ERROR_CONTEXTO_PUNCTUATION: i64 = 8192;
/// [`IDNA_CHECK_CONTEXTO`] found both kinds of Arabic digits. PHP has no
/// constant for it.
pub const IDNA_ERROR_CONTEXTO_DIGITS: i64 = 16384;

/// Errors that leave a label unreadable: the bidi rules are not checked.
const SEVERE: i64 = IDNA_ERROR_LEADING_COMBINING_MARK
    | IDNA_ERROR_DISALLOWED
    | IDNA_ERROR_PUNYCODE
    | IDNA_ERROR_LABEL_HAS_DOT
    | IDNA_ERROR_INVALID_ACE_LABEL;

const MAX_LABEL: usize = 63;
const MAX_DOMAIN: usize = 253;
/// PHP's room for an ASCII result.
const MAX_ASCII_RESULT: usize = 254;
/// PHP's room for a UTF-8 result.
const MAX_UTF8_RESULT: usize = 1007;

const ACE_PREFIX: &str = "xn--";

const MAPPER: Uts46MapperBorrowed<'static> = Uts46MapperBorrowed::new();
const CATEGORY: CodePointMapDataBorrowed<'static, GeneralCategory> =
    CodePointMapData::<GeneralCategory>::new();
const BIDI_CLASS: CodePointMapDataBorrowed<'static, BidiClass> =
    CodePointMapData::<BidiClass>::new();
const JOINING_TYPE: CodePointMapDataBorrowed<'static, JoiningType> =
    CodePointMapData::<JoiningType>::new();
const SCRIPT: CodePointMapDataBorrowed<'static, Script> = CodePointMapData::<Script>::new();

/// One of the two functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Function {
    ToAscii,
    ToUtf8,
}

impl Function {
    const fn name(self) -> &'static str {
        match self {
            Self::ToAscii => "idn_to_ascii",
            Self::ToUtf8 => "idn_to_utf8",
        }
    }
}

/// `$idna_info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdnaInfo {
    /// `result`: the domain, with `U+FFFD` where it has an error.
    pub result: String,
    /// `isTransitionalDifferent`: whether the domain has a character that
    /// transitional processing does not keep.
    pub is_transitional_different: bool,
    /// `errors`: the `IDNA_ERROR_*` flags.
    pub errors: i64,
}

/// What a call answers and leaves in `$idna_info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdnConversion {
    info: Option<IdnaInfo>,
}

impl IdnConversion {
    /// The converted domain; `None` for `false`.
    pub fn into_domain(self) -> Option<String> {
        self.info
            .filter(|info| info.errors == 0)
            .map(|info| info.result)
    }

    /// `$idna_info`; `None` for the empty array that a result too long for
    /// PHP leaves.
    pub const fn info(&self) -> Option<&IdnaInfo> {
        self.info.as_ref()
    }

    /// `$idna_info` as PHP's array.
    pub fn info_array(&self) -> PhpArray {
        let mut array = PhpArray::new();
        if let Some(info) = &self.info {
            array.insert("result", Value::from(info.result.as_str()));
            array.insert(
                "isTransitionalDifferent",
                Value::from(info.is_transitional_different),
            );
            array.insert("errors", Value::from(info.errors));
        }
        array
    }
}

/// `idn_to_ascii($domain, $flags, $variant, $idna_info)`.
///
/// ```
/// use php2rs_compatibility_tools::intl::idn::{IDNA_NONTRANSITIONAL_TO_ASCII, INTL_IDNA_VARIANT_UTS46, idn_to_ascii};
///
/// let domain = "faß.de".as_bytes();
/// let ascii = |flags| idn_to_ascii(domain, flags, INTL_IDNA_VARIANT_UTS46).map(|c| c.into_domain());
/// assert_eq!(ascii(0)?.as_deref(), Some("fass.de"));
/// assert_eq!(ascii(IDNA_NONTRANSITIONAL_TO_ASCII)?.as_deref(), Some("xn--fa-hia.de"));
/// # Ok::<(), php2rs_compatibility_tools::value::Thrown>(())
/// ```
pub fn idn_to_ascii(domain: &[u8], flags: i64, variant: i64) -> Result<IdnConversion, Thrown> {
    convert(Function::ToAscii, domain, flags, variant)
}

/// `idn_to_utf8($domain, $flags, $variant, $idna_info)`.
pub fn idn_to_utf8(domain: &[u8], flags: i64, variant: i64) -> Result<IdnConversion, Thrown> {
    convert(Function::ToUtf8, domain, flags, variant)
}

fn convert(
    function: Function,
    domain: &[u8],
    flags: i64,
    variant: i64,
) -> Result<IdnConversion, Thrown> {
    let refuse = |argument| {
        let message = format!("{}(): Argument {argument}", function.name());
        Err(Thrown::new("ValueError", message, 0))
    };
    if domain.is_empty() {
        return refuse("#1 ($domain) must not be empty");
    }
    if variant != INTL_IDNA_VARIANT_UTS46 {
        return refuse("#2 ($flags) must be INTL_IDNA_VARIANT_UTS46");
    }
    let info = Processing { function, flags }.domain(&String::from_utf8_lossy(domain));
    let room = match function {
        Function::ToAscii => MAX_ASCII_RESULT,
        Function::ToUtf8 => MAX_UTF8_RESULT,
    };
    Ok(IdnConversion {
        info: (info.result.len() <= room).then_some(info),
    })
}

/// A label as it goes into the result.
struct Label {
    text: String,
    errors: i64,
}

#[derive(Clone, Copy)]
struct Processing {
    function: Function,
    flags: i64,
}

impl Processing {
    const fn has(self, flag: i64) -> bool {
        self.flags & flag != 0
    }

    const fn is_transitional(self) -> bool {
        !self.has(match self.function {
            Function::ToAscii => IDNA_NONTRANSITIONAL_TO_ASCII,
            Function::ToUtf8 => IDNA_NONTRANSITIONAL_TO_UNICODE,
        })
    }

    fn domain(self, domain: &str) -> IdnaInfo {
        let mapped = self.map(domain);
        let mut errors = 0;
        if self.ends_in_ignored(domain) {
            errors |= IDNA_ERROR_EMPTY_LABEL;
        }
        let last = mapped.matches('.').count();
        let mut labels = Vec::with_capacity(last + 1);
        // Whether a label has right-to-left characters, and whether all
        // labels follow the rules such a domain has.
        let mut is_bidi = false;
        let mut is_bidi_valid = true;
        for (index, label) in mapped.split('.').enumerate() {
            if label.is_empty() {
                // The root's label may be empty: "example.com.".
                if index == 0 || index < last {
                    errors |= IDNA_ERROR_EMPTY_LABEL;
                }
                labels.push(String::new());
                continue;
            }
            let label = self.label(label, &mut is_bidi, &mut is_bidi_valid);
            errors |= label.errors;
            labels.push(label.text);
        }
        if self.has(IDNA_CHECK_BIDI) && errors & SEVERE == 0 && is_bidi && !is_bidi_valid {
            errors |= IDNA_ERROR_BIDI;
        }
        let result = labels.join(".");
        if self.function == Function::ToAscii
            && result.is_ascii()
            && result.strip_suffix('.').unwrap_or(&result).len() > MAX_DOMAIN
        {
            errors |= IDNA_ERROR_DOMAIN_NAME_TOO_LONG;
        }
        IdnaInfo {
            result,
            is_transitional_different: domain.contains(is_deviation),
            errors,
        }
    }

    /// The mapping and NFC; `U+FFFD` for what is not allowed.
    fn map(self, text: &str) -> String {
        let is_transitional = self.is_transitional();
        let deviations = text.chars().flat_map(move |c| {
            let (first, second) = match c {
                // Unicode 15.1 changed this to "ß".
                '\u{1E9E}' => (Some('s'), Some('s')),
                'ß' if is_transitional => (Some('s'), Some('s')),
                'ς' if is_transitional => (Some('σ'), None),
                '\u{200C}' | '\u{200D}' if is_transitional => (None, None),
                c => (Some(c), None),
            };
            first.into_iter().chain(second)
        });
        MAPPER.map_normalize(deviations).collect()
    }

    /// Whether the domain is plain ASCII labels followed by characters that
    /// map to nothing ("a.\u{AD}"). ICU converts plain ASCII labels on
    /// their own, so it sees an empty domain after them, where it takes
    /// "ü.\u{AD}" for "ü." with the root's label.
    fn ends_in_ignored(self, domain: &str) -> bool {
        let ascii = domain.find(|c: char| !c.is_ascii()).unwrap_or(domain.len());
        let Some(dot) = domain[..ascii].rfind('.') else {
            return false;
        };
        let (labels, rest) = (&domain[..dot], &domain[dot + 1..]);
        !rest.is_empty()
            && labels
                .split('.')
                .all(|label| !has_hyphens_3_4(label) && !label.contains(|c| self.is_denied(c)))
            && self.map(rest).is_empty()
    }

    /// Whether [`IDNA_USE_STD3_RULES`] denies an allowed character. `≠`,
    /// `≮` and `≯` are denied for the ASCII characters they decompose to,
    /// as Unicode had it up to version 15.0.
    const fn is_denied(self, c: char) -> bool {
        self.has(IDNA_USE_STD3_RULES)
            && match c {
                '-' | '.' | '0'..='9' | 'a'..='z' | 'A'..='Z' => false,
                '≠' | '≮' | '≯' => true,
                c => c.is_ascii(),
            }
    }

    fn replace_denied(self, label: &str) -> String {
        label.replace(|c| self.is_denied(c), "\u{FFFD}")
    }

    fn label(self, mapped: &str, is_bidi: &mut bool, is_bidi_valid: &mut bool) -> Label {
        let mut errors = 0;
        let decoded = match mapped.strip_prefix(ACE_PREFIX).map(|_| decode(mapped)) {
            Some(Ok(decoded)) => Some(decoded),
            Some(Err(error)) => return self.undecoded(mapped, error),
            None => None,
        };
        let label = decoded.as_deref().unwrap_or(mapped);
        if has_hyphens_3_4(label) {
            errors |= IDNA_ERROR_HYPHEN_3_4;
        }
        if label.starts_with('-') {
            errors |= IDNA_ERROR_LEADING_HYPHEN;
        }
        if label.ends_with('-') {
            errors |= IDNA_ERROR_TRAILING_HYPHEN;
        }
        let mut text = self.replace_denied(label);
        if text.contains('\u{FFFD}') {
            errors |= IDNA_ERROR_DISALLOWED;
        }
        if let Some(first) = label.chars().next()
            && GeneralCategoryGroup::Mark.contains(CATEGORY.get(first))
        {
            errors |= IDNA_ERROR_LEADING_COMBINING_MARK;
            text.replace_range(..first.len_utf8(), "\u{FFFD}");
        }
        if errors & SEVERE != 0 {
            // It stays as it is, even for idn_to_ascii().
            return if decoded.is_some() {
                self.undecoded(mapped, errors | IDNA_ERROR_INVALID_ACE_LABEL)
            } else {
                Label { text, errors }
            };
        }

        let characters: Vec<char> = text.chars().collect();
        let bidi = bidi(&characters);
        *is_bidi |= bidi.direction == Direction::RightToLeft;
        *is_bidi_valid &= bidi.is_valid;
        if self.has(IDNA_CHECK_CONTEXTJ) && !are_joiners_valid(&characters) {
            errors |= IDNA_ERROR_CONTEXTJ;
        }
        if self.has(IDNA_CHECK_CONTEXTO) {
            errors |= context_errors(&characters);
        }
        if self.function == Function::ToAscii {
            if decoded.is_some() {
                mapped.clone_into(&mut text);
            } else if !text.is_ascii() {
                match punycode::encode(&characters) {
                    Some(encoded) => text = format!("{ACE_PREFIX}{encoded}"),
                    // Only a label of millions of characters overflows.
                    None => errors |= IDNA_ERROR_LABEL_TOO_LONG,
                }
            }
            if text.len() > MAX_LABEL {
                errors |= IDNA_ERROR_LABEL_TOO_LONG;
            }
        }
        Label { text, errors }
    }

    /// An `xn--` label with an error: not decoded, and marked with a
    /// `U+FFFD`, unless characters that cannot be in such a label show it.
    fn undecoded(self, label: &str, errors: i64) -> Label {
        let is_plain = label.chars().all(|c| c == '-' || c.is_ascii_alphanumeric());
        Label {
            text: if is_plain {
                format!("{label}\u{FFFD}")
            } else {
                self.replace_denied(label)
            },
            errors,
        }
    }
}

/// The four characters that transitional processing maps and the other
/// keeps.
const fn is_deviation(c: char) -> bool {
    matches!(c, 'ß' | 'ς' | '\u{200C}' | '\u{200D}')
}

fn has_hyphens_3_4(label: &str) -> bool {
    let mut characters = label.chars().skip(2);
    characters.next() == Some('-') && characters.next() == Some('-')
}

/// The label that an `xn--` label is written for, or the error flag.
fn decode(label: &str) -> Result<String, i64> {
    let encoded = &label[ACE_PREFIX.len()..];
    if !label.is_ascii() || encoded == "-" {
        return Err(IDNA_ERROR_PUNYCODE);
    }
    if encoded.is_empty() || encoded.ends_with('-') {
        return Err(IDNA_ERROR_INVALID_ACE_LABEL);
    }
    let decoded = punycode::decode_to_string(encoded).ok_or(IDNA_ERROR_PUNYCODE)?;
    // The mapping must leave it as it is.
    let is_valid = !decoded.is_ascii()
        && !decoded.contains('\u{FFFD}')
        && MAPPER
            .normalize_validate(decoded.chars())
            .eq(decoded.chars());
    if is_valid {
        Ok(decoded)
    } else {
        Err(IDNA_ERROR_INVALID_ACE_LABEL)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    LeftToRight,
    /// With a right-to-left letter or an Arabic digit.
    RightToLeft,
}

struct Bidi {
    direction: Direction,
    /// RFC 5893, section 2.
    is_valid: bool,
}

fn bidi(label: &[char]) -> Bidi {
    const L: BidiClass = BidiClass::LeftToRight;
    const R: BidiClass = BidiClass::RightToLeft;
    const AL: BidiClass = BidiClass::ArabicLetter;
    const AN: BidiClass = BidiClass::ArabicNumber;
    const EN: BidiClass = BidiClass::EuropeanNumber;
    const NSM: BidiClass = BidiClass::NonspacingMark;

    let classes: Vec<BidiClass> = label.iter().map(|&c| BIDI_CLASS.get(c)).collect();
    let has = |class| classes.contains(&class);
    let first = classes.first().copied().unwrap_or(L);
    let last = classes
        .iter()
        .rfind(|&&class| class != NSM)
        .copied()
        .unwrap_or(first);
    let is_neutral = |class| {
        [
            EN,
            NSM,
            BidiClass::EuropeanSeparator,
            BidiClass::CommonSeparator,
            BidiClass::EuropeanTerminator,
            BidiClass::OtherNeutral,
            BidiClass::BoundaryNeutral,
        ]
        .contains(&class)
    };
    let all_in = |allowed: &[BidiClass]| {
        classes
            .iter()
            .all(|class| is_neutral(*class) || allowed.contains(class))
    };
    Bidi {
        direction: if has(R) || has(AL) || has(AN) {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        },
        is_valid: if first == L {
            [L, EN].contains(&last) && all_in(&[L])
        } else {
            [R, AL].contains(&first)
                && [R, AL, EN, AN].contains(&last)
                && all_in(&[R, AL, AN])
                && !(has(EN) && has(AN))
        },
    }
}

/// RFC 5892, A.1 and A.2: a joiner follows a virama, or a non-joiner stands
/// between letters that would join.
fn are_joiners_valid(label: &[char]) -> bool {
    let joining = |c: &char| JOINING_TYPE.get(*c);
    let is_not_transparent = |class: &JoiningType| *class != JoiningType::Transparent;
    label.iter().enumerate().all(|(index, &c)| {
        if !matches!(c, '\u{200C}' | '\u{200D}') {
            return true;
        }
        let (before, after) = (&label[..index], &label[index + 1..]);
        if before.last().is_some_and(|&c| MAPPER.is_virama(c)) {
            return true;
        }
        c == '\u{200C}'
            && before
                .iter()
                .rev()
                .map(joining)
                .find(is_not_transparent)
                .is_some_and(|class| {
                    [JoiningType::LeftJoining, JoiningType::DualJoining].contains(&class)
                })
            && after
                .iter()
                .map(joining)
                .find(is_not_transparent)
                .is_some_and(|class| {
                    [JoiningType::RightJoining, JoiningType::DualJoining].contains(&class)
                })
    })
}

/// RFC 5892, A.3 to A.9.
fn context_errors(label: &[char]) -> i64 {
    let mut errors = 0;
    let has_digit = |first, last| label.iter().any(|c| (first..=last).contains(c));
    if has_digit('\u{660}', '\u{669}') && has_digit('\u{6F0}', '\u{6F9}') {
        errors |= IDNA_ERROR_CONTEXTO_DIGITS;
    }
    let is_misplaced = label.iter().enumerate().any(|(index, c)| {
        let before = index.checked_sub(1).and_then(|index| label.get(index));
        let after = label.get(index + 1);
        let is_of = |c: Option<&char>, script| c.is_some_and(|&c| SCRIPT.get(c) == script);
        match c {
            '\u{B7}' => before != Some(&'l') || after != Some(&'l'),
            '\u{375}' => !is_of(after, Script::Greek),
            '\u{5F3}' | '\u{5F4}' => !is_of(before, Script::Hebrew),
            '\u{30FB}' => !label.iter().any(|&c| {
                [Script::Hiragana, Script::Katakana, Script::Han].contains(&SCRIPT.get(c))
            }),
            _ => false,
        }
    });
    if is_misplaced {
        errors |= IDNA_ERROR_CONTEXTO_PUNCTUATION;
    }
    errors
}
