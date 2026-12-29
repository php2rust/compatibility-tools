//! ICU's `MessagePattern`: the parts of a `MessageFormat` pattern
//! (literal text, arguments, their types and styles, the selectors and
//! sub-messages of `plural`, `select` and `choice`), with ICU's default
//! apostrophe mode (`DOUBLE_OPTIONAL`: an apostrophe quotes only before
//! `{`, `}`, `|` in a choice and `#` in a plural; `''` is one apostrophe).
//!
//! Indexes are UTF-16 code units, as in ICU and its parse errors.
//!
//! Upstream: none (PHP's ext/intl)

use icu_properties::props::{PatternSyntax, PatternWhiteSpace};
use icu_properties::{CodePointSetData, CodePointSetDataBorrowed};

/// The largest argument number and nesting level (ICU's
/// `Part::MAX_VALUE`).
const MAX_VALUE: i32 = 0x7fff;
/// The longest name, selector or style (ICU's `Part::MAX_LENGTH`).
const MAX_LENGTH: usize = 0xffff;

/// An ICU error code with its name (`u_errorName()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub code: i32,
    pub name: &'static str,
}

impl Status {
    pub const ILLEGAL_ARGUMENT: Self = Self::new(1, "U_ILLEGAL_ARGUMENT_ERROR");
    pub const INTERNAL_PROGRAM: Self = Self::new(5, "U_INTERNAL_PROGRAM_ERROR");
    pub const INDEX_OUTOFBOUNDS: Self = Self::new(8, "U_INDEX_OUTOFBOUNDS_ERROR");
    pub const UNQUOTED_SPECIAL: Self = Self::new(65_555, "U_UNQUOTED_SPECIAL");
    pub const UNEXPECTED_TOKEN: Self = Self::new(65_792, "U_UNEXPECTED_TOKEN");
    pub const MALFORMED_EXPONENTIAL_PATTERN: Self =
        Self::new(65_795, "U_MALFORMED_EXPONENTIAL_PATTERN");
    pub const MULTIPLE_PAD_SPECIFIERS: Self = Self::new(65_798, "U_MULTIPLE_PAD_SPECIFIERS");
    pub const PATTERN_SYNTAX: Self = Self::new(65_799, "U_PATTERN_SYNTAX_ERROR");
    pub const UNMATCHED_BRACES: Self = Self::new(65_801, "U_UNMATCHED_BRACES");
    pub const ARGUMENT_TYPE_MISMATCH: Self = Self::new(65_804, "U_ARGUMENT_TYPE_MISMATCH");
    pub const DEFAULT_KEYWORD_MISSING: Self = Self::new(65_807, "U_DEFAULT_KEYWORD_MISSING");

    const fn new(code: i32, name: &'static str) -> Self {
        Self { code, name }
    }
}

/// Why a pattern does not parse: the status and ICU's `UParseError`
/// (the offset and up to 15 code units before and after it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub status: Status,
    pub offset: usize,
    pub pre_context: String,
    pub post_context: String,
}

/// A part's type (`UMessagePatternPartType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartType {
    MsgStart,
    MsgLimit,
    SkipSyntax,
    InsertChar,
    ReplaceNumber,
    ArgStart,
    ArgLimit,
    ArgNumber,
    ArgName,
    ArgType,
    ArgStyle,
    ArgSelector,
    ArgInt,
    ArgDouble,
}

/// An argument's type (`UMessagePatternArgType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgType {
    None,
    Simple,
    Choice,
    Plural,
    Select,
    SelectOrdinal,
}

impl ArgType {
    /// `UMSGPAT_ARG_TYPE_HAS_PLURAL_STYLE`.
    pub const fn has_plural_style(self) -> bool {
        matches!(self, Self::Plural | Self::SelectOrdinal)
    }
}

/// One part of a pattern.
#[derive(Debug, Clone, Copy)]
pub struct Part {
    pub ty: PartType,
    /// Where it starts, and its length, in UTF-16 code units.
    pub index: usize,
    pub length: usize,
    /// An argument number, an `ArgInt` value, a nesting level.
    pub value: i32,
    /// An `ArgDouble` value.
    pub number: f64,
    /// For `ArgStart` and `ArgLimit`.
    pub arg_type: ArgType,
    /// For `MsgStart` and `ArgStart`: the index of the matching limit
    /// part.
    pub limit_index: usize,
}

impl Part {
    /// Where it ends.
    pub const fn limit(&self) -> usize {
        self.index + self.length
    }

    /// `ArgInt` and `ArgDouble` parts have a numeric value.
    pub const fn has_numeric_value(&self) -> bool {
        matches!(self.ty, PartType::ArgInt | PartType::ArgDouble)
    }

    /// The numeric value of an `ArgInt` or `ArgDouble` part.
    pub fn numeric_value(&self) -> f64 {
        match self.ty {
            PartType::ArgInt => f64::from(self.value),
            _ => self.number,
        }
    }
}

/// A parsed `MessageFormat` pattern.
#[derive(Debug, Clone)]
pub struct MessagePattern {
    pub msg: Vec<u16>,
    pub parts: Vec<Part>,
}

impl MessagePattern {
    /// `MessagePattern::parse()`.
    pub fn parse(pattern: &str) -> Result<Self, ParseError> {
        let mut parser = Parser {
            msg: pattern.encode_utf16().collect(),
            parts: Vec::new(),
            white_space: CodePointSetData::new::<PatternWhiteSpace>(),
            syntax: CodePointSetData::new::<PatternSyntax>(),
        };
        parser.parse_message(0, 0, 0, ArgType::None)?;
        Ok(Self {
            msg: parser.msg,
            parts: parser.parts,
        })
    }

    /// The text of a part.
    pub fn substring(&self, part: &Part) -> String {
        String::from_utf16_lossy(&self.msg[part.index..part.limit()])
    }

    /// Whether the text of a part is `s`.
    pub fn part_matches(&self, part: &Part, s: &str) -> bool {
        self.msg[part.index..part.limit()]
            .iter()
            .copied()
            .eq(s.encode_utf16())
    }

    /// The part after the limit part of the part at `start` (for a
    /// start part), or `start` itself.
    pub fn limit_index_index(&self, start: usize) -> usize {
        match self.parts[start].ty {
            PartType::MsgStart | PartType::ArgStart => self.parts[start].limit_index,
            _ => start,
        }
    }

    /// `getPluralOffset()`: the `offset:` value of the plural style
    /// starting at `start`, 0 without one.
    pub fn plural_offset(&self, start: usize) -> f64 {
        let part = &self.parts[start];
        if part.has_numeric_value() {
            part.numeric_value()
        } else {
            0.0
        }
    }
}

struct Parser {
    msg: Vec<u16>,
    parts: Vec<Part>,
    white_space: CodePointSetDataBorrowed<'static>,
    syntax: CodePointSetDataBorrowed<'static>,
}

impl Parser {
    fn at(&self, index: usize) -> u16 {
        self.msg.get(index).copied().unwrap_or(0)
    }

    const fn len(&self) -> usize {
        self.msg.len()
    }

    fn is_white_space(&self, unit: u16) -> bool {
        self.white_space.contains32(u32::from(unit))
    }

    fn skip_white_space(&self, mut index: usize) -> usize {
        while index < self.len() && self.is_white_space(self.msg[index]) {
            index += 1;
        }
        index
    }

    /// `PatternProps::skipIdentifier()`: neither syntax nor white space.
    fn skip_identifier(&self, mut index: usize) -> usize {
        while index < self.len() {
            let unit = u32::from(self.msg[index]);
            if self.syntax.contains32(unit) || self.white_space.contains32(unit) {
                break;
            }
            index += 1;
        }
        index
    }

    fn skip_double(&self, mut index: usize) -> usize {
        while index < self.len() {
            let c = self.msg[index];
            let plus_minus_dot =
                c == u16::from(b'+') || c == u16::from(b'-') || c == u16::from(b'.');
            let exponent = c == u16::from(b'e') || c == u16::from(b'E') || c == 0x221e;
            if (c < 0x30 && !plus_minus_dot) || (c > 0x39 && !exponent) {
                break;
            }
            index += 1;
        }
        index
    }

    fn error(&self, status: Status, index: usize) -> ParseError {
        let mut length = index;
        if length >= 16 {
            length = 15;
            if (0xdc00..0xe000).contains(&self.msg[index - length]) {
                length -= 1;
            }
        }
        let pre_context = String::from_utf16_lossy(&self.msg[index - length..index]);
        let mut length = self.len() - index;
        if length >= 16 {
            length = 15;
            if (0xd800..0xdc00).contains(&self.msg[index + length - 1]) {
                length -= 1;
            }
        }
        let post_context = String::from_utf16_lossy(&self.msg[index..index + length]);
        ParseError {
            status,
            offset: index,
            pre_context,
            post_context,
        }
    }

    fn add_part(&mut self, ty: PartType, index: usize, length: usize, value: i32) {
        self.parts.push(Part {
            ty,
            index,
            length,
            value,
            number: 0.0,
            arg_type: ArgType::None,
            limit_index: 0,
        });
    }

    fn add_arg_part(&mut self, ty: PartType, index: usize, length: usize, arg_type: ArgType) {
        self.add_part(ty, index, length, 0);
        if let Some(part) = self.parts.last_mut() {
            part.arg_type = arg_type;
        }
    }

    fn add_limit_index(
        &mut self,
        start: usize,
        ty: PartType,
        index: usize,
        length: usize,
        arg_type: ArgType,
    ) {
        let limit = self.parts.len();
        self.parts[start].limit_index = limit;
        self.add_arg_part(ty, index, length, arg_type);
    }

    fn parse_message(
        &mut self,
        mut index: usize,
        start_length: usize,
        nesting: i32,
        parent: ArgType,
    ) -> Result<usize, ParseError> {
        if nesting > MAX_VALUE {
            return Err(self.error(Status::INDEX_OUTOFBOUNDS, index));
        }
        let msg_start = self.parts.len();
        self.add_part(PartType::MsgStart, index, start_length, nesting);
        index += start_length;
        while index < self.len() {
            let c = self.msg[index];
            index += 1;
            if c == u16::from(b'\'') {
                if index == self.len() {
                    self.add_part(PartType::InsertChar, index, 0, 0x27);
                    continue;
                }
                let next = self.msg[index];
                if next == u16::from(b'\'') {
                    self.add_part(PartType::SkipSyntax, index, 1, 0);
                    index += 1;
                } else if next == u16::from(b'{')
                    || next == u16::from(b'}')
                    || (parent == ArgType::Choice && next == u16::from(b'|'))
                    || (parent.has_plural_style() && next == u16::from(b'#'))
                {
                    self.add_part(PartType::SkipSyntax, index - 1, 1, 0);
                    loop {
                        let Some(at) = self.msg[index + 1..].iter().position(|&u| u == 0x27) else {
                            index = self.len();
                            self.add_part(PartType::InsertChar, index, 0, 0x27);
                            break;
                        };
                        index += 1 + at;
                        self.add_part(PartType::SkipSyntax, index, 1, 0);
                        if self.at(index + 1) == 0x27 {
                            index += 1;
                            // A doubled apostrophe in quoted text: skip the
                            // second one.
                            if let Some(part) = self.parts.last_mut() {
                                part.index = index;
                            }
                        } else {
                            index += 1;
                            break;
                        }
                    }
                } else {
                    self.add_part(PartType::InsertChar, index, 0, 0x27);
                }
            } else if parent.has_plural_style() && c == u16::from(b'#') {
                self.add_part(PartType::ReplaceNumber, index - 1, 1, 0);
            } else if c == u16::from(b'{') {
                index = self.parse_arg(index - 1, 1, nesting)?;
            } else if (nesting > 0 && c == u16::from(b'}'))
                || (parent == ArgType::Choice && c == u16::from(b'|'))
            {
                let length = usize::from(!(parent == ArgType::Choice && c == u16::from(b'}')));
                self.add_limit_index(
                    msg_start,
                    PartType::MsgLimit,
                    index - 1,
                    length,
                    ArgType::None,
                );
                return Ok(if parent == ArgType::Choice {
                    index - 1
                } else {
                    index
                });
            }
        }
        if nesting > 0 {
            // In a MessageFormat pattern a choice sub-message must end
            // with '}' too (ICU's inTopLevelChoiceMessage() is false).
            return Err(self.error(Status::UNMATCHED_BRACES, 0));
        }
        self.add_limit_index(msg_start, PartType::MsgLimit, index, 0, ArgType::None);
        Ok(index)
    }

    fn parse_arg(
        &mut self,
        mut index: usize,
        start_length: usize,
        nesting: i32,
    ) -> Result<usize, ParseError> {
        let arg_start = self.parts.len();
        self.add_arg_part(PartType::ArgStart, index, start_length, ArgType::None);
        index = self.skip_white_space(index + start_length);
        let name_index = index;
        if index == self.len() {
            return Err(self.error(Status::UNMATCHED_BRACES, 0));
        }
        index = self.skip_identifier(index);
        match self.parse_arg_number(name_index, index) {
            ArgNumber::Number(number) => {
                let length = index - name_index;
                if length > MAX_LENGTH || number > MAX_VALUE {
                    return Err(self.error(Status::INDEX_OUTOFBOUNDS, name_index));
                }
                self.add_part(PartType::ArgNumber, name_index, length, number);
            }
            ArgNumber::Name => {
                let length = index - name_index;
                if length > MAX_LENGTH {
                    return Err(self.error(Status::INDEX_OUTOFBOUNDS, name_index));
                }
                self.add_part(PartType::ArgName, name_index, length, 0);
            }
            ArgNumber::Invalid => return Err(self.error(Status::PATTERN_SYNTAX, name_index)),
        }
        index = self.skip_white_space(index);
        if index == self.len() {
            return Err(self.error(Status::UNMATCHED_BRACES, 0));
        }
        let mut arg_type = ArgType::None;
        let c = self.msg[index];
        if c == u16::from(b'}') {
            // all done
        } else if c != u16::from(b',') {
            return Err(self.error(Status::PATTERN_SYNTAX, name_index));
        } else {
            index = self.skip_white_space(index + 1);
            let type_index = index;
            while index < self.len()
                && u8::try_from(self.msg[index]).is_ok_and(|b| b.is_ascii_alphabetic())
            {
                index += 1;
            }
            let length = index - type_index;
            index = self.skip_white_space(index);
            if index == self.len() {
                return Err(self.error(Status::UNMATCHED_BRACES, 0));
            }
            let c = self.msg[index];
            if length == 0 || (c != u16::from(b',') && c != u16::from(b'}')) {
                return Err(self.error(Status::PATTERN_SYNTAX, name_index));
            }
            if length > MAX_LENGTH {
                return Err(self.error(Status::INDEX_OUTOFBOUNDS, name_index));
            }
            let name = String::from_utf16_lossy(&self.msg[type_index..type_index + length])
                .to_ascii_lowercase();
            arg_type = match name.as_str() {
                "choice" => ArgType::Choice,
                "plural" => ArgType::Plural,
                "select" => ArgType::Select,
                "selectordinal" => ArgType::SelectOrdinal,
                _ => ArgType::Simple,
            };
            self.parts[arg_start].arg_type = arg_type;
            if arg_type == ArgType::Simple {
                self.add_part(PartType::ArgType, type_index, length, 0);
            }
            if c == u16::from(b'}') {
                if arg_type != ArgType::Simple {
                    return Err(self.error(Status::PATTERN_SYNTAX, name_index));
                }
            } else {
                index += 1;
                index = match arg_type {
                    ArgType::Simple => self.parse_simple_style(index)?,
                    ArgType::Choice => self.parse_choice_style(index, nesting)?,
                    _ => self.parse_plural_or_select_style(arg_type, index, nesting)?,
                };
            }
        }
        self.add_limit_index(arg_start, PartType::ArgLimit, index, 1, arg_type);
        Ok(index + 1)
    }

    fn parse_arg_number(&self, mut start: usize, limit: usize) -> ArgNumber {
        if start >= limit {
            return ArgNumber::Invalid;
        }
        let digit = |c: u16| (0x30..=0x39).contains(&c).then(|| i32::from(c - 0x30));
        let c = self.msg[start];
        start += 1;
        let (mut number, mut bad) = match digit(c) {
            Some(0) if start == limit => return ArgNumber::Number(0),
            Some(0) => (0, true),
            Some(d) => (d, false),
            None => return ArgNumber::Name,
        };
        while start < limit {
            let Some(d) = digit(self.msg[start]) else {
                return ArgNumber::Name;
            };
            start += 1;
            if number >= i32::MAX / 10 {
                bad = true;
            }
            number = number.wrapping_mul(10).wrapping_add(d);
        }
        if bad {
            ArgNumber::Invalid
        } else {
            ArgNumber::Number(number)
        }
    }

    fn parse_simple_style(&mut self, mut index: usize) -> Result<usize, ParseError> {
        let start = index;
        let mut nested = 0;
        while index < self.len() {
            let c = self.msg[index];
            index += 1;
            if c == 0x27 {
                match self.msg[index..].iter().position(|&u| u == 0x27) {
                    Some(at) => index += at + 1,
                    None => return Err(self.error(Status::PATTERN_SYNTAX, start)),
                }
            } else if c == u16::from(b'{') {
                nested += 1;
            } else if c == u16::from(b'}') {
                if nested > 0 {
                    nested -= 1;
                } else {
                    index -= 1;
                    let length = index - start;
                    if length > MAX_LENGTH {
                        return Err(self.error(Status::INDEX_OUTOFBOUNDS, start));
                    }
                    self.add_part(PartType::ArgStyle, start, length, 0);
                    return Ok(index);
                }
            }
        }
        Err(self.error(Status::UNMATCHED_BRACES, 0))
    }

    fn parse_choice_style(&mut self, mut index: usize, nesting: i32) -> Result<usize, ParseError> {
        let start = index;
        index = self.skip_white_space(index);
        if index == self.len() || self.msg[index] == u16::from(b'}') {
            return Err(self.error(Status::PATTERN_SYNTAX, 0));
        }
        loop {
            let number_index = index;
            index = self.skip_double(index);
            let length = index - number_index;
            if length == 0 {
                return Err(self.error(Status::PATTERN_SYNTAX, start));
            }
            if length > MAX_LENGTH {
                return Err(self.error(Status::INDEX_OUTOFBOUNDS, number_index));
            }
            self.parse_double(number_index, index, true)?;
            index = self.skip_white_space(index);
            if index == self.len() {
                return Err(self.error(Status::PATTERN_SYNTAX, start));
            }
            let c = self.msg[index];
            if !(c == u16::from(b'#') || c == u16::from(b'<') || c == 0x2264) {
                return Err(self.error(Status::PATTERN_SYNTAX, start));
            }
            self.add_part(PartType::ArgSelector, index, 1, 0);
            index = self.parse_message(index + 1, 0, nesting + 1, ArgType::Choice)?;
            if index == self.len() {
                return Ok(index);
            }
            if self.msg[index] == u16::from(b'}') {
                return Ok(index);
            }
            index = self.skip_white_space(index + 1);
        }
    }

    fn parse_plural_or_select_style(
        &mut self,
        arg_type: ArgType,
        mut index: usize,
        nesting: i32,
    ) -> Result<usize, ParseError> {
        let start = index;
        let mut is_empty = true;
        let mut has_other = false;
        loop {
            index = self.skip_white_space(index);
            let eos = index == self.len();
            if eos || self.msg[index] == u16::from(b'}') {
                // Always in a MessageFormat pattern here.
                if eos {
                    return Err(self.error(Status::PATTERN_SYNTAX, start));
                }
                if !has_other {
                    return Err(self.error(Status::DEFAULT_KEYWORD_MISSING, 0));
                }
                return Ok(index);
            }
            let selector_index = index;
            if arg_type.has_plural_style() && self.msg[selector_index] == u16::from(b'=') {
                index = self.skip_double(index + 1);
                let length = index - selector_index;
                if length == 1 {
                    return Err(self.error(Status::PATTERN_SYNTAX, start));
                }
                if length > MAX_LENGTH {
                    return Err(self.error(Status::INDEX_OUTOFBOUNDS, selector_index));
                }
                self.add_part(PartType::ArgSelector, selector_index, length, 0);
                self.parse_double(selector_index + 1, index, false)?;
            } else {
                index = self.skip_identifier(index);
                let length = index - selector_index;
                if length == 0 {
                    return Err(self.error(Status::PATTERN_SYNTAX, start));
                }
                let offset_colon: Vec<u16> = "offset:".encode_utf16().collect();
                if arg_type.has_plural_style()
                    && length == 6
                    && index < self.len()
                    && self.msg[selector_index..selector_index + 7] == offset_colon[..]
                {
                    if !is_empty {
                        return Err(self.error(Status::PATTERN_SYNTAX, start));
                    }
                    let value_index = self.skip_white_space(index + 1);
                    index = self.skip_double(value_index);
                    if index == value_index {
                        return Err(self.error(Status::PATTERN_SYNTAX, start));
                    }
                    if index - value_index > MAX_LENGTH {
                        return Err(self.error(Status::INDEX_OUTOFBOUNDS, value_index));
                    }
                    self.parse_double(value_index, index, false)?;
                    is_empty = false;
                    continue;
                }
                if length > MAX_LENGTH {
                    return Err(self.error(Status::INDEX_OUTOFBOUNDS, selector_index));
                }
                self.add_part(PartType::ArgSelector, selector_index, length, 0);
                if self.msg[selector_index..index]
                    .iter()
                    .copied()
                    .eq("other".encode_utf16())
                {
                    has_other = true;
                }
            }
            index = self.skip_white_space(index);
            if index == self.len() || self.msg[index] != u16::from(b'{') {
                return Err(self.error(Status::PATTERN_SYNTAX, selector_index));
            }
            index = self.parse_message(index, 1, nesting + 1, arg_type)?;
            is_empty = false;
        }
    }

    /// Adds an `ArgInt` (a small integer) or `ArgDouble` part for the
    /// number at `start..limit`.
    fn parse_double(
        &mut self,
        start: usize,
        limit: usize,
        allow_infinity: bool,
    ) -> Result<(), ParseError> {
        let text = &self.msg[start..limit];
        let (negative, digits) = match text.first() {
            Some(&c) if c == u16::from(b'-') => (true, &text[1..]),
            Some(&c) if c == u16::from(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        if digits == [0x221e] {
            if allow_infinity {
                let infinity = if negative {
                    f64::NEG_INFINITY
                } else {
                    f64::INFINITY
                };
                self.add_part(PartType::ArgDouble, start, limit - start, 0);
                if let Some(part) = self.parts.last_mut() {
                    part.number = infinity;
                }
                return Ok(());
            }
            return Err(self.error(Status::PATTERN_SYNTAX, start));
        }
        if !digits.is_empty() && digits.iter().all(|&c| (0x30..=0x39).contains(&c)) {
            let mut value: i32 = 0;
            let mut small = true;
            for &c in digits {
                value = value * 10 + i32::from(c - 0x30);
                if value > MAX_VALUE + i32::from(negative) {
                    small = false;
                    break;
                }
            }
            if small {
                self.add_part(
                    PartType::ArgInt,
                    start,
                    limit - start,
                    if negative { -value } else { value },
                );
                return Ok(());
            }
        }
        // C's strtod() on the whole text: Rust's parser takes the same
        // decimal forms (no hexadecimal or "inf" can get here).
        let number = String::from_utf16(text)
            .ok()
            .filter(|t| t.len() < 128)
            .and_then(|t| t.parse::<f64>().ok());
        match number {
            Some(number) => {
                self.add_part(PartType::ArgDouble, start, limit - start, 0);
                if let Some(part) = self.parts.last_mut() {
                    part.number = number;
                }
                Ok(())
            }
            None => Err(self.error(Status::PATTERN_SYNTAX, start)),
        }
    }
}

enum ArgNumber {
    Number(i32),
    Name,
    Invalid,
}
