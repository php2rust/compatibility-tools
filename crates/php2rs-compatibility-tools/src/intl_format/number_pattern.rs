//! ICU's decimal format patterns (`#,##0.00 ¤`): what a pattern sets, as
//! ICU 78.3 reads it, the settings `NumberFormatter::setAttribute()`
//! changes, and the pattern `getPattern()` writes for them. The syntax is
//! UTS #35's (Number Format Patterns); what it leaves open is as recorded
//! from PHP (`tests/intl_format/data/number_patterns.json`).
//!
//! Upstream: none (PHP's ext/intl)

use std::iter::Peekable;
use std::str::Chars;

use crate::intl_format::Error;
use crate::intl_format::message_pattern::Status;

/// A piece of a prefix or a suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    /// Written as it is.
    Literal(char),
    /// `%`: the percent sign.
    Percent,
    /// `‰`: the per mille sign.
    Permill,
    /// `-`: the minus sign.
    Minus,
    /// `+`: the plus sign.
    Plus,
    /// `~`: the approximately sign.
    Approximately,
    /// `¤`, `¤¤`, ...: the currency symbol, ISO code, plural name.
    Currency(usize),
}

/// What a pattern and the attributes set, ICU's `DecimalFormatProperties`
/// (-1 is unset).
#[derive(Debug, Clone, PartialEq)]
#[expect(clippy::struct_excessive_bools, reason = "ICU's properties")]
pub struct Properties {
    pub min_int: i32,
    pub max_int: i32,
    pub min_frac: i32,
    pub max_frac: i32,
    pub min_sig: i32,
    pub max_sig: i32,
    pub grouping_size: i32,
    pub secondary_grouping_size: i32,
    pub grouping_used: bool,
    pub decimal_always_shown: bool,
    /// The currency sign is the decimal separator (`0¤00`).
    pub currency_as_decimal: bool,
    /// The power of ten the number is multiplied by (2 for `%`).
    pub magnitude_multiplier: i32,
    pub multiplier: i32,
    pub rounding_increment: f64,
    pub rounding_mode: i32,
    pub format_width: i32,
    pub pad: char,
    pub pad_position: Option<i32>,
    /// The digits an exponent has at least; -1 without one.
    pub min_exponent: i32,
    /// Whether a plus sign is written before an exponent (`E+0`).
    pub exponent_plus: bool,
}

/// A prefix or a suffix of a pattern.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Affix {
    /// As the pattern writes it, with its quotes.
    pub text: String,
    pub tokens: Vec<Token>,
}

/// A parsed pattern.
#[derive(Debug, Clone)]
pub struct Pattern {
    pub positive_prefix: Affix,
    pub positive_suffix: Affix,
    /// The prefix and suffix of the negative subpattern, if there is one.
    pub negative: Option<(Affix, Affix)>,
    pub properties: Properties,
}

/// Why a pattern is not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternError {
    /// ICU's error.
    Icu(Status),
    /// ICU reads the pattern, this port does not.
    Unsupported(String),
}

const UNEXPECTED_TOKEN: PatternError = PatternError::Icu(Status::UNEXPECTED_TOKEN);
const MALFORMED_EXPONENT: PatternError = PatternError::Icu(Status::MALFORMED_EXPONENTIAL_PATTERN);
const MULTIPLE_PADS: PatternError = PatternError::Icu(Status::MULTIPLE_PAD_SPECIFIERS);
const SYNTAX_ERROR: PatternError = PatternError::Icu(Status::PATTERN_SYNTAX);
const UNQUOTED_SPECIAL: PatternError = PatternError::Icu(Status::UNQUOTED_SPECIAL);

impl From<PatternError> for Error {
    /// For a pattern a formatter is made with.
    fn from(error: PatternError) -> Self {
        match error {
            PatternError::Icu(..) => Self::IntlException("Constructor failed".to_owned()),
            PatternError::Unsupported(what) => Self::Unsupported(what),
        }
    }
}

/// What one subpattern has.
#[derive(Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "ICU's pattern info")]
struct Subpattern {
    prefix: Affix,
    suffix: Affix,
    /// The digit counts of the groups, the last one is the units'.
    groups: Vec<i32>,
    integer_numerals: i32,
    integer_total: i32,
    integer_at_signs: i32,
    integer_trailing_hashes: i32,
    fraction_numerals: i32,
    fraction_total: i32,
    fraction_hashes: i32,
    /// The digits of the number in the pattern (`0.25`), its rounding
    /// increment, without leading zeros.
    increment: String,
    has_decimal: bool,
    currency_as_decimal: bool,
    exponent_zeros: i32,
    exponent_plus: bool,
    /// The characters of the pattern without the prefix and the suffix.
    width: i32,
    has_percent: bool,
    has_permill: bool,
    has_currency: bool,
    padding: Option<(char, i32)>,
}

impl Subpattern {
    fn increment_digit(&mut self, digit: char) {
        if digit != '0' || !self.increment.is_empty() {
            self.increment.push(digit);
        }
    }

    /// The increment numbers are rounded to; 0 without one.
    fn rounding_increment(&self) -> f64 {
        if self.increment.is_empty() {
            return 0.0;
        }
        format!("{}e-{}", self.increment, self.fraction_numerals)
            .parse()
            .unwrap_or(0.0)
    }

    /// The width numbers are padded to: that of the pattern.
    fn format_width(&self) -> i32 {
        let affixes = self.prefix.tokens.iter().chain(&self.suffix.tokens);
        self.width
            + affixes
                .map(|token| match token {
                    Token::Currency(count) => i32::try_from(*count).unwrap_or(i32::MAX),
                    _ => 1,
                })
                .sum::<i32>()
    }
}

struct Parser<'a> {
    pattern: &'a str,
    chars: Peekable<Chars<'a>>,
}

impl Parser<'_> {
    fn padding(&mut self, sub: &mut Subpattern, position: i32) -> Result<(), PatternError> {
        if self.chars.next_if_eq(&'*').is_none() {
            return Ok(());
        }
        if sub.padding.is_some() {
            return Err(MULTIPLE_PADS);
        }
        let mut pad = self.chars.next().ok_or(SYNTAX_ERROR)?;
        if pad == '\'' {
            let mut quoted = String::new();
            loop {
                match self.chars.next().ok_or(SYNTAX_ERROR)? {
                    '\'' => break,
                    c => quoted.push(c),
                }
            }
            let mut chars = quoted.chars();
            // `''` is the quote itself.
            pad = chars.next().unwrap_or('\'');
            if chars.next().is_some() {
                return Err(PatternError::Unsupported(format!(
                    "a padding of several characters in the pattern \"{}\"",
                    self.pattern
                )));
            }
        }
        sub.padding = Some((pad, position));
        Ok(())
    }

    /// Reads a prefix or a suffix, with its text as the pattern has it.
    fn affix(&mut self, sub: &mut Subpattern) -> Result<Affix, PatternError> {
        let start = self.rest();
        let tokens = self.tokens(sub)?;
        let end = self.rest();
        Ok(Affix {
            text: self.pattern[start..end].to_owned(),
            tokens,
        })
    }

    /// Where the rest of the pattern starts, in bytes.
    fn rest(&self) -> usize {
        self.pattern.len() - self.chars.clone().map(char::len_utf8).sum::<usize>()
    }

    fn tokens(&mut self, sub: &mut Subpattern) -> Result<Vec<Token>, PatternError> {
        let mut tokens = Vec::new();
        while let Some(&c) = self.chars.peek() {
            match c {
                '#' | '@' | ';' | '*' | '.' | ',' | '0'..='9' => break,
                '\'' => {
                    self.chars.next();
                    if self.chars.peek() == Some(&'\'') {
                        self.chars.next();
                        tokens.push(Token::Literal('\''));
                        continue;
                    }
                    loop {
                        match self.chars.next() {
                            Some('\'') if self.chars.peek() == Some(&'\'') => {
                                self.chars.next();
                                tokens.push(Token::Literal('\''));
                            }
                            Some('\'') => break,
                            Some(c) => tokens.push(Token::Literal(c)),
                            None => return Err(SYNTAX_ERROR),
                        }
                    }
                }
                '%' => {
                    self.chars.next();
                    sub.has_percent = true;
                    tokens.push(Token::Percent);
                }
                '‰' => {
                    self.chars.next();
                    sub.has_permill = true;
                    tokens.push(Token::Permill);
                }
                '¤' => {
                    let mut count = 0;
                    while self.chars.peek() == Some(&'¤') {
                        self.chars.next();
                        count += 1;
                    }
                    sub.has_currency = true;
                    tokens.push(Token::Currency(count));
                }
                '-' => {
                    self.chars.next();
                    tokens.push(Token::Minus);
                }
                '+' => {
                    self.chars.next();
                    tokens.push(Token::Plus);
                }
                '~' => {
                    self.chars.next();
                    tokens.push(Token::Approximately);
                }
                c => {
                    self.chars.next();
                    tokens.push(Token::Literal(c));
                }
            }
        }
        Ok(tokens)
    }

    /// Reads the integer digits.
    fn integer(&mut self, sub: &mut Subpattern) -> Result<(), PatternError> {
        sub.groups.push(0);
        while let Some(&c) = self.chars.peek() {
            match c {
                ',' => sub.groups.push(0),
                '#' if sub.integer_numerals > 0 => return Err(UNEXPECTED_TOKEN),
                '#' if sub.integer_at_signs > 0 => sub.integer_trailing_hashes += 1,
                '#' => {}
                '@' if sub.integer_numerals > 0 || sub.integer_trailing_hashes > 0 => {
                    return Err(UNEXPECTED_TOKEN);
                }
                '@' => sub.integer_at_signs += 1,
                '0'..='9' if sub.integer_at_signs > 0 => return Err(UNEXPECTED_TOKEN),
                '0'..='9' => {
                    sub.integer_numerals += 1;
                    sub.increment_digit(c);
                }
                _ => break,
            }
            if c != ','
                && let Some(last) = sub.groups.last_mut()
            {
                *last += 1;
                sub.integer_total += 1;
            }
            sub.width += 1;
            self.chars.next();
        }
        // The last two groups have digits, unless there is one before them.
        match sub.groups.as_slice() {
            [.., _, 0] => Err(UNEXPECTED_TOKEN),
            [.., _, 0, _] => Err(SYNTAX_ERROR),
            _ => Ok(()),
        }
    }

    /// Reads the digits, the separators and the exponent.
    fn format(&mut self, sub: &mut Subpattern) -> Result<(), PatternError> {
        self.integer(sub)?;
        let rest = &self.pattern[self.rest()..];
        if let Some(rest) = rest.strip_prefix('¤')
            && rest.starts_with(|c: char| c == '#' || c.is_ascii_digit())
        {
            sub.has_currency = true;
            sub.currency_as_decimal = true;
        }
        if sub.currency_as_decimal || self.chars.peek() == Some(&'.') {
            self.chars.next();
            sub.has_decimal = true;
            sub.width += 1;
            while let Some(&c) = self.chars.peek() {
                match c {
                    '#' => sub.fraction_hashes += 1,
                    '0'..='9' if sub.fraction_hashes > 0 => return Err(UNEXPECTED_TOKEN),
                    '0'..='9' => {
                        sub.fraction_numerals += 1;
                        sub.increment_digit(c);
                    }
                    _ => break,
                }
                sub.fraction_total += 1;
                sub.width += 1;
                self.chars.next();
            }
        }
        if self.chars.next_if_eq(&'E').is_some() {
            if sub.groups.len() > 1 {
                return Err(MALFORMED_EXPONENT);
            }
            sub.width += 1;
            if self.chars.next_if_eq(&'+').is_some() {
                sub.exponent_plus = true;
                sub.width += 1;
            }
            while self.chars.next_if_eq(&'0').is_some() {
                sub.exponent_zeros += 1;
                sub.width += 1;
            }
        }
        Ok(())
    }

    fn subpattern(&mut self) -> Result<Subpattern, PatternError> {
        let mut sub = Subpattern::default();
        self.padding(&mut sub, PAD_BEFORE_PREFIX)?;
        sub.prefix = self.affix(&mut sub)?;
        self.padding(&mut sub, PAD_AFTER_PREFIX)?;
        self.format(&mut sub)?;
        self.padding(&mut sub, PAD_BEFORE_SUFFIX)?;
        sub.suffix = self.affix(&mut sub)?;
        self.padding(&mut sub, PAD_AFTER_SUFFIX)?;
        Ok(sub)
    }
}

const PAD_BEFORE_PREFIX: i32 = 0;
const PAD_AFTER_PREFIX: i32 = 1;
const PAD_BEFORE_SUFFIX: i32 = 2;
const PAD_AFTER_SUFFIX: i32 = 3;

/// Parses the pattern of a style: a pattern with a currency sign leaves
/// the fraction digits to the currency.
pub fn parse_style(pattern: &str) -> Result<Pattern, PatternError> {
    let mut pattern = parse(pattern)?;
    if pattern.has_currency() {
        let p = &mut pattern.properties;
        (p.min_frac, p.max_frac, p.rounding_increment) = (-1, -1, 0.0);
    }
    Ok(pattern)
}

/// Parses a pattern as `setPattern()` does.
pub fn parse(pattern: &str) -> Result<Pattern, PatternError> {
    let mut parser = Parser {
        pattern,
        chars: pattern.chars().peekable(),
    };
    if pattern.is_empty() {
        return Ok(Pattern {
            positive_prefix: Affix::default(),
            positive_suffix: Affix::default(),
            negative: None,
            properties: Properties::default(),
        });
    }
    let positive = parser.subpattern()?;
    let negative = match parser.chars.next_if_eq(&';') {
        // Nothing after the semicolon is no negative subpattern.
        Some(_) if parser.chars.peek().is_some() => Some(parser.subpattern()?),
        _ => None,
    };
    if parser.chars.peek().is_some() {
        return Err(UNQUOTED_SPECIAL);
    }
    Ok(Pattern {
        properties: properties(&positive),
        positive_prefix: positive.prefix,
        positive_suffix: positive.suffix,
        negative: negative.map(|n| (n.prefix, n.suffix)),
    })
}

/// What the positive subpattern sets.
fn properties(p: &Subpattern) -> Properties {
    let (mut min_int, min_frac) = if p.integer_total == 0 && p.fraction_total > 0 {
        (0, p.fraction_numerals.max(1))
    } else if p.integer_numerals == 0 && p.fraction_numerals == 0 {
        (1, 0)
    } else {
        (p.integer_numerals, p.fraction_numerals)
    };
    let mut max_int = -1;
    let has_exponent = p.exponent_zeros > 0;
    if has_exponent {
        (min_int, max_int) = if p.integer_at_signs > 0 {
            (1, -1)
        } else {
            (p.integer_numerals, p.integer_total)
        };
    }
    let (min_frac, max_frac, min_sig, max_sig) = if p.integer_at_signs > 0 {
        (
            -1,
            -1,
            p.integer_at_signs,
            p.integer_at_signs + p.integer_trailing_hashes,
        )
    } else {
        (min_frac, p.fraction_total, -1, -1)
    };
    let (grouping_size, secondary_grouping_size) = match p.groups.as_slice() {
        [.., _, secondary, primary] => (*primary, *secondary),
        [_, primary] => (*primary, -1),
        _ => (-1, -1),
    };
    Properties {
        min_int,
        max_int,
        min_frac,
        max_frac,
        min_sig,
        max_sig,
        grouping_size,
        secondary_grouping_size,
        grouping_used: p.groups.len() > 1,
        decimal_always_shown: p.has_decimal && p.fraction_total == 0,
        currency_as_decimal: p.currency_as_decimal,
        magnitude_multiplier: if p.has_percent {
            2
        } else if p.has_permill {
            3
        } else {
            0
        },
        rounding_increment: if p.integer_at_signs > 0 {
            0.0
        } else {
            p.rounding_increment()
        },
        format_width: p.padding.map_or(-1, |_| p.format_width()),
        pad: p.padding.map_or(' ', |(pad, _)| pad),
        pad_position: p.padding.map(|(_, position)| position),
        min_exponent: if has_exponent { p.exponent_zeros } else { -1 },
        exponent_plus: has_exponent && p.exponent_plus,
        ..Properties::default()
    }
}

impl Default for Properties {
    fn default() -> Self {
        Self {
            min_int: -1,
            max_int: -1,
            min_frac: -1,
            max_frac: -1,
            min_sig: -1,
            max_sig: -1,
            grouping_size: -1,
            secondary_grouping_size: -1,
            grouping_used: true,
            decimal_always_shown: false,
            currency_as_decimal: false,
            magnitude_multiplier: 0,
            multiplier: 1,
            rounding_increment: 0.0,
            rounding_mode: 4,
            format_width: -1,
            pad: ' ',
            pad_position: None,
            min_exponent: -1,
            exponent_plus: false,
        }
    }
}

impl Pattern {
    /// Whether the pattern has a currency sign.
    pub fn has_currency(&self) -> bool {
        let negative = self.negative.iter().flat_map(|(p, s)| [p, s]);
        [&self.positive_prefix, &self.positive_suffix]
            .into_iter()
            .chain(negative)
            .flat_map(|affix| &affix.tokens)
            .any(|token| matches!(token, Token::Currency(_)))
            || self.properties.currency_as_decimal
    }
}

/// The text of a prefix or a suffix that is written as it is.
pub fn quote(text: &str) -> String {
    let mut out = String::new();
    let mut is_quoted = false;
    for c in text.chars() {
        let is_sign = matches!(c, '-' | '+' | '%' | '‰' | '¤');
        if c == '\'' {
            out.push_str("''");
            continue;
        }
        if is_sign != is_quoted {
            out.push('\'');
            is_quoted = is_sign;
        }
        out.push(c);
    }
    if is_quoted {
        out.push('\'');
    }
    out
}

/// The digits of a pattern: `#,##0.00#`, `0.###E0`.
fn write_number(p: &Properties, rounds: bool) -> String {
    let (mut primary, mut secondary) = (p.grouping_size.max(0), p.secondary_grouping_size.max(0));
    if !p.grouping_used {
        (primary, secondary) = (0, 0);
    }
    let (min_int, min_frac) = (p.min_int.max(0), p.min_frac.max(0));
    // The digits that are not `#`, and the magnitude of the last one.
    let mut digits = String::new();
    let mut scale = 0;
    if p.max_sig != -1 {
        digits.extend((0..p.min_sig).map(|_| '@'));
        digits.extend((p.min_sig.max(0)..p.max_sig).map(|_| '#'));
    } else if rounds {
        let increment = p.rounding_increment.to_string();
        let (int, frac) = increment.split_once('.').unwrap_or((&increment, ""));
        scale = -length(frac);
        digits.push_str(format!("{int}{frac}").trim_start_matches('0'));
    }
    let missing = min_int - scale - length(&digits);
    digits.insert_str(0, &"0".repeat(usize::try_from(missing).unwrap_or(0)));
    while -scale < min_frac {
        digits.push('0');
        scale -= 1;
    }
    let digits: Vec<char> = digits.chars().collect();
    let high = length_of(digits.len()) + scale;
    // Two groups of the same size are shown as one.
    let groups = if primary == secondary {
        primary
    } else {
        primary + secondary
    };
    let first = p.max_int.max(high).max(groups + 1) - 1;
    let last = if p.max_frac < 0 {
        scale
    } else {
        scale.min(-p.max_frac)
    };
    let mut out = String::new();
    for magnitude in (last..=first).rev() {
        let digit = usize::try_from(high - magnitude - 1)
            .ok()
            .and_then(|index| digits.get(index));
        out.push(*digit.unwrap_or(&'#'));
        if magnitude == 0 && (p.decimal_always_shown || last < 0) {
            out.push(if p.currency_as_decimal { '¤' } else { '.' });
        }
        let is_group_end = magnitude > 0
            && (magnitude == primary
                || magnitude > primary && secondary > 0 && (magnitude - primary) % secondary == 0);
        if is_group_end {
            out.push(',');
        }
    }
    if p.min_exponent != -1 {
        out.push_str(if p.exponent_plus { "E+" } else { "E" });
        out.push_str(&"0".repeat(usize::try_from(p.min_exponent).unwrap_or(0)));
    }
    out
}

fn length(text: &str) -> i32 {
    length_of(text.chars().count())
}

fn length_of(count: usize) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// Writes a pattern for the settings and the four affixes (their pattern
/// texts, the negative prefix with its sign).
pub fn write(p: &Properties, affixes: [&str; 4], rounds: bool) -> String {
    let [prefix, suffix, negative_prefix, negative_suffix] = affixes;
    let mut number = write_number(p, rounds);
    let mut out = String::new();
    let pad = p
        .pad_position
        .filter(|_| p.format_width > 0)
        .map(|position| {
            // The width of the pattern is the width numbers are padded to.
            let missing = p.format_width - length(prefix) - length(&number) - length(suffix);
            number.insert_str(0, &"#".repeat(usize::try_from(missing).unwrap_or(0)));
            let pad = if p.pad == '\'' {
                "*''".to_owned()
            } else {
                format!("*{}", p.pad)
            };
            (position, pad)
        });
    let padding = |out: &mut String, place: i32| {
        if let Some((position, pad)) = &pad
            && *position == place
        {
            out.push_str(pad);
        }
    };
    padding(&mut out, PAD_BEFORE_PREFIX);
    out.push_str(prefix);
    padding(&mut out, PAD_AFTER_PREFIX);
    out.push_str(&number);
    padding(&mut out, PAD_BEFORE_SUFFIX);
    out.push_str(suffix);
    padding(&mut out, PAD_AFTER_SUFFIX);
    let is_plain = negative_prefix.strip_prefix('-') == Some(prefix) && negative_suffix == suffix;
    if !is_plain {
        out.push(';');
        out.push_str(negative_prefix);
        out.push_str(&number);
        out.push_str(negative_suffix);
    }
    out
}
