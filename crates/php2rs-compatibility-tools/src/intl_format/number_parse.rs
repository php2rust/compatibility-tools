//! `NumberFormatter::parse()` for the `DECIMAL` style: ICU 78.3's number
//! parser, in its strict mode (PHP's default) and in its lenient mode
//! (`LENIENT_PARSE`), as the recorded answers show it
//! (`tests/data/parse.json`).
//!
//! The parser runs matchers on the text, the first that takes something
//! wins and the list starts again: the minus sign of the negative prefix
//! (in lenient mode any minus or plus sign before the number), `NaN`,
//! the infinity sign, the ignorable characters (the bidi marks; in
//! lenient mode the spaces too), the digits with their separators, and
//! the exponent. The grouping sizes are checked in strict mode: a group
//! of the wrong size fails the whole parse.
//!
//! Upstream: none (PHP's ext/intl)

/// The code points the parser takes for a separator or a sign (the sets
/// recorded in `tests/data/parse.json`, `sets`).
mod sets {
    /// Comma-like decimal or grouping separators, in strict mode.
    pub const STRICT_COMMA: &[char] = &[
        ',', '\u{66B}', '\u{2E41}', '\u{FE10}', '\u{FE50}', '\u{FF0C}',
    ];
    /// Comma-like separators in lenient mode.
    pub const COMMA: &[char] = &[
        ',', '\u{60C}', '\u{66B}', '\u{2E41}', '\u{3001}', '\u{FE10}', '\u{FE11}', '\u{FE50}',
        '\u{FE51}', '\u{FF0C}', '\u{FF64}',
    ];
    /// Period-like separators in strict mode.
    pub const STRICT_PERIOD: &[char] = &['.', '\u{2024}', '\u{FE52}', '\u{FF0E}', '\u{FF61}'];
    /// Period-like separators in lenient mode.
    pub const PERIOD: &[char] = &[
        '.', '\u{2024}', '\u{3002}', '\u{FE12}', '\u{FE52}', '\u{FF0E}', '\u{FF61}',
    ];
    /// The other grouping separators: spaces and apostrophes.
    pub const OTHER_GROUPING: &[char] = &[
        ' ', '\'', '\u{A0}', '\u{2BC}', '\u{55A}', '\u{66C}', '\u{1FBD}', '\u{1FBF}', '\u{2000}',
        '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}',
        '\u{2008}', '\u{2009}', '\u{200A}', '\u{2018}', '\u{2019}', '\u{202F}', '\u{205F}',
        '\u{3000}', '\u{FF07}',
    ];
    /// Minus signs.
    pub const MINUS: &[char] = &[
        '-', '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{207B}', '\u{208B}', '\u{2212}',
        '\u{2796}', '\u{FE63}', '\u{FF0D}',
    ];
    /// Plus signs and the approximately signs, which lenient mode skips
    /// before the number.
    pub const PLUS: &[char] = &[
        '+', '~', '\u{207A}', '\u{208A}', '\u{223C}', '\u{2243}', '\u{2248}', '\u{2795}',
        '\u{7D04}', '\u{FB29}', '\u{FE62}', '\u{FF0B}',
    ];
    /// What strict mode ignores: the bidi marks.
    pub const STRICT_IGNORABLES: &[char] = &[
        '\u{61C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}',
        '\u{202E}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
    ];
    /// What lenient mode ignores: the bidi marks, spaces and variation
    /// selectors.
    pub const IGNORABLES: &[char] = &[
        '\t', ' ', '\u{A0}', '\u{61C}', '\u{1680}', '\u{180B}', '\u{180C}', '\u{180D}', '\u{180F}',
        '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}',
        '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{200E}', '\u{200F}', '\u{202A}',
        '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{202F}', '\u{205F}', '\u{2066}',
        '\u{2067}', '\u{2068}', '\u{2069}', '\u{3000}', '\u{FE00}', '\u{FE01}', '\u{FE02}',
        '\u{FE03}', '\u{FE04}', '\u{FE05}', '\u{FE06}', '\u{FE07}', '\u{FE08}', '\u{FE09}',
        '\u{FE0A}', '\u{FE0B}', '\u{FE0C}', '\u{FE0D}', '\u{FE0E}', '\u{FE0F}',
    ];
    /// Infinity signs besides the locale's symbol.
    pub const INFINITY: &[char] = &['∞'];
}

/// A set of code points or a single text: what a separator matches.
#[derive(Debug, Clone, Copy)]
enum CharSet {
    Set(&'static [char]),
    One(char),
    Empty,
}

impl CharSet {
    fn contains(self, c: char) -> bool {
        match self {
            Self::Set(set) => set.contains(&c),
            Self::One(one) => one == c,
            Self::Empty => false,
        }
    }

    /// The set of the separator `text` is in (ICU's `chooseFrom`), or the
    /// first character of it.
    fn choose(text: &str, sets: &[&'static [char]]) -> Self {
        let mut chars = text.chars();
        let (Some(first), rest) = (chars.next(), chars.as_str()) else {
            return Self::Empty;
        };
        if rest.is_empty()
            && let Some(set) = sets.iter().find(|s| s.contains(&first))
        {
            return Self::Set(set);
        }
        Self::One(first)
    }
}

/// What the parser needs from a formatter.
#[derive(Debug, Clone)]
#[expect(clippy::struct_excessive_bools, reason = "ICU's parse flags")]
pub struct Setup<'a> {
    pub decimal: &'a str,
    pub grouping: &'a str,
    pub minus: &'a str,
    pub plus: &'a str,
    pub exponent: &'a str,
    pub nan: &'a str,
    pub infinity: &'a str,
    /// The primary and secondary grouping sizes; `None` without grouping.
    pub group_sizes: Option<(i32, i32)>,
    pub integer_only: bool,
    pub lenient: bool,
    /// `false`: the negative prefix is a text that never matches (ICU's
    /// `SimpleDateFormat::parseInt()` without negatives), so only lenient
    /// mode takes a minus sign.
    pub negative_prefix: bool,
}

/// An exact decimal: `digits` x 10^`scale`, `digits` most significant
/// first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decimal {
    digits: Vec<u8>,
    scale: i64,
    negative: bool,
}

impl Decimal {
    /// The digits without leading and trailing zeros, and the scale of
    /// the last one.
    fn normalized(&self) -> (&[u8], i64) {
        let start = self.digits.iter().position(|&d| d != 0);
        let Some(start) = start else {
            return (&[], 0);
        };
        let end = self
            .digits
            .iter()
            .rposition(|&d| d != 0)
            .map_or(start, |e| e + 1);
        let trailing = i64::try_from(self.digits.len() - end).unwrap_or(i64::MAX);
        (
            &self.digits[start..end],
            self.scale.saturating_add(trailing),
        )
    }

    pub fn is_zero(&self) -> bool {
        self.normalized().0.is_empty()
    }

    pub const fn is_negative(&self) -> bool {
        self.negative
    }

    /// ICU's `adjustMagnitude()`: whether the scale overflows an `int32`.
    fn adjust_magnitude(&mut self, delta: i64) -> bool {
        let (digits, scale) = self.normalized();
        if digits.is_empty() {
            return false;
        }
        let precision = i64::try_from(digits.len()).unwrap_or(i64::MAX);
        let new_scale = scale + delta;
        let overflow =
            i32::try_from(new_scale).is_err() || i32::try_from(new_scale + precision).is_err();
        self.scale += delta;
        overflow
    }

    /// The value as a double, correctly rounded.
    pub fn to_f64(&self) -> f64 {
        let (digits, scale) = self.normalized();
        let value = if digits.is_empty() {
            0.0
        } else {
            let text: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
            format!("{text}e{scale}").parse().unwrap_or(f64::NAN)
        };
        if self.negative { -value } else { value }
    }

    /// The integer part, if it fits an `int64` (`fitsInLong()`); with
    /// `ignore_fraction` false, `None` for a number with a fraction too.
    pub fn to_i64(&self, ignore_fraction: bool) -> Option<i64> {
        let (digits, scale) = self.normalized();
        if digits.is_empty() {
            return Some(0);
        }
        let integer = if scale >= 0 {
            if scale + i64::try_from(digits.len()).ok()? > 19 {
                return None;
            }
            digits
                .iter()
                .map(|&d| i128::from(d))
                .chain((0..scale).map(|_| 0))
                .fold(0i128, |n, d| n * 10 + d)
        } else {
            if !ignore_fraction {
                return None;
            }
            let keep = i64::try_from(digits.len()).ok()? + scale;
            if keep > 19 {
                return None;
            }
            digits
                .iter()
                .take(usize::try_from(keep.max(0)).ok()?)
                .fold(0i128, |n, &d| n * 10 + i128::from(d))
        };
        let integer = if self.negative { -integer } else { integer };
        i64::try_from(integer).ok()
    }
}

/// What the parser found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    NaN,
    Infinity { negative: bool },
    Number(Decimal),
}

/// The text being parsed, by character, with case folding.
struct Segment<'t> {
    chars: &'t [char],
    offset: usize,
}

impl Segment<'_> {
    const fn len(&self) -> usize {
        self.chars.len() - self.offset
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.offset).copied()
    }

    /// The number of characters `text` and the rest have in common,
    /// case folded.
    fn common_prefix(&self, text: &str) -> usize {
        self.chars[self.offset..]
            .iter()
            .zip(text.chars())
            .take_while(|&(&a, b)| fold(a) == fold(b))
            .count()
    }

    /// Whether the rest starts with `text`, which it then skips.
    fn take(&mut self, text: &str) -> bool {
        let n = text.chars().count();
        if n > 0 && self.common_prefix(text) == n {
            self.offset += n;
            true
        } else {
            false
        }
    }
}

fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// A decimal digit of any script (Unicode's `Nd`) and its value.
pub(crate) fn digit(c: char) -> Option<u8> {
    use icu_properties::CodePointMapData;
    use icu_properties::props::GeneralCategory;
    if CodePointMapData::<GeneralCategory>::new().get(c) != GeneralCategory::DecimalNumber {
        return None;
    }
    // The decimal digits come in runs of ten, from zero; some runs follow
    // each other (the mathematical digits).
    let mut zero = u32::from(c);
    while let Some(prev) = zero.checked_sub(1).and_then(char::from_u32) {
        if CodePointMapData::<GeneralCategory>::new().get(prev) != GeneralCategory::DecimalNumber {
            break;
        }
        zero -= 1;
    }
    u8::try_from((u32::from(c) - zero) % 10).ok()
}

/// What the matchers found so far (ICU's `ParsedNumber`).
#[derive(Debug, Default)]
#[expect(clippy::struct_excessive_bools, reason = "ICU's flags")]
struct Parsed {
    quantity: Option<Decimal>,
    negative: bool,
    nan: bool,
    infinity: bool,
    has_exponent: bool,
    /// The prefix matched: `Some(true)` for the minus sign.
    prefix: Option<bool>,
    char_end: usize,
}

impl Parsed {
    const fn seen_number(&self) -> bool {
        self.quantity.is_some() || self.nan || self.infinity
    }
}

/// The digits and separators (ICU's `DecimalMatcher`).
#[expect(clippy::struct_excessive_bools, reason = "ICU's parse flags")]
struct Digits<'s> {
    decimal: &'s str,
    grouping: &'s str,
    decimal_set: CharSet,
    grouping_set: CharSet,
    grouping_disabled: bool,
    integer_only: bool,
    strict_grouping: bool,
    grouping1: i32,
    grouping2: i32,
}

impl Digits<'_> {
    const fn validate_group(&self, sep_type: i32, count: i32, primary: bool) -> bool {
        if self.strict_grouping {
            match sep_type {
                0 if primary => true,
                0 => count != 0 && count <= self.grouping2,
                1 if primary => count == self.grouping1,
                1 => count == self.grouping2,
                _ => true,
            }
        } else {
            sep_type != 1 || count != 1
        }
    }

    /// Matches digits: the number's (`exponent_sign` 0) or the exponent's.
    #[expect(clippy::too_many_lines, reason = "ICU's DecimalMatcher::match")]
    fn matches(&self, segment: &mut Segment<'_>, result: &mut Parsed, exponent_sign: i64) {
        if result.seen_number() && exponent_sign == 0 {
            return;
        }
        let initial = segment.offset;
        let mut digits: Option<Vec<u8>> = None;
        let mut after_decimal: i64 = 0;
        let mut actual_grouping: Option<String> = None;
        let mut actual_decimal: Option<String> = None;
        let (mut curr_offset, mut curr_type, mut curr_count) = (0usize, 0i32, 0i32);
        let (mut prev_offset, mut prev_type, mut prev_count) = (0usize, -1i32, -1i32);
        let mut bogus = false;
        while let Some(c) = segment.peek() {
            if let Some(d) = digit(c) {
                segment.offset += 1;
                digits.get_or_insert_with(Vec::new).push(d);
                curr_count += 1;
                if actual_decimal.is_some() {
                    after_decimal += 1;
                }
                continue;
            }
            let mut is_decimal = false;
            let mut is_grouping = false;
            if actual_decimal.is_none() && !self.decimal.is_empty() {
                let n = self.decimal.chars().count();
                if segment.common_prefix(self.decimal) == n {
                    is_decimal = true;
                    actual_decimal = Some(self.decimal.to_owned());
                }
            }
            if !self.grouping_disabled {
                if let Some(actual) = &actual_grouping {
                    if segment.common_prefix(actual) == actual.chars().count() {
                        is_grouping = true;
                    }
                } else if !self.grouping.is_empty()
                    && segment.common_prefix(self.grouping) == self.grouping.chars().count()
                {
                    is_grouping = true;
                    actual_grouping = Some(self.grouping.to_owned());
                }
            }
            if !is_grouping && actual_decimal.is_none() && self.decimal_set.contains(c) {
                is_decimal = true;
                actual_decimal = Some(c.to_string());
            }
            if !self.grouping_disabled
                && !is_decimal
                && !is_grouping
                && actual_grouping.is_none()
                && self.grouping_set.contains(c)
            {
                is_grouping = true;
                actual_grouping = Some(c.to_string());
            }
            if !is_grouping && !is_decimal {
                break;
            }
            if (is_decimal && self.integer_only) || (curr_type == 2 && is_grouping) {
                break;
            }
            let prev_valid = self.validate_group(prev_type, prev_count, false);
            let curr_valid = self.validate_group(curr_type, curr_count, true);
            if !prev_valid || (is_decimal && !curr_valid) {
                if !(is_grouping && curr_count == 0) && self.strict_grouping {
                    bogus = true;
                }
                break;
            } else if self.strict_grouping && curr_count == 0 && curr_type == 1 {
                break;
            }
            prev_offset = curr_offset;
            prev_count = curr_count;
            prev_type = if is_decimal { -1 } else { curr_type };
            if curr_count != 0 {
                curr_offset = segment.offset;
            }
            curr_type = if is_grouping { 1 } else { 2 };
            curr_count = 0;
            let separator = if is_grouping {
                actual_grouping.as_deref()
            } else {
                actual_decimal.as_deref()
            };
            segment.offset += separator.map_or(1, |s| s.chars().count());
        }
        if curr_type != 2 && curr_count == 0 {
            segment.offset = curr_offset;
            curr_offset = prev_offset;
            curr_type = prev_type;
            curr_count = prev_count;
            prev_type = -1;
            prev_count = 0;
        }
        let mut prev_valid = self.validate_group(prev_type, prev_count, false);
        let mut curr_valid = self.validate_group(curr_type, curr_count, true);
        if !self.strict_grouping {
            let mut remove = 0;
            if !prev_valid {
                segment.offset = prev_offset;
                remove += prev_count + curr_count;
            } else if !curr_valid && (prev_type != 0 || prev_count != 0) {
                segment.offset = curr_offset;
                remove += curr_count;
            }
            if remove != 0
                && let Some(d) = &mut digits
            {
                let keep = d.len().saturating_sub(usize::try_from(remove).unwrap_or(0));
                d.truncate(keep);
            }
            prev_valid = true;
            curr_valid = true;
        }
        if curr_type != 2 && (!prev_valid || !curr_valid) {
            bogus = true;
        }
        let Some(digits) = digits.filter(|_| !bogus) else {
            segment.offset = initial;
            return;
        };
        if exponent_sign != 0 {
            if segment.offset == initial {
                return;
            }
            let exponent = Decimal {
                digits,
                scale: 0,
                negative: false,
            };
            let Some(quantity) = result.quantity.as_mut() else {
                result.char_end = segment.offset;
                return;
            };
            let overflow = match exponent.to_i64(false) {
                Some(e) if e <= i64::from(i32::MAX) => quantity.adjust_magnitude(exponent_sign * e),
                _ => true,
            };
            if overflow {
                if exponent_sign == -1 {
                    quantity.digits.clear();
                    quantity.scale = 0;
                } else {
                    result.quantity = None;
                    result.infinity = true;
                }
            }
        } else {
            result.quantity = Some(Decimal {
                digits,
                scale: -after_decimal,
                negative: false,
            });
        }
        result.char_end = segment.offset;
    }
}

/// The digit matcher of a setup: its separators and their sets.
fn digit_matcher<'s>(setup: &Setup<'s>) -> Digits<'s> {
    let strict = !setup.lenient;
    let (decimal_sets, grouping_sets): (&[&[char]], &[&[char]]) = if strict {
        (
            &[sets::STRICT_COMMA, sets::STRICT_PERIOD],
            &[
                sets::STRICT_COMMA,
                sets::STRICT_PERIOD,
                sets::OTHER_GROUPING,
            ],
        )
    } else {
        (&[sets::COMMA, sets::PERIOD], &[])
    };
    let grouping_set = if strict {
        CharSet::choose(setup.grouping, grouping_sets)
    } else {
        CharSet::Set(ALL_SEPARATORS)
    };
    let (grouping1, grouping2) = setup.group_sizes.unwrap_or((-1, -1));
    Digits {
        decimal: setup.decimal,
        grouping: setup.grouping,
        decimal_set: CharSet::choose(setup.decimal, decimal_sets),
        grouping_set,
        grouping_disabled: setup.group_sizes.is_none() || grouping1 <= 0,
        integer_only: setup.integer_only,
        strict_grouping: strict,
        grouping1,
        grouping2,
    }
}

/// Parses `text` from the character `start` (`parse()`): the value and
/// the characters taken, or, for a failure, where it stopped.
pub fn parse(setup: &Setup<'_>, text: &[char], start: usize) -> Result<(Value, usize), usize> {
    let strict = !setup.lenient;
    let digits = digit_matcher(setup);
    let exponent_digits = Digits {
        grouping_disabled: true,
        integer_only: true,
        strict_grouping: false,
        ..digit_matcher(setup)
    };
    // The smoke test applies where both separators are in ICU's sets.
    let lenient_lead = !strict && matches!(digits.decimal_set, CharSet::Set(_));
    let ignorables = if strict {
        sets::STRICT_IGNORABLES
    } else {
        sets::IGNORABLES
    };
    let mut segment = Segment {
        chars: &text[start..],
        offset: 0,
    };
    let mut result = Parsed::default();
    // The matchers, in ICU's order; the first that takes something
    // starts the list again.
    'parse: while segment.len() > 0 {
        for matcher in 0..8 {
            let before = segment.offset;
            match matcher {
                // The negative prefix (its minus sign).
                0 => {
                    if setup.negative_prefix
                        && !result.seen_number()
                        && result.prefix.is_none()
                        && minus(&mut segment, setup.minus)
                    {
                        result.prefix = Some(true);
                        result.negative = true;
                        result.char_end = segment.offset;
                    }
                }
                // Lenient mode: plus and minus signs before the number.
                1 => {
                    if !strict && !result.seen_number() {
                        if plus(&mut segment, setup.plus) {
                            result.char_end = segment.offset;
                        } else if minus(&mut segment, setup.minus) {
                            result.negative = true;
                            result.char_end = segment.offset;
                        }
                    }
                }
                2 => {
                    if !result.seen_number() && segment.take(setup.nan) {
                        result.nan = true;
                        result.char_end = segment.offset;
                    }
                }
                3 => {
                    if !result.infinity
                        && (segment.take(setup.infinity)
                            || segment.peek().is_some_and(|c| sets::INFINITY.contains(&c)) && {
                                segment.offset += 1;
                                true
                            })
                    {
                        result.infinity = true;
                        result.char_end = segment.offset;
                    }
                }
                4 => {
                    while segment.peek().is_some_and(|c| ignorables.contains(&c)) {
                        segment.offset += 1;
                    }
                }
                5 => {
                    // ICU's smoke test: in lenient mode the number starts
                    // with a digit or a strict separator.
                    let lead = segment.peek().is_some_and(|c| {
                        !lenient_lead
                            || digit(c).is_some()
                            || [
                                sets::STRICT_COMMA,
                                sets::STRICT_PERIOD,
                                sets::OTHER_GROUPING,
                            ]
                            .iter()
                            .any(|set| set.contains(&c))
                    });
                    if lead {
                        digits.matches(&mut segment, &mut result, 0);
                    }
                }
                6 => scientific(&mut segment, &mut result, setup, &exponent_digits),
                _ => break 'parse,
            }
            if segment.offset != before {
                continue 'parse;
            }
        }
    }
    finish(result)
}

/// The validators (a number), then the value.
fn finish(result: Parsed) -> Result<(Value, usize), usize> {
    // The validator: a number.
    let fail = !result.seen_number() || result.char_end == 0;
    if fail {
        return Err(result.char_end);
    }
    let value = if result.nan {
        Value::NaN
    } else if result.infinity {
        Value::Infinity {
            negative: result.negative,
        }
    } else {
        let mut quantity = result.quantity.unwrap_or_default();
        quantity.negative = result.negative;
        Value::Number(quantity)
    };
    Ok((value, result.char_end))
}

/// All the separators lenient mode groups with (the decimal separator's
/// set is tried first).
const ALL_SEPARATORS: &[char] = &[
    ' ', '\'', ',', '.', '\u{A0}', '\u{2BC}', '\u{55A}', '\u{60C}', '\u{66B}', '\u{66C}',
    '\u{1FBD}', '\u{1FBF}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}',
    '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{2018}', '\u{2019}', '\u{2024}',
    '\u{202F}', '\u{205F}', '\u{2E41}', '\u{3000}', '\u{3001}', '\u{3002}', '\u{FE10}', '\u{FE11}',
    '\u{FE12}', '\u{FE50}', '\u{FE51}', '\u{FE52}', '\u{FF07}', '\u{FF0C}', '\u{FF0E}', '\u{FF61}',
    '\u{FF64}',
];

/// A minus sign: the locale's or one of the set.
fn minus(segment: &mut Segment<'_>, symbol: &str) -> bool {
    sign(segment, symbol, sets::MINUS)
}

fn plus(segment: &mut Segment<'_>, symbol: &str) -> bool {
    sign(segment, symbol, sets::PLUS)
}

/// ICU's `SymbolMatcher`: the symbol's text, else a code point of the set.
fn sign(segment: &mut Segment<'_>, symbol: &str, set: &[char]) -> bool {
    let mut chars = symbol.chars();
    let single = matches!((chars.next(), chars.next()), (Some(c), None) if set.contains(&c));
    if !single && segment.take(symbol) {
        return true;
    }
    if segment.peek().is_some_and(|c| set.contains(&c)) {
        segment.offset += 1;
        return true;
    }
    false
}

/// The exponent (ICU's `ScientificMatcher`): its symbol, a sign, digits.
fn scientific(
    segment: &mut Segment<'_>,
    result: &mut Parsed,
    setup: &Setup<'_>,
    digits: &Digits<'_>,
) {
    if !result.seen_number() || result.has_exponent {
        return;
    }
    let initial = segment.offset;
    let n = setup.exponent.chars().count();
    if n == 0 || segment.common_prefix(setup.exponent) != n || segment.len() == n {
        return;
    }
    segment.offset += n;
    let skip = |segment: &mut Segment<'_>| {
        while segment
            .peek()
            .is_some_and(|c| sets::STRICT_IGNORABLES.contains(&c))
        {
            segment.offset += 1;
        }
    };
    skip(segment);
    let exponent_sign = if minus(segment, setup.minus) {
        -1
    } else {
        plus(segment, setup.plus);
        1
    };
    skip(segment);
    if segment.len() == 0 {
        segment.offset = initial;
        return;
    }
    let start = segment.offset;
    let bogus = result.quantity.is_none();
    if bogus {
        result.quantity = Some(Decimal::default());
    }
    digits.matches(segment, result, exponent_sign);
    if bogus {
        result.quantity = None;
    }
    if segment.offset == start {
        segment.offset = initial;
    } else {
        result.has_exponent = true;
    }
}
