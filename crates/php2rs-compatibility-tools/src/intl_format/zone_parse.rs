//! ICU's `TimeZoneFormat::parse()` for the zone fields
//! `IntlDateFormatter::parse()` reads: the localized GMT format, the ISO
//! 8601 offsets, the zone identifiers and the specific zone names.
//!
//! Ported from ICU 78's `i18n/tzfmt.cpp` (Unicode License V3,
//! `LICENSE-ICU`). Upstream: none (ICU, which PHP's ext/intl parses with)

use std::mem;

use jiff::tz;

use crate::intl_format::number_parse;

/// `UTimeZoneFormatStyle`, the styles parsed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    SpecificLong,
    SpecificShort,
    LocalizedGmt,
    LocalizedGmtShort,
    IsoBasicShort,
    IsoBasicLocalShort,
    IsoBasicFixed,
    IsoBasicLocalFixed,
    IsoBasicFull,
    IsoBasicLocalFull,
    IsoExtendedFixed,
    IsoExtendedLocalFixed,
    IsoExtendedFull,
    IsoExtendedLocalFull,
    ZoneId,
}

const ISO_Z_STYLE_FLAG: u32 = 0x0080;
const ISO_LOCAL_STYLE_FLAG: u32 = 0x0100;
const LOCALIZED_GMT_FLAG: u32 = 0x0020;
const LOCALIZED_GMT_SHORT_FLAG: u32 = 0x0040;

impl Style {
    const fn flag(self) -> u32 {
        match self {
            Self::SpecificLong => 0x0008,
            Self::SpecificShort => 0x0010,
            Self::LocalizedGmt => LOCALIZED_GMT_FLAG,
            Self::LocalizedGmtShort => LOCALIZED_GMT_SHORT_FLAG,
            Self::IsoBasicShort
            | Self::IsoBasicFixed
            | Self::IsoBasicFull
            | Self::IsoExtendedFixed
            | Self::IsoExtendedFull => ISO_Z_STYLE_FLAG,
            Self::IsoBasicLocalShort
            | Self::IsoBasicLocalFixed
            | Self::IsoBasicLocalFull
            | Self::IsoExtendedLocalFixed
            | Self::IsoExtendedLocalFull => ISO_LOCAL_STYLE_FLAG,
            Self::ZoneId => 0x0200,
        }
    }
}

/// `UTimeZoneFormatTimeType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeType {
    Unknown,
    Standard,
    Daylight,
}

/// The zone a text names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parsed {
    /// An offset in milliseconds (`Etc/GMT` for 0).
    Offset(i64),
    /// A zone identifier.
    Id(String),
}

/// A specific zone name and what it names.
#[derive(Debug, Clone)]
pub struct Name {
    pub text: Vec<char>,
    pub long: bool,
    pub zone: String,
    pub time_type: TimeType,
}

/// A piece of a GMT offset pattern (`GMTOffsetField`).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Text(Vec<char>),
    Hour,
    Minute,
    Second,
}

/// The localized GMT format of a locale.
#[derive(Debug, Clone)]
pub struct Gmt {
    prefix: Vec<char>,
    suffix: Vec<char>,
    /// The offset patterns in ICU's parse order: positive HMS, negative
    /// HMS, positive HM, negative HM, positive H, negative H.
    patterns: Vec<(Vec<Item>, i64)>,
    abutting: bool,
    zero: Vec<char>,
}

const MAX_OFFSET_HOUR: i64 = 23;
const MAX_OFFSET_MINUTE: i64 = 59;
const MAX_OFFSET_SECOND: i64 = 59;
const ALT_GMT_STRINGS: [&str; 3] = ["GMT", "UTC", "UT"];

/// ICU's `parseOffsetPattern()`: the items of an offset pattern.
fn offset_items(pattern: &str) -> Option<Vec<Item>> {
    let mut items = Vec::new();
    let mut text = Vec::new();
    let mut field: Option<(char, usize)> = None;
    let mut in_quote = false;
    let mut prev_quote = false;
    let flush = |field: &mut Option<(char, usize)>, items: &mut Vec<Item>| -> Option<()> {
        if let Some((c, n)) = field.take() {
            items.push(match (c, n) {
                ('H', 1 | 2) => Item::Hour,
                ('m', 2) => Item::Minute,
                ('s', 2) => Item::Second,
                _ => return None,
            });
        }
        Some(())
    };
    for c in pattern.chars() {
        if c == '\'' {
            if prev_quote {
                text.push('\'');
                prev_quote = false;
            } else {
                prev_quote = true;
                flush(&mut field, &mut items)?;
            }
            in_quote = !in_quote;
            continue;
        }
        prev_quote = false;
        if in_quote {
            text.push(c);
        } else if matches!(c, 'H' | 'm' | 's') {
            match &mut field {
                Some((f, n)) if *f == c => *n += 1,
                _ => {
                    if field.is_none() {
                        if !text.is_empty() {
                            items.push(Item::Text(mem::take(&mut text)));
                        }
                    } else {
                        flush(&mut field, &mut items)?;
                    }
                    field = Some((c, 1));
                }
            }
        } else {
            flush(&mut field, &mut items)?;
            text.push(c);
        }
    }
    if field.is_some() {
        flush(&mut field, &mut items)?;
    } else if !text.is_empty() {
        items.push(Item::Text(text));
    }
    Some(items)
}

/// `expandOffsetPattern()`: `+HH:mm` to `+HH:mm:ss`.
fn expand(hm: &str) -> Option<String> {
    let mm = hm.find("mm")?;
    let sep = hm[..mm].rfind('H').map_or("", |h| &hm[h + 1..mm]);
    Some(format!("{}{sep}ss{}", &hm[..mm + 2], &hm[mm + 2..]))
}

/// `truncateOffsetPattern()`: `+HH:mm` to `+HH`.
fn truncate(hm: &str) -> Option<String> {
    let mm = hm.find("mm")?;
    let before = &hm[..mm];
    if let Some(hh) = before.rfind("HH") {
        return Some(before[..hh + 2].to_owned());
    }
    before.rfind('H').map(|h| before[..=h].to_owned())
}

impl Gmt {
    /// From the locale's `gmtFormat`, `hourFormat` and zero format.
    pub fn new(format: &str, hour_format: &str, zero: &str) -> Self {
        let format = if format.contains("{0}") {
            format
        } else {
            "GMT{0}"
        };
        let (prefix, suffix) = format.split_once("{0}").unwrap_or(("GMT", ""));
        let defaults = || {
            [
                ("+H:mm:ss", 1),
                ("-H:mm:ss", -1),
                ("+H:mm", 1),
                ("-H:mm", -1),
                ("+H", 1),
                ("-H", -1),
            ]
            .map(|(p, s)| (p.to_owned(), s))
        };
        let from_hour_format = || -> Option<[(String, i64); 6]> {
            let (pos, neg) = hour_format.split_once(';')?;
            Some([
                (expand(pos)?, 1),
                (expand(neg)?, -1),
                (pos.to_owned(), 1),
                (neg.to_owned(), -1),
                (truncate(pos)?, 1),
                (truncate(neg)?, -1),
            ])
        };
        let texts = from_hour_format().unwrap_or_else(defaults);
        let mut patterns: Vec<(Vec<Item>, i64)> = texts
            .iter()
            .map(|(p, s)| (offset_items(p).unwrap_or_default(), *s))
            .collect();
        if patterns.iter().any(|(items, _)| items.is_empty()) {
            patterns = defaults()
                .iter()
                .map(|(p, s)| (offset_items(p).unwrap_or_default(), *s))
                .collect();
        }
        // checkAbuttingHoursAndMinutes(): any pattern with an hour field
        // right before a minute field.
        let abutting = patterns.iter().any(|(items, _)| {
            items
                .windows(2)
                .any(|w| w[0] == Item::Hour && w[1] == Item::Minute)
        });
        Self {
            prefix: prefix.chars().collect(),
            suffix: suffix.chars().collect(),
            patterns,
            abutting,
            zero: zero.chars().collect(),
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

/// Whether `text` has `what` at `at`, case folded (ICU's `caseCompare`).
fn has_at(text: &[char], at: usize, what: &[char]) -> bool {
    text.len() >= at + what.len()
        && text[at..at + what.len()]
            .iter()
            .zip(what)
            .all(|(&a, &b)| fold(a) == fold(b))
}

/// `PatternProps` white space.
pub const fn is_pattern_white_space(c: char) -> bool {
    matches!(
        c,
        '\t'..='\r' | ' ' | '\u{85}' | '\u{200E}' | '\u{200F}' | '\u{2028}' | '\u{2029}'
    )
}

/// `parseSingleLocalizedDigit()`: any decimal digit.
fn digit_at(text: &[char], at: usize) -> Option<i64> {
    text.get(at)
        .and_then(|&c| number_parse::digit(c))
        .map(i64::from)
}

/// `parseOffsetFieldWithLocalizedDigits()`: the value and the length.
fn offset_field(
    text: &[char],
    start: usize,
    min: usize,
    max: usize,
    max_val: i64,
) -> Option<(i64, usize)> {
    let mut value = 0;
    let mut n = 0;
    let mut idx = start;
    while idx < text.len() && n < max {
        let Some(d) = digit_at(text, idx) else { break };
        let tmp = value * 10 + d;
        if tmp > max_val {
            break;
        }
        value = tmp;
        n += 1;
        idx += 1;
    }
    (n >= min).then_some((value, idx - start))
}

impl Gmt {
    /// `parseOffsetFieldsWithPattern()`: the length and the fields.
    fn fields_with_pattern(
        text: &[char],
        start: usize,
        items: &[Item],
        single_hour_digit: bool,
    ) -> Option<(usize, i64, i64, i64)> {
        let (mut h, mut m, mut s) = (0, 0, 0);
        let mut idx = start;
        for (i, item) in items.iter().enumerate() {
            match item {
                Item::Text(t) => {
                    let mut t: &[char] = t;
                    if i == 0 && idx < text.len() && !is_pattern_white_space(text[idx]) {
                        while let Some((&c, rest)) = t.split_first() {
                            if !is_pattern_white_space(c) {
                                break;
                            }
                            t = rest;
                        }
                    }
                    if !has_at(text, idx, t) {
                        return None;
                    }
                    idx += t.len();
                }
                Item::Hour => {
                    let max = if single_hour_digit { 1 } else { 2 };
                    let (v, len) = offset_field(text, idx, 1, max, MAX_OFFSET_HOUR)?;
                    h = v;
                    idx += len;
                }
                Item::Minute => {
                    let (v, len) = offset_field(text, idx, 2, 2, MAX_OFFSET_MINUTE)?;
                    m = v;
                    idx += len;
                }
                Item::Second => {
                    let (v, len) = offset_field(text, idx, 2, 2, MAX_OFFSET_SECOND)?;
                    s = v;
                    idx += len;
                }
            }
        }
        (idx > start).then_some((idx - start, h, m, s))
    }

    /// `parseOffsetFields()`: the offset and the length.
    fn offset_fields(&self, text: &[char], start: usize) -> Option<(i64, usize)> {
        let find = |single: bool| {
            self.patterns.iter().find_map(|(items, sign)| {
                Self::fields_with_pattern(text, start, items, single).map(|r| (r, *sign))
            })
        };
        let mut found = find(false);
        if found.is_some()
            && self.abutting
            && let Some(alt) = find(true)
            && found.is_some_and(|f| alt.0.0 > f.0.0)
        {
            found = Some(alt);
        }
        let ((len, h, m, s), sign) = found?;
        Some(((((h * 60) + m) * 60 + s) * 1000 * sign, len))
    }

    /// `parseOffsetLocalizedGMTPattern()`.
    fn localized_gmt_pattern(&self, text: &[char], start: usize) -> Option<(i64, usize)> {
        let mut idx = start;
        if !self.prefix.is_empty() && !has_at(text, idx, &self.prefix) {
            return None;
        }
        idx += self.prefix.len();
        let (offset, len) = self.offset_fields(text, idx)?;
        idx += len;
        if !self.suffix.is_empty() && !has_at(text, idx, &self.suffix) {
            return None;
        }
        idx += self.suffix.len();
        Some((offset, idx - start))
    }

    /// `parseOffsetLocalizedGMT()`: the offset, the end and whether it
    /// had digits.
    fn localized_gmt(&self, text: &[char], start: usize) -> Option<(i64, usize, bool)> {
        if let Some((offset, len)) = self.localized_gmt_pattern(text, start) {
            return Some((offset, start + len, true));
        }
        if let Some((offset, len)) = default_localized_gmt(text, start) {
            return Some((offset, start + len, true));
        }
        if has_at(text, start, &self.zero) {
            return Some((0, start + self.zero.len(), false));
        }
        for alt in ALT_GMT_STRINGS {
            let alt: Vec<char> = alt.chars().collect();
            if has_at(text, start, &alt) {
                return Some((0, start + alt.len(), false));
            }
        }
        None
    }
}

/// `parseOffsetDefaultLocalizedGMT()`.
fn default_localized_gmt(text: &[char], start: usize) -> Option<(i64, usize)> {
    let gmt_len = ALT_GMT_STRINGS.iter().find_map(|alt| {
        let alt: Vec<char> = alt.chars().collect();
        has_at(text, start, &alt).then_some(alt.len())
    })?;
    let mut idx = start + gmt_len;
    if idx + 1 >= text.len() {
        return None;
    }
    let sign = match text[idx] {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    idx += 1;
    let (with_sep, len_with_sep) = default_offset_fields(text, idx);
    if len_with_sep == text.len() - idx {
        idx += len_with_sep;
        return Some((with_sep * sign, idx - start));
    }
    let (abut, len_abut) = abutting_offset_fields(text, idx);
    if len_with_sep > len_abut {
        idx += len_with_sep;
        Some((with_sep * sign, idx - start))
    } else {
        idx += len_abut;
        Some((abut * sign, idx - start))
    }
}

/// `parseDefaultOffsetFields()` with `:`. Minutes or seconds that are not
/// two digits count as -1, as in ICU: `4:56:3` is 4:55:59.
fn default_offset_fields(text: &[char], start: usize) -> (i64, usize) {
    let max = text.len();
    let mut idx = start;
    let (mut h, mut m, mut s) = (0, 0, 0);
    'parse: {
        let Some((v, len)) = offset_field(text, idx, 1, 2, MAX_OFFSET_HOUR) else {
            break 'parse;
        };
        h = v;
        idx += len;
        if idx + 1 < max && text[idx] == ':' {
            let Some((v, len)) = offset_field(text, idx + 1, 2, 2, MAX_OFFSET_MINUTE) else {
                m = -1;
                break 'parse;
            };
            m = v;
            idx += 1 + len;
            if idx + 1 < max && text[idx] == ':' {
                let Some((v, len)) = offset_field(text, idx + 1, 2, 2, MAX_OFFSET_SECOND) else {
                    s = -1;
                    break 'parse;
                };
                s = v;
                idx += 1 + len;
            }
        }
    }
    if idx == start {
        return (0, 0);
    }
    (((h * 60 + m) * 60 + s) * 1000, idx - start)
}

/// `parseAbuttingOffsetFields()`.
fn abutting_offset_fields(text: &[char], start: usize) -> (i64, usize) {
    let mut digits = Vec::new();
    let mut idx = start;
    while digits.len() < 6 {
        let Some(d) = digit_at(text, idx) else { break };
        digits.push(d);
        idx += 1;
    }
    let mut n = digits.len();
    while n > 0 {
        let (h, m, s) = hms(&digits, n);
        if h <= MAX_OFFSET_HOUR && m <= MAX_OFFSET_MINUTE && s <= MAX_OFFSET_SECOND {
            return (((h * 60 + m) * 60 + s) * 1000, n);
        }
        n -= 1;
    }
    (0, 0)
}

/// Hours, minutes and seconds of the first `n` abutting digits.
const fn hms(d: &[i64], n: usize) -> (i64, i64, i64) {
    match n {
        1 => (d[0], 0, 0),
        2 => (d[0] * 10 + d[1], 0, 0),
        3 => (d[0], d[1] * 10 + d[2], 0),
        4 => (d[0] * 10 + d[1], d[2] * 10 + d[3], 0),
        5 => (d[0], d[1] * 10 + d[2], d[3] * 10 + d[4]),
        _ => (d[0] * 10 + d[1], d[2] * 10 + d[3], d[4] * 10 + d[5]),
    }
}

/// An ASCII digit (`DIGIT_VAL`).
fn ascii_digit(c: char) -> Option<i64> {
    c.to_digit(10).filter(|_| c.is_ascii_digit()).map(i64::from)
}

/// `parseAbuttingAsciiOffsetFields()` from hours to seconds.
fn abutting_ascii(text: &[char], start: usize, fixed_hour_width: bool) -> Option<(i64, usize)> {
    let min_digits = 2 - usize::from(!fixed_hour_width);
    let mut digits = Vec::new();
    let mut idx = start;
    while digits.len() < 6 && idx < text.len() {
        let Some(d) = ascii_digit(text[idx]) else {
            break;
        };
        digits.push(d);
        idx += 1;
    }
    let mut n = digits.len();
    if fixed_hour_width && n % 2 == 1 {
        n -= 1;
    }
    while n >= min_digits && n > 0 {
        let (h, m, s) = hms(&digits, n);
        if h <= MAX_OFFSET_HOUR && m <= MAX_OFFSET_MINUTE && s <= MAX_OFFSET_SECOND {
            return Some((((h * 60 + m) * 60 + s) * 1000, n));
        }
        n = n.checked_sub(if fixed_hour_width { 2 } else { 1 })?;
    }
    None
}

/// `parseAsciiOffsetFields()` with `:`, hours required, up to seconds.
fn ascii_fields(text: &[char], start: usize) -> Option<(i64, usize)> {
    let mut val = [0i64; 3];
    let mut len: [i64; 3] = [0, -1, -1];
    let mut field = 0;
    let mut idx = start;
    while idx < text.len() && field <= 2 {
        let c = text[idx];
        idx += 1;
        if c == ':' {
            if field == 0 {
                if len[0] == 0 {
                    break;
                }
            } else {
                if len[field] != -1 {
                    break;
                }
                len[field] = 0;
            }
            continue;
        } else if len[field] == -1 {
            break;
        }
        let Some(d) = ascii_digit(c) else { break };
        val[field] = val[field] * 10 + d;
        len[field] += 1;
        if len[field] >= 2 {
            field += 1;
        }
    }
    if len[0] == 0 {
        return None;
    }
    if val[0] > MAX_OFFSET_HOUR {
        return Some(((val[0] / 10) * 3_600_000, 1));
    }
    let mut offset = val[0] * 3_600_000;
    let mut parsed = usize::try_from(len[0]).ok()?;
    if len[1] != 2 || val[1] > MAX_OFFSET_MINUTE {
        return Some((offset, parsed));
    }
    offset += val[1] * 60_000;
    parsed += 3;
    if len[2] != 2 || val[2] > MAX_OFFSET_SECOND {
        return Some((offset, parsed));
    }
    offset += val[2] * 1000;
    parsed += 3;
    Some((offset, parsed))
}

/// `parseOffsetISO8601()`: the offset, the end and whether it had
/// digits.
fn iso8601(text: &[char], start: usize, extended_only: bool) -> Option<(i64, usize, bool)> {
    let first = *text.get(start)?;
    if first == 'Z' || first == 'z' {
        return Some((0, start + 1, false));
    }
    let sign = match first {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let mut result = ascii_fields(text, start + 1);
    if let Some((_, len)) = result
        && !extended_only
        && len < 3
        && let Some(basic) = abutting_ascii(text, start + 1, false)
        && basic.1 > len
    {
        result = Some(basic);
    }
    let (offset, len) = result?;
    Some((sign * offset, start + 1 + len, true))
}

/// The zone identifiers ICU knows, longest first match (`parseZoneID()`).
fn zone_id(text: &[char], start: usize) -> Option<(String, usize)> {
    let mut best: Option<(String, usize)> = None;
    for name in tz::db().available() {
        let id: Vec<char> = name.as_str().chars().collect();
        if has_at(text, start, &id) && best.as_ref().is_none_or(|(_, l)| id.len() > *l) {
            best = Some((name.as_str().to_owned(), id.len()));
        }
    }
    best
}

/// Why a zone could not be parsed the way ICU does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unknown;

/// `TimeZoneFormat::parse()` with no parse options: the zone, the end
/// and the time type, `Ok(None)` where ICU finds none. `Err` where ICU
/// could find a zone name this port does not know (`names` are the
/// formatter's zone's and UTC's).
#[expect(
    clippy::too_many_lines,
    reason = "ICU's TimeZoneFormat::parse(), kept in one piece"
)]
pub fn parse(
    style: Style,
    text: &[char],
    start: usize,
    gmt: &Gmt,
    names: &[Name],
) -> Result<Option<(Parsed, usize, TimeType)>, Unknown> {
    let max = text.len();
    let fallback_long = style == Style::SpecificLong;
    let fallback_short = style == Style::SpecificShort;
    let mut evaluated = 0;
    let mut parsed_offset: Option<i64> = None;
    let mut parsed_pos: Option<usize> = None;
    if fallback_long || fallback_short {
        if let Some((offset, end, digits)) = gmt.localized_gmt(text, start) {
            if end == max || digits {
                return Ok(Some((Parsed::Offset(offset), end, TimeType::Unknown)));
            }
            parsed_offset = Some(offset);
            parsed_pos = Some(end);
        }
        evaluated |= LOCALIZED_GMT_FLAG | LOCALIZED_GMT_SHORT_FLAG;
    }
    let found = |p: Parsed, end: usize| Ok(Some((p, end, TimeType::Unknown)));
    match style {
        Style::LocalizedGmt | Style::LocalizedGmtShort => {
            if let Some((offset, end, _)) = gmt.localized_gmt(text, start) {
                return found(Parsed::Offset(offset), end);
            }
            evaluated |= LOCALIZED_GMT_FLAG | LOCALIZED_GMT_SHORT_FLAG;
        }
        Style::IsoBasicShort
        | Style::IsoBasicFixed
        | Style::IsoBasicFull
        | Style::IsoExtendedFixed
        | Style::IsoExtendedFull => {
            if let Some((offset, end, _)) = iso8601(text, start, false) {
                return found(Parsed::Offset(offset), end);
            }
        }
        Style::IsoBasicLocalShort
        | Style::IsoBasicLocalFixed
        | Style::IsoBasicLocalFull
        | Style::IsoExtendedLocalFixed
        | Style::IsoExtendedLocalFull => {
            if let Some((offset, end, true)) = iso8601(text, start, false) {
                return found(Parsed::Offset(offset), end);
            }
        }
        Style::SpecificLong | Style::SpecificShort => {
            let long = style == Style::SpecificLong;
            let mut best: Option<&Name> = None;
            let mut best_end = parsed_pos;
            for name in names.iter().filter(|n| n.long == long) {
                if has_at(text, start, &name.text) {
                    let end = start + name.text.len();
                    if best_end.is_none_or(|b| end > b) {
                        best = Some(name);
                        best_end = Some(end);
                    }
                }
            }
            if let (Some(name), Some(end)) = (best, best_end) {
                return Ok(Some((Parsed::Id(name.zone.clone()), end, name.time_type)));
            }
            // A name of another zone could start here.
            if text.get(start).is_some_and(|c| c.is_alphabetic()) && parsed_pos.is_none() {
                return Err(Unknown);
            }
        }
        Style::ZoneId => {
            if let Some((id, len)) = zone_id(text, start) {
                return found(Parsed::Id(id), start + len);
            }
        }
    }
    evaluated |= style.flag();
    if let (Some(pos), Some(offset)) = (parsed_pos, parsed_offset)
        && pos > start
    {
        return found(Parsed::Offset(offset), pos);
    }
    // ICU's -1 for no position yet.
    let mut parsed_pos: i64 = -1;
    let mut parsed_offset = 0;
    let max_pos = i64::try_from(max).unwrap_or(i64::MAX);
    let try_offset = |result: Option<(i64, usize, bool)>,
                      parsed_pos: &mut i64,
                      parsed_offset: &mut i64|
     -> Option<(i64, usize)> {
        let (offset, end, digits) = result?;
        if end == max || digits {
            return Some((offset, end));
        }
        let end = i64::try_from(end).unwrap_or(i64::MAX);
        if *parsed_pos < end {
            *parsed_offset = offset;
            *parsed_pos = end;
        }
        None
    };
    if parsed_pos < max_pos
        && (evaluated & ISO_Z_STYLE_FLAG == 0 || evaluated & ISO_LOCAL_STYLE_FLAG == 0)
        && let Some((offset, end)) = try_offset(
            iso8601(text, start, false),
            &mut parsed_pos,
            &mut parsed_offset,
        )
    {
        return found(Parsed::Offset(offset), end);
    }
    if parsed_pos < max_pos
        && evaluated & LOCALIZED_GMT_FLAG == 0
        && let Some((offset, end)) = try_offset(
            gmt.localized_gmt(text, start),
            &mut parsed_pos,
            &mut parsed_offset,
        )
    {
        return found(Parsed::Offset(offset), end);
    }
    if parsed_pos < max_pos
        && evaluated & LOCALIZED_GMT_SHORT_FLAG == 0
        && let Some((offset, end)) = try_offset(
            gmt.localized_gmt(text, start),
            &mut parsed_pos,
            &mut parsed_offset,
        )
    {
        return found(Parsed::Offset(offset), end);
    }
    if let Ok(end) = usize::try_from(parsed_pos)
        && end > start
    {
        return found(Parsed::Offset(parsed_offset), end);
    }
    Ok(None)
}
