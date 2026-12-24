//! ICU's decimal format patterns (`#,##0.00 ¤`): what a pattern sets, as
//! ICU 78.3 reads it, and the settings `NumberFormatter::setAttribute()`
//! changes.
//!
//! Upstream: none (PHP's ext/intl)

use std::iter::Peekable;
use std::str::Chars;

use crate::intl_format::Error;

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
    /// The power of ten the number is multiplied by (2 for `%`).
    pub magnitude_multiplier: i32,
    pub multiplier: i32,
    pub rounding_increment: f64,
    pub rounding_mode: i32,
    pub format_width: i32,
    pub pad: char,
    pub pad_position: Option<i32>,
}

/// A parsed pattern.
#[derive(Debug, Clone)]
pub struct Pattern {
    pub positive_prefix: Vec<Token>,
    pub positive_suffix: Vec<Token>,
    /// The prefix and suffix of the negative subpattern, if there is one.
    pub negative: Option<(Vec<Token>, Vec<Token>)>,
    pub properties: Properties,
}

/// What one subpattern has.
#[derive(Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "ICU's pattern info")]
struct Subpattern {
    prefix: Vec<Token>,
    suffix: Vec<Token>,
    /// The digit counts of the groups, the last one is the units'.
    groups: Vec<i32>,
    integer_numerals: i32,
    integer_total: i32,
    integer_at_signs: i32,
    integer_trailing_hashes: i32,
    fraction_numerals: i32,
    fraction_total: i32,
    has_decimal: bool,
    has_percent: bool,
    has_permill: bool,
    has_currency: bool,
    padding: Option<(char, i32)>,
}

struct Parser<'a> {
    pattern: &'a str,
    chars: Peekable<Chars<'a>>,
}

impl Parser<'_> {
    fn unsupported(&self, what: &str) -> Error {
        Error::Unsupported(format!("{what} in the pattern \"{}\"", self.pattern))
    }

    fn padding(&mut self, sub: &mut Subpattern, position: i32) -> Result<(), Error> {
        if self.chars.peek() != Some(&'*') {
            return Ok(());
        }
        self.chars.next();
        let pad = match self.chars.next() {
            Some('\'') => return Err(self.unsupported("a quoted padding character")),
            Some(c) => c,
            None => return Err(self.unsupported("a padding character missing")),
        };
        sub.padding = Some((pad, position));
        Ok(())
    }

    fn affix(&mut self, sub: &mut Subpattern) -> Result<Vec<Token>, Error> {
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
                            None => return Err(self.unsupported("an unterminated quote")),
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

    fn format(&mut self, sub: &mut Subpattern) -> Result<(), Error> {
        sub.groups.push(0);
        while let Some(&c) = self.chars.peek() {
            match c {
                ',' => sub.groups.push(0),
                '#' => {
                    if sub.integer_at_signs > 0 {
                        sub.integer_trailing_hashes += 1;
                    }
                    sub.integer_total += 1;
                }
                '@' => {
                    sub.integer_at_signs += 1;
                    sub.integer_total += 1;
                }
                '0' => {
                    sub.integer_numerals += 1;
                    sub.integer_total += 1;
                }
                '1'..='9' => return Err(self.unsupported("a rounding increment")),
                _ => break,
            }
            if c != ','
                && let Some(last) = sub.groups.last_mut()
            {
                *last += 1;
            }
            self.chars.next();
        }
        if self.chars.peek() == Some(&'.') {
            self.chars.next();
            sub.has_decimal = true;
            while let Some(&c) = self.chars.peek() {
                match c {
                    '#' => sub.fraction_total += 1,
                    '0' => {
                        sub.fraction_numerals += 1;
                        sub.fraction_total += 1;
                    }
                    '1'..='9' => return Err(self.unsupported("a rounding increment")),
                    _ => break,
                }
                self.chars.next();
            }
        }
        if self.chars.peek() == Some(&'E') {
            return Err(self.unsupported("scientific notation"));
        }
        Ok(())
    }

    fn subpattern(&mut self) -> Result<Subpattern, Error> {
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

/// Parses a pattern as ICU's `DecimalFormat` constructor does: a pattern
/// with a currency sign leaves the fraction digits to the currency.
pub fn parse(pattern: &str) -> Result<Pattern, Error> {
    let mut parser = Parser {
        pattern,
        chars: pattern.chars().peekable(),
    };
    let positive = parser.subpattern()?;
    let negative = if parser.chars.peek() == Some(&';') {
        parser.chars.next();
        Some(parser.subpattern()?)
    } else {
        None
    };
    if parser.chars.peek().is_some() {
        return Err(parser.unsupported("text after the number"));
    }
    if positive.padding.is_some() || negative.as_ref().is_some_and(|n| n.padding.is_some()) {
        return Err(parser.unsupported("padding"));
    }
    let p = &positive;
    let len = p.groups.len();
    let grouping1 = p.groups.last().copied().unwrap_or(0);
    let grouping2 = (len >= 2).then(|| p.groups[len - 2]);
    let grouping3 = len >= 3;
    let (min_int, min_frac) = if p.integer_total == 0 && p.fraction_total > 0 {
        (0, p.fraction_numerals.max(1))
    } else if p.integer_numerals == 0 && p.fraction_numerals == 0 {
        (1, 0)
    } else {
        (p.integer_numerals, p.fraction_numerals)
    };
    let (min_frac, max_frac, min_sig, max_sig) = if p.integer_at_signs > 0 {
        (
            -1,
            -1,
            p.integer_at_signs,
            p.integer_at_signs + p.integer_trailing_hashes,
        )
    } else if p.has_currency {
        (-1, -1, -1, -1)
    } else {
        (min_frac, p.fraction_total, -1, -1)
    };
    let properties = Properties {
        min_int,
        max_int: -1,
        min_frac,
        max_frac,
        min_sig,
        max_sig,
        grouping_size: if grouping2.is_some() { grouping1 } else { -1 },
        secondary_grouping_size: match grouping2 {
            Some(g) if grouping3 => g,
            _ => -1,
        },
        grouping_used: grouping2.is_some(),
        decimal_always_shown: p.has_decimal && p.fraction_total == 0,
        magnitude_multiplier: if p.has_percent {
            2
        } else if p.has_permill {
            3
        } else {
            0
        },
        multiplier: 1,
        rounding_increment: 0.0,
        rounding_mode: 4,
        format_width: -1,
        pad: ' ',
        pad_position: None,
    };
    Ok(Pattern {
        positive_prefix: positive.prefix,
        positive_suffix: positive.suffix,
        negative: negative.map(|n| (n.prefix, n.suffix)),
        properties,
    })
}
