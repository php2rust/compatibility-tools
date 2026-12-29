//! `IntlDateFormatter::parse()`: ICU's `SimpleDateFormat::parse()`, lenient
//! or with its parse attributes `ALLOW_WHITESPACE` and `ALLOW_NUMERIC` off,
//! field by field into a calendar (`parse_calendar`), then the calendar's
//! time.
//!
//! Ported from ICU 78's `i18n/smpdtfmt.cpp`, `i18n/smpdtfst.cpp` and
//! `i18n/datefmt.cpp`
//! (Unicode License V3, `LICENSE-ICU`). Upstream: none (ICU, which PHP's
//! ext/intl parses with)

use jiff::tz::{self, AmbiguousOffset, Offset};

use crate::intl_format::Error;
use crate::intl_format::number_parse::{self, Setup, Value};
use crate::intl_format::parse_calendar::{self, Cutover, Illegal, ParseCalendar, Zone, field};
use crate::intl_format::zone_parse::{
    self, Gmt, Name, Parsed, Style, TimeType, is_pattern_white_space,
};

/// ICU's `DateFormatSymbols`, the names parse matches.
#[derive(Debug, Clone, Default)]
pub struct Symbols {
    /// Abbreviated, wide and narrow era names: BC, AD.
    pub eras: [Vec<String>; 3],
    /// Format wide and abbreviated, stand-alone wide and abbreviated month
    /// names.
    pub months: [Vec<String>; 4],
    /// Format wide, abbreviated, short and narrow weekday names, then
    /// stand-alone wide, abbreviated and short ones; index 1 is Sunday.
    pub weekdays: [Vec<String>; 7],
    /// Abbreviated, wide and narrow AM and PM.
    pub am_pm: [Vec<String>; 3],
    /// Format wide, abbreviated and narrow quarters, then stand-alone ones.
    pub quarters: [Vec<String>; 6],
}

/// What a parse reads besides the text.
#[derive(Debug)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts")]
pub struct Context<'a> {
    pub pattern: Vec<char>,
    pub symbols: &'a Symbols,
    pub setup: Setup<'a>,
    pub gmt: &'a Gmt,
    pub names: &'a [Name],
    pub first_day: i64,
    pub min_days: i64,
    pub cutover: Cutover,
    pub zone: Zone,
    /// The default century's start: milliseconds and year.
    pub century: (i64, i64),
    /// The calendar is ICU's `roc` (`TaiwanCalendar`).
    pub roc: bool,
    /// `isLenient()` and the parse attributes `ALLOW_WHITESPACE` and
    /// `ALLOW_NUMERIC`.
    pub lenient: bool,
    /// Whether the calendar takes fields out of range.
    pub lenient_calendar: bool,
}

/// What `udat_parse()` gives: the milliseconds and the index after the
/// text read, or the index of the error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Parsed { millis: i64, index: usize },
    Failed { error_index: usize },
}

/// The pattern letters, in ICU's field order.
const PATTERN_CHARS: &str = "GyMdkHmsSEDFwWahKzYeugAZvcLQqVUOXxrbB";

/// How `subParse()` reads a field: ICU's `obeyCount` and `allowNegative`,
/// which it only passes as these two pairs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// In a run of abutting numeric fields: the field's width, no minus.
    Abutting,
    /// Any width, a minus allowed.
    Single,
}

/// The text ends before a fixed-width field does.
#[derive(Debug)]
struct TooShort;

const fn is_syntax_char(c: char) -> bool {
    c.is_ascii_alphabetic()
}

fn is_pattern_char(c: char) -> bool {
    PATTERN_CHARS.contains(c)
}

/// `DateFormatSymbols::isNumericPatternChar()`.
const fn is_numeric(c: char, count: usize) -> bool {
    match c {
        'y' | 'd' | 'k' | 'H' | 'm' | 's' | 'S' | 'D' | 'F' | 'w' | 'W' | 'h' | 'K' | 'Y' | 'u'
        | 'g' | 'A' | 'r' => true,
        'M' | 'e' | 'c' | 'L' | 'Q' | 'q' => count < 3,
        _ => false,
    }
}

/// The run of `c` at `at` and its length.
fn run_at(pattern: &[char], at: usize) -> Option<(char, usize)> {
    let c = *pattern.get(at)?;
    let n = pattern[at..].iter().take_while(|&&p| p == c).count();
    Some((c, n))
}

/// `isAtNumericField()`.
fn is_at_numeric_field(pattern: &[char], at: usize) -> bool {
    run_at(pattern, at).is_some_and(|(c, n)| is_pattern_char(c) && is_numeric(c, n))
}

/// `isAfterNonNumericField()`.
fn is_after_non_numeric_field(pattern: &[char], at: usize) -> bool {
    let Some(&c) = pattern[..at].last() else {
        return false;
    };
    let count = pattern[..at].iter().rev().take_while(|&&p| p == c).count();
    is_pattern_char(c) && !is_numeric(c, count)
}

/// `u_isWhitespace()`: without the spaces that do not break a line.
const fn is_breaking_space(c: char) -> bool {
    match c {
        '\u{85}' | '\u{A0}' | '\u{2007}' | '\u{202F}' => false,
        '\u{1C}'..='\u{1F}' => true,
        _ => c.is_whitespace(),
    }
}

/// `SimpleDateFormatStaticSets::getIgnorables()`: what a lenient parse
/// skips before a field whose literal is not in the text.
const fn is_ignorable(field: char, c: char) -> bool {
    c.is_whitespace()
        || match field {
            'y' | 'M' | 'd' | 'c' | 'L' => matches!(c, '-' | ',' | '.' | '/'),
            'k' | 'H' | 'm' | 's' | 'h' | 'K' => matches!(c, '-' | '.' | ':'),
            _ => false,
        }
}

fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(l), None) => l,
        _ => c,
    }
}

/// `matchStringWithOptionalDot()`: the length of the text matched.
fn match_with_optional_dot(text: &[char], start: usize, data: &str) -> usize {
    let data: Vec<char> = data.chars().collect();
    let common = text[start.min(text.len())..]
        .iter()
        .zip(&data)
        .take_while(|&(&a, &b)| fold(a) == fold(b))
        .count();
    if !data.is_empty()
        && (common == data.len() || (data.last() == Some(&'.') && common == data.len() - 1))
    {
        common
    } else {
        0
    }
}

/// The longest name matched (the first of equal ones), from `from`.
fn best_match(text: &[char], start: usize, data: &[String], from: usize) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize)> = None;
    for (i, name) in data.iter().enumerate().skip(from) {
        let len = match_with_optional_dot(text, start, name);
        if len > best.map_or(0, |b| b.1) {
            best = Some((i, len));
        }
    }
    best
}

/// The low 32 bits: what ICU's `int32_t` keeps.
#[expect(clippy::cast_possible_truncation, reason = "as ICU's cast")]
fn low_bits(value: i64) -> i64 {
    i64::from(value as i32)
}

fn to_i64(start: usize) -> i64 {
    i64::try_from(start).unwrap_or(i64::MAX)
}

/// The parse state besides the calendar.
#[derive(Debug)]
struct State {
    cal: ParseCalendar,
    ambiguous_year: bool,
    tz_time_type: TimeType,
}

fn unsupported(c: char, count: usize) -> Error {
    Error::Unsupported(format!(
        "parsing the pattern field \"{}\"",
        String::from(c).repeat(count)
    ))
}

impl Context<'_> {
    /// `SimpleDateFormat::parseInt()`: the value, as
    /// `Formattable::getLong()` gives it, and the end.
    fn parse_int(&self, text: &[char], start: usize, allow_negative: bool) -> Option<(i64, usize)> {
        let mut setup = self.setup.clone();
        if !allow_negative {
            setup.negative_prefix = false;
        }
        let (value, taken) = number_parse::parse(&setup, text, start).ok()?;
        // ICU takes the low 32 bits of the number, an integer of 64 bits
        // or, where it does not fit, a float.
        let value = match value {
            Value::Number(d) => low_bits(
                d.to_i64(false)
                    .unwrap_or_else(|| d.to_f64().to_bits().cast_signed()),
            ),
            Value::Infinity { .. } | Value::NaN => 0,
        };
        Some((value, start + taken))
    }

    /// The number a field starts with (obeying its width in a run of
    /// abutting fields).
    fn number_at(
        &self,
        text: &[char],
        start: usize,
        count: usize,
        mode: Mode,
    ) -> Result<Option<(i64, usize)>, TooShort> {
        if mode == Mode::Abutting {
            if start + count > text.len() {
                return Err(TooShort);
            }
            Ok(self.parse_int(&text[..start + count], start, false))
        } else {
            Ok(self.parse_int(text, start, true))
        }
    }

    /// The range check of a number when not lenient (`gFieldRangeBias`).
    const fn out_of_range(st: &State, c: char, value: i64) -> bool {
        let (field, bias) = match c {
            'M' | 'L' => (field::MONTH, 1),
            'd' => (field::DATE, 0),
            'm' => (field::MINUTE, 0),
            's' => (field::SECOND, 0),
            'c' => (field::DOW_LOCAL, 0),
            _ => return false,
        };
        value > st.cal.maximum(field) + bias || value < st.cal.minimum(field) + bias
    }

    /// `SimpleDateFormat::subParse()`: the end, or minus where it failed.
    #[expect(clippy::too_many_lines, reason = "one arm per pattern field, as ICU's")]
    fn sub_parse(
        &self,
        st: &mut State,
        text: &[char],
        start_ref: &mut usize,
        c: char,
        count: usize,
        mode: Mode,
    ) -> Result<i64, Error> {
        let mut start = *start_ref;
        if !is_pattern_char(c) {
            return Ok(-to_i64(start));
        }
        if matches!(c, 'U' | 'r' | 'g' | 'A' | 'b' | 'B' | 'v') || (c == 'V' && count != 2) {
            return Err(unsupported(c, count));
        }
        // ICU takes `start` by reference: skipped white space moves the
        // caller's position too.
        loop {
            let Some(&ch) = text.get(start) else {
                return Ok(-to_i64(start));
            };
            if !ch.is_whitespace() && !is_pattern_white_space(ch) {
                break;
            }
            start += 1;
            *start_ref = start;
        }
        let fail = Ok(-to_i64(start));
        let mut pos = start;
        let mut value = 0;
        let mut got_number = false;
        let numeric_first = matches!(c, 'k' | 'H' | 'h' | 'K' | 'y' | 'Y' | 'S')
            || (matches!(c, 'e' | 'c' | 'M' | 'L' | 'Q' | 'q') && count <= 2);
        if numeric_first {
            let Ok(parsed) = self.number_at(text, start, count, mode) else {
                return fail;
            };
            if let Some((v, end)) = parsed
                && end > start
            {
                value = v;
                got_number = true;
                if !self.lenient && Self::out_of_range(st, c, value) {
                    return fail;
                }
                pos = end;
            }
        }
        match c {
            'k' | 'H' | 'h' | 'K' => {
                if !(0..=24).contains(&value) || !got_number {
                    return fail;
                }
            }
            'y' | 'Y' | 'S' if !got_number => {
                return fail;
            }
            _ => {}
        }
        let two_digits = || {
            pos == start + 2
                && text[start].is_ascii_digit_or_nd()
                && text[start + 1].is_ascii_digit_or_nd()
        };
        let end = Ok(to_i64(pos));
        match c {
            'G' | 'Y' if self.roc => {
                return Err(Error::Unsupported(format!(
                    "parse() of the field {c} with the roc calendar"
                )));
            }
            'G' => {
                let data = match count {
                    5 => &self.symbols.eras[2],
                    4 => &self.symbols.eras[1],
                    _ => &self.symbols.eras[0],
                };
                return Ok(match best_match(text, start, data, 0) {
                    Some((i, len)) => {
                        st.cal.set(field::ERA, to_i64(i));
                        to_i64(start + len)
                    }
                    None => -to_i64(start) - 1,
                });
            }
            'y' => {
                if two_digits() && count < 3 {
                    let start_year = self.century.1;
                    let ambiguous = start_year % 100;
                    st.ambiguous_year = value == ambiguous;
                    value += (start_year / 100) * 100 + if value < ambiguous { 100 } else { 0 };
                }
                st.cal.set(field::YEAR, value);
                return end;
            }
            'Y' => {
                if two_digits() {
                    let start_year = self.century.1;
                    let ambiguous = start_year % 100;
                    st.ambiguous_year = value == ambiguous;
                    value += (start_year / 100) * 100 + if value < ambiguous { 100 } else { 0 };
                }
                st.cal.set(field::YEAR_WOY, value);
                return end;
            }
            'M' | 'L' => {
                if got_number {
                    st.cal.set(field::MONTH, low_bits(value - 1));
                    return end;
                }
                let (wide, short) = if c == 'M' {
                    (&self.symbols.months[0], &self.symbols.months[1])
                } else {
                    (&self.symbols.months[2], &self.symbols.months[3])
                };
                if (3..=4).contains(&count) && wide.len() == short.len() {
                    // matchAlphaMonthStrings(): wide, then abbreviated.
                    let mut best: Option<(usize, usize)> = None;
                    for data in [wide, short] {
                        for (i, name) in data.iter().enumerate() {
                            let len = match_with_optional_dot(text, start, name);
                            if len > best.map_or(0, |b| b.1) {
                                best = Some((i, len));
                            }
                        }
                    }
                    if let Some((i, len)) = best {
                        st.cal.set(field::MONTH, to_i64(i));
                        return Ok(to_i64(start + len));
                    }
                }
                for data in [wide, short] {
                    if let Some((i, len)) = best_match(text, start, data, 0) {
                        st.cal.set(field::MONTH, to_i64(i));
                        return Ok(to_i64(start + len));
                    }
                }
                if !self.lenient {
                    return fail;
                }
            }
            'k' => {
                if value == 24 {
                    value = 0;
                }
                st.cal.set(field::HOUR_OF_DAY, value);
                return end;
            }
            'H' => {
                st.cal.set(field::HOUR_OF_DAY, value);
                return end;
            }
            'S' => {
                let digits = text[start..pos]
                    .iter()
                    .filter(|c| c.is_ascii_digit_or_nd())
                    .count();
                if digits < 3 {
                    for _ in digits..3 {
                        value *= 10;
                    }
                } else {
                    let divisor = (3..digits).fold(1, |divisor, _| low_bits(divisor * 10));
                    value = value.checked_div(divisor).ok_or_else(|| {
                        Error::Unsupported("a fraction of so many digits".to_owned())
                    })?;
                }
                st.cal.set(field::MILLISECOND, value);
                return end;
            }
            'e' | 'c' | 'E' => {
                if got_number {
                    st.cal.set(field::DOW_LOCAL, value);
                    return end;
                }
                let lists: &[&Vec<String>] = if c == 'c' {
                    &[
                        &self.symbols.weekdays[4],
                        &self.symbols.weekdays[5],
                        &self.symbols.weekdays[6],
                    ]
                } else {
                    &[
                        &self.symbols.weekdays[0],
                        &self.symbols.weekdays[1],
                        &self.symbols.weekdays[2],
                        &self.symbols.weekdays[3],
                    ]
                };
                for data in lists {
                    if let Some((i, len)) = best_match(text, start, data, 1) {
                        st.cal.set(field::DAY_OF_WEEK, to_i64(i));
                        return Ok(to_i64(start + len));
                    }
                }
                if !self.lenient || c == 'E' {
                    return fail;
                }
            }
            'a' => {
                for data in [
                    &self.symbols.am_pm[1],
                    &self.symbols.am_pm[0],
                    &self.symbols.am_pm[2],
                ] {
                    if let Some((i, len)) = best_match(text, start, data, 0) {
                        st.cal.set(field::AM_PM, to_i64(i));
                        return Ok(to_i64(start + len));
                    }
                }
                return fail;
            }
            'h' => {
                if value == 12 {
                    value = 0;
                }
                st.cal.set(field::HOUR, value);
                return end;
            }
            'K' => {
                st.cal.set(field::HOUR, value);
                return end;
            }
            'Q' | 'q' => {
                if got_number {
                    st.cal.set(field::MONTH, low_bits((value - 1) * 3));
                    return end;
                }
                let base = if c == 'Q' { 0 } else { 3 };
                for data in &self.symbols.quarters[base..base + 3] {
                    if let Some((i, len)) = best_match(text, start, data, 0) {
                        st.cal.set(field::MONTH, to_i64(i) * 3);
                        return Ok(to_i64(start + len));
                    }
                }
                if !self.lenient {
                    return fail;
                }
            }
            'z' | 'Z' | 'O' | 'X' | 'x' | 'V' => {
                let style = match (c, count) {
                    ('z', 1..=3) => Style::SpecificShort,
                    ('z', _) => Style::SpecificLong,
                    ('Z', 1..=3) | ('x', 4) => Style::IsoBasicLocalFull,
                    ('Z', 5) | ('X', 5..) => Style::IsoExtendedFull,
                    ('Z' | 'O', 4) => Style::LocalizedGmt,
                    ('O', _) => Style::LocalizedGmtShort,
                    ('X', 1) => Style::IsoBasicShort,
                    ('X', 2) => Style::IsoBasicFixed,
                    ('X', 3) => Style::IsoExtendedFixed,
                    ('X', 4) => Style::IsoBasicFull,
                    ('x', 1) => Style::IsoBasicLocalShort,
                    ('x', 2) => Style::IsoBasicLocalFixed,
                    ('x', 3) => Style::IsoExtendedLocalFixed,
                    ('x', _) => Style::IsoExtendedLocalFull,
                    _ => Style::ZoneId,
                };
                let found =
                    zone_parse::parse(style, text, start, self.gmt, self.names).map_err(|_| {
                        Error::Unsupported(
                            "parsing a time zone name of a zone other than the formatter's and UTC"
                                .to_owned(),
                        )
                    })?;
                let Some((zone, end, time_type)) = found else {
                    return fail;
                };
                st.cal.zone = match zone {
                    Parsed::Offset(millis) => Zone::Offset(millis),
                    Parsed::Id(id) => Zone::Tz(
                        tz::TimeZone::get(&id)
                            .map_err(|_| Error::Unsupported(format!("the time zone \"{id}\"")))?,
                    ),
                };
                st.tz_time_type = time_type;
                return Ok(to_i64(end));
            }
            _ => {}
        }
        // The generic fields: d, m, s, D, F, w, W, u, and a lenient
        // parse's numbers in the place of names.
        let Ok(parsed) = self.number_at(text, start, count, mode) else {
            return fail;
        };
        let Some((val, end)) = parsed.filter(|&(_, end)| end != start) else {
            return fail;
        };
        if mode == Mode::Abutting && !self.lenient && end < start + count {
            return fail;
        }
        if !self.lenient && Self::out_of_range(st, c, val) {
            return fail;
        }
        let (f, val) = match c {
            'M' | 'L' => (field::MONTH, low_bits(val - 1)),
            'Q' | 'q' => (field::MONTH, low_bits((val - 1) * 3)),
            'e' | 'c' => (field::DOW_LOCAL, val),
            'd' => (field::DATE, val),
            'm' => (field::MINUTE, val),
            's' => (field::SECOND, val),
            'D' => (field::DAY_OF_YEAR, val),
            'F' => (field::DAY_OF_WEEK_IN_MONTH, val),
            'w' => (field::WEEK_OF_YEAR, val),
            'W' => (field::WEEK_OF_MONTH, val),
            'u' => (field::EXTENDED_YEAR, val),
            _ => return Err(unsupported(c, count)),
        };
        st.cal.set(f, val);
        Ok(to_i64(end))
    }

    /// `matchLiterals()`: the end of the literal in the pattern and in the
    /// text, or `None`.
    fn match_literals(
        &self,
        at: usize,
        text: &[char],
        text_offset: usize,
    ) -> Option<(usize, usize)> {
        let pattern = &self.pattern;
        let mut literal = Vec::new();
        let mut in_quote = false;
        let mut i = at;
        while i < pattern.len() {
            let ch = pattern[i];
            if !in_quote && is_syntax_char(ch) {
                break;
            }
            if ch == '\'' {
                if pattern.get(i + 1) == Some(&'\'') {
                    i += 1;
                } else {
                    in_quote = !in_quote;
                    i += 1;
                    continue;
                }
            }
            literal.push(ch);
            i += 1;
        }
        let mut t = text_offset;
        if self.lenient {
            let end = literal.iter().rposition(|&c| !is_breaking_space(c));
            literal.truncate(end.map_or(0, |end| end + 1));
            let start = literal.iter().take_while(|&&c| is_breaking_space(c));
            literal.drain(..start.count());
            while text.get(t).is_some_and(|&c| is_breaking_space(c)) {
                t += 1;
            }
        }
        let mut p = 0;
        while p < literal.len() && t < text.len() {
            let mut need_white_space = false;
            while p < literal.len() && is_pattern_white_space(literal[p]) {
                need_white_space = true;
                p += 1;
            }
            if need_white_space {
                let t_start = t;
                while t < text.len() && (text[t].is_whitespace() || is_pattern_white_space(text[t]))
                {
                    t += 1;
                }
                if !self.lenient && t == t_start {
                    return None;
                }
                if p >= literal.len() {
                    break;
                }
            }
            let c = text.get(t).copied();
            if c != Some(literal[p]) {
                let is_dot =
                    t == text_offset && c == Some('.') && is_after_non_numeric_field(pattern, at);
                if self.lenient && (is_dot || c.is_some_and(is_pattern_white_space)) {
                    t += 1;
                    continue;
                }
                if self.lenient {
                    break;
                }
                return None;
            }
            p += 1;
            t += 1;
        }
        if p == 0 {
            // The literal is not there: skip what may be before the field.
            let field = pattern.get(i).copied().filter(|&c| is_pattern_char(c));
            let skipped = text[text_offset..]
                .iter()
                .take_while(|&&c| field.is_some_and(|field| is_ignorable(field, c)));
            t = text_offset + skipped.count();
        }
        Some((i, t))
    }

    /// `SimpleDateFormat::parse()` into a calendar: the state and the end,
    /// or the error index.
    #[expect(clippy::too_many_lines, reason = "ICU's parse loop, kept in one piece")]
    fn parse_fields(
        &self,
        text: &[char],
        start: usize,
    ) -> Result<(State, Result<usize, usize>), Error> {
        let mut st = State {
            cal: ParseCalendar::new(
                self.first_day,
                self.min_days,
                self.cutover,
                self.zone.clone(),
            )
            .with_roc(self.roc)
            .with_lenient(self.lenient_calendar),
            ambiguous_year: false,
            tz_time_type: TimeType::Unknown,
        };
        let pattern = &self.pattern;
        let mut pos = to_i64(start);
        let mut abut_pat: Option<usize> = None;
        let mut abut_start = 0;
        let mut abut_pass = 0;
        let mut i = 0;
        let failed = |pos: i64| usize::try_from(pos.max(0)).unwrap_or(0);
        while i < pattern.len() {
            let ch = pattern[i];
            if is_syntax_char(ch) {
                let field_pat = i;
                let mut count = 1;
                while i + 1 < pattern.len() && pattern[i + 1] == ch {
                    count += 1;
                    i += 1;
                }
                if is_pattern_char(ch) && is_numeric(ch, count) {
                    if abut_pat.is_none() && is_at_numeric_field(pattern, i + 1) {
                        abut_pat = Some(field_pat);
                        abut_start = pos;
                        abut_pass = 0;
                    }
                } else {
                    abut_pat = None;
                }
                if let Some(ap) = abut_pat {
                    if field_pat == ap {
                        if count <= abut_pass {
                            return Ok((st, Err(failed(pos))));
                        }
                        count -= abut_pass;
                        abut_pass += 1;
                    }
                    let mut at = usize::try_from(pos).unwrap_or(0);
                    pos = self.sub_parse(&mut st, text, &mut at, ch, count, Mode::Abutting)?;
                    if pos < 0 {
                        i = ap;
                        pos = abut_start;
                        continue;
                    }
                } else if ch != 'l' {
                    let mut at = usize::try_from(pos).unwrap_or(0);
                    let mut s = self.sub_parse(&mut st, text, &mut at, ch, count, Mode::Single)?;
                    pos = to_i64(at);
                    if s == -pos - 1 {
                        // An era that is not there.
                        s = pos;
                        if i + 1 < pattern.len() && is_pattern_white_space(pattern[i + 1]) {
                            i += 1;
                            while i + 1 < pattern.len() && is_pattern_white_space(pattern[i + 1]) {
                                i += 1;
                            }
                        }
                    } else if s <= 0 {
                        return Ok((st, Err(failed(pos))));
                    }
                    pos = s;
                }
                i += 1;
            } else {
                abut_pat = None;
                let at = usize::try_from(pos).unwrap_or(0);
                let Some((pattern_end, text_end)) = self.match_literals(i, text, at) else {
                    return Ok((st, Err(failed(pos))));
                };
                i = pattern_end;
                pos = to_i64(text_end);
            }
        }
        let mut pos = usize::try_from(pos).unwrap_or(0);
        if self.lenient
            && text.get(pos) == Some(&'.')
            && is_after_non_numeric_field(pattern, pattern.len())
        {
            pos += 1;
        }
        let mut ok = true;
        if st.ambiguous_year {
            let mut copy = st.cal.clone();
            match copy.time() {
                Ok(parsed) => {
                    if parsed < self.century.0 {
                        st.cal.set(field::YEAR, self.century.1 + 100);
                    }
                }
                Err(Illegal) => ok = false,
            }
        }
        if ok && st.tz_time_type != TimeType::Unknown {
            match st.cal.local_millis() {
                Ok(local) => {
                    // The name is of a metazone, and ICU takes the zone that
                    // stands for it (Europe/Paris for `CET`), whose older
                    // offsets are not the formatter's zone's.
                    if local < 0 && matches!(&st.cal.zone, Zone::Tz(tz) if *tz != tz::TimeZone::UTC)
                    {
                        return Err(Error::Unsupported(
                            "a time zone name with a date before 1970".to_owned(),
                        ));
                    }
                    let (raw, savings) = resolve_type(&st.cal.zone, local, st.tz_time_type);
                    st.cal.set(field::ZONE_OFFSET, raw);
                    st.cal.set(field::DST_OFFSET, savings);
                }
                Err(Illegal) => ok = false,
            }
        }
        Ok((st, if ok { Ok(pos) } else { Err(pos) }))
    }

    /// `udat_parse()` from `start`.
    pub fn parse(&self, text: &[char], start: usize) -> Result<Outcome, Error> {
        let (mut st, end) = self.parse_fields(text, start)?;
        Ok(match end {
            Err(error_index) => Outcome::Failed { error_index },
            Ok(index) if index == start => Outcome::Parsed { millis: 0, index },
            Ok(index) => match st.cal.time() {
                Ok(millis) => Outcome::Parsed { millis, index },
                Err(Illegal) => Outcome::Failed { error_index: start },
            },
        })
    }
}

/// The raw offset and the daylight saving of a zone at a local time, as
/// ICU resolves a parsed standard or daylight zone name.
fn resolve_type(zone: &Zone, local: i64, time_type: TimeType) -> (i64, i64) {
    let Zone::Tz(tz) = zone else {
        let raw = match zone {
            Zone::Offset(o) => *o,
            Zone::Tz(_) => 0,
        };
        return (
            raw,
            if time_type == TimeType::Daylight {
                3_600_000
            } else {
                0
            },
        );
    };
    let info_at = |millis: i64| {
        let ts = parse_calendar::clamped(millis);
        let info = tz.to_offset_info(ts);
        (
            i64::from(info.offset().seconds()) * 1000,
            info.dst().is_dst(),
            ts,
        )
    };
    let standard_offset = |millis: i64| -> i64 {
        let (offset, dst, ts) = info_at(millis);
        if !dst {
            return offset;
        }
        tz.preceding(ts)
            .find(|t| !t.dst().is_dst())
            .map_or(offset - 3_600_000, |t| {
                i64::from(t.offset().seconds()) * 1000
            })
    };
    let local = parse_calendar::in_range(local);
    // The offset before the local time (ICU's former, preferring the
    // standard or daylight one asked for).
    let candidates = match parse_calendar::civil(local)
        .map(|dt| tz.to_ambiguous_timestamp(dt).offset())
    {
        Some(AmbiguousOffset::Unambiguous { offset }) => vec![offset],
        Some(AmbiguousOffset::Gap { before, after } | AmbiguousOffset::Fold { before, after }) => {
            vec![before, after]
        }
        None => vec![Offset::from_seconds(0).unwrap_or(Offset::UTC)],
    };
    let want_dst = time_type == TimeType::Daylight;
    let chosen = candidates
        .iter()
        .map(|o| local - i64::from(o.seconds()) * 1000)
        .find(|&t| info_at(t).1 == want_dst)
        .unwrap_or_else(|| local - i64::from(candidates[0].seconds()) * 1000);
    let (offset, _, ts) = info_at(chosen);
    let raw = standard_offset(chosen);
    let dst = offset - raw;
    if time_type == TimeType::Standard {
        return (raw, 0);
    }
    if dst != 0 {
        return (raw, dst);
    }
    // The zone's daylight saving: after, then before, the time.
    let range = 30 * 365 * 86_400;
    let savings = tz
        .following(ts)
        .take_while(|t| t.timestamp().as_second() < ts.as_second() + range)
        .find(|t| t.dst().is_dst())
        .map(|t| {
            i64::from(t.offset().seconds()) * 1000 - standard_offset(t.timestamp().as_millisecond())
        })
        .or_else(|| {
            tz.preceding(ts)
                .take_while(|t| t.timestamp().as_second() > ts.as_second() - range)
                .find(|t| t.dst().is_dst())
                .map(|t| {
                    i64::from(t.offset().seconds()) * 1000
                        - standard_offset(t.timestamp().as_millisecond())
                })
        })
        .filter(|&s| s != 0)
        .unwrap_or(3_600_000);
    (raw, savings)
}

/// `u_isdigit()`: a decimal digit of any script.
trait NdDigit {
    fn is_ascii_digit_or_nd(&self) -> bool;
}

impl NdDigit for char {
    fn is_ascii_digit_or_nd(&self) -> bool {
        number_parse::digit(*self).is_some()
    }
}
