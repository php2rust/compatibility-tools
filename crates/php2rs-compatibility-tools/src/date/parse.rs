//! The date texts `new DateTimeImmutable($text)`, `modify($text)`,
//! `date_parse($text)` and `DateInterval::createFromDateString($text)`
//! read. Written from the PHP manual ("Supported Date and Time Formats")
//! and from the answers PHP 8.4.27 gave in the oracle
//! (`tests/date/data/date_texts.json`, `php_date.json`, `relative.json`).
//!
//! A text is a list of tokens. At each position PHP reads the longest text
//! that one of its formats accepts ([`FORMATS`]; the first format of the
//! list when two accept the same length), and a byte that starts no format
//! is an error of its own. An error does not end the reading, so a text
//! can have more than one.
//!
//! Upstream: none

use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::OnceLock;

use regex_automata::hybrid::dfa::{Cache, DFA};
use regex_automata::nfa::thompson;
use regex_automata::util::pool::Pool;
use regex_automata::util::syntax;
use regex_automata::{Anchored, Input, MatchKind};

use super::civil::{days_in_month, from_iso_week};
use super::zone::DateTimeZone;

/// `first day of` or `last day of`: the day the relative month gets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DayOf {
    #[default]
    None,
    First,
    Last,
}

/// `<ordinal> <day name> of`: the month the date moves to before the day
/// name is applied.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Special {
    #[default]
    None,
    /// `first monday of` (and `second`... `twelfth`, `next`): day 1 of the
    /// month the relative months give.
    DayOfWeekInMonth,
    /// `last friday of` (and `previous`, `this`): day 1 of the month after.
    LastDayOfWeekInMonth,
}

/// A day name in a relative text: the day (0 is Sunday) and how a date
/// already on that day moves: 0 moves a week (`next monday` on a Monday),
/// 1 stays (`monday`), 2 is the Monday-based week of `next week`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Weekday {
    pub day: i64,
    pub behavior: u8,
}

/// Relative offsets (`+1 day`), added field by field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Relative {
    /// `first day of` / `last day of`, applied after the offsets.
    pub day_of: DayOf,
    /// A day name (`monday`, `next tuesday`), applied before the offsets.
    pub weekday: Option<Weekday>,
    /// `first monday of`, applied first.
    pub special: Special,
    /// `+3 weekdays`, applied last.
    pub weekdays: Option<i64>,
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub microsecond: i64,
}

impl Relative {
    /// `ago`: a Sunday is day 7. PHP keeps the microseconds.
    fn negate(&mut self) {
        for field in [
            &mut self.year,
            &mut self.month,
            &mut self.day,
            &mut self.hour,
            &mut self.minute,
            &mut self.second,
        ] {
            *field = field.wrapping_neg();
        }
        if let Some(weekday) = &mut self.weekday {
            weekday.day = if weekday.day == 0 { -7 } else { -weekday.day };
        }
        if let Some(weekdays) = &mut self.weekdays {
            *weekdays = -*weekdays;
        }
    }
}

/// What a date text sets; `None` is `date_parse()`'s `false`.
#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct Parsed {
    pub year: Option<i64>,
    pub month: Option<i64>,
    pub day: Option<i64>,
    pub hour: Option<i64>,
    pub minute: Option<i64>,
    pub second: Option<i64>,
    /// `fraction`, in microseconds.
    pub fraction: Option<i64>,
    pub relative: Relative,
    pub have_relative: bool,
    pub zone: Option<DateTimeZone>,
    /// The DST flag of the offset or abbreviation written before an
    /// identifier (`-05:00 America/New_York`): it stays when the identifier
    /// replaces the zone, and chooses the time in a fall-back hour.
    pub dst: Option<bool>,
    /// The text names a zone, also one that does not exist.
    pub have_zone: bool,
    /// The text has a zone, also one inside a time.
    pub is_localtime: bool,
    pub have_date: bool,
    pub have_time: bool,
    has_second_zone: bool,
    /// `HHMM` was read as a year.
    year_after_time: bool,
}

impl Parsed {
    /// The start of the epoch at `+00:00`, as an `@seconds` text gives it:
    /// `modify()` takes that zone too.
    pub(crate) fn is_epoch(&self) -> bool {
        (self.year, self.month, self.day) == (Some(1970), Some(1), Some(1))
            && (self.hour, self.minute, self.second) == (Some(0), Some(0), Some(0))
            && self
                .zone
                .as_ref()
                .is_some_and(|zone| zone.timezone_type() == 1 && zone.fixed_offset() == Some(0))
    }
}

/// A warning or an error of a text: its position (the spaces in front do
/// not count), the byte there and PHP's message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Notice {
    pub position: usize,
    pub character: u8,
    pub message: &'static str,
}

/// All that a text gives.
#[derive(Debug, Clone, Default)]
pub(crate) struct Scan {
    pub parsed: Parsed,
    pub warnings: Vec<Notice>,
    pub errors: Vec<Notice>,
}

/// Why a text was not read: its first error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ParseError(Notice);

impl ParseError {
    fn text(&self) -> String {
        let Notice {
            position,
            character,
            message,
        } = self.0;
        let character = if character.is_ascii() {
            char::from(character)
        } else {
            char::REPLACEMENT_CHARACTER
        };
        format!("at position {position} ({character}): {message}")
    }

    /// `Unknown or bad format (...) at position N (c): message`, the
    /// message of `DateInterval::createFromDateString()`.
    pub(crate) fn interval_message(&self, text: &str) -> String {
        format!("Unknown or bad format ({text}) {}", self.text())
    }

    /// `Failed to parse time string (...) at position N (c): message`.
    pub fn message(&self, text: &str) -> String {
        format!("Failed to parse time string ({text}) {}", self.text())
    }
}

const UNEXPECTED: &str = "Unexpected character";
const NOT_FOUND: &str = "The timezone could not be found in the database";
const DOUBLE_DATE: &str = "Double date specification";
const DOUBLE_TIME: &str = "Double time specification";
const DOUBLE_ZONE: &str = "Double timezone specification";

/// What a token is, and so what it sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    End,
    Separator,
    Yesterday,
    Now,
    Noon,
    Midnight,
    Tomorrow,
    Timestamp,
    FirstOrLastDayOf,
    BackOrFrontOf,
    WeekdayOf,
    Time12,
    Time24,
    /// `HHMM`: a year when the text has a time already.
    TimeNoColon,
    TimeNoColonSeconds,
    AmericanDate,
    /// `YYYY/MM/DD`, `YYYY-MM-DD`, `+YYYY-MM-DD`.
    YearMonthDay,
    YearMonth,
    PointedDate,
    DayMonthYear,
    MonthYear,
    YearTextualMonth,
    MonthDayYear,
    MonthDay,
    DayMonth,
    MonthDayTime,
    MonthDayTime12,
    MonthAbbreviationDayYear,
    YearMonthAbbreviationDay,
    Year,
    Month,
    DateNoColon,
    CommonLog,
    DateTime,
    DateTimeNoColon,
    IsoWeek,
    YearDay,
    RelativeText,
    RelativeTextWeek,
    Ago,
    DayName,
    Relative,
    Zone,
}

/// The formats, in PHP's order of preference for texts of the same
/// length. `{name}` is a part of [`PARTS`].
const FORMATS: &[(Format, &str)] = &[
    (Format::Yesterday, "yesterday"),
    (Format::Now, "now"),
    (Format::Noon, "noon"),
    (Format::Midnight, "midnight|today"),
    (Format::Tomorrow, "tomorrow"),
    (Format::Timestamp, r"@-?[0-9]+(?:\.[0-9]{0,6})?"),
    (Format::FirstOrLastDayOf, "(?:first|last) day of"),
    (
        Format::BackOrFrontOf,
        "(?:back|front) of {hour24}(?:{space}?{meridian})?",
    ),
    (
        Format::WeekdayOf,
        "{ordinal}{space}(?:{dayfull}s?|{dayabbr}){space}of",
    ),
    (
        Format::Time12,
        "{hour12}(?:[:.]{minute2}|[:.]{minute}[:.]{second2})?{space}?{meridian}",
    ),
    (
        Format::Time12,
        "{hour12}:{minute2}:{second2}[:.][0-9]+{meridian}",
    ),
    (
        Format::Time24,
        "t{hour24}|t?{hour24}[:.]{minute}(?:[:.]{second}(?:[.][0-9]+)?)?",
    ),
    (Format::TimeNoColon, "t?{hour24two}{minute2}"),
    (
        Format::TimeNoColonSeconds,
        "t?{hour24two}{minute2}{second2}",
    ),
    (Format::AmericanDate, "{month}/{day}(?:/{year})?"),
    (
        Format::YearMonthDay,
        "{year4}/{month}/{day}|{year4}/{month2}/{day2}/|{year}-{month}-{day}|[+-]?{year4}-{month2}-{day2}|[+-][0-9]{5,19}-{month2}-{day2}",
    ),
    (Format::YearMonth, "{year4}-{month}"),
    (
        Format::PointedDate,
        r"{day}[.\t-]{month}[.-]{year4}|{day}[.\t]{month}\.[0-9]{2}",
    ),
    (
        Format::DayMonthYear,
        r"{day}[ \t.-]*{monthtext}[ \t.-]*{year}",
    ),
    (Format::MonthYear, r"{monthtext}[ .\t-]*{year4}"),
    (Format::YearTextualMonth, r"{year4}[ .\t-]*{monthtext}"),
    (
        Format::MonthDayYear,
        r"{monthtext}[ .\t-]*{day}(?-i:[,.stndrh\t ])+{year}",
    ),
    (
        Format::MonthDay,
        r"{monthtext}[ .\t-]*{day}(?-i:[,.stndrh\t\x00 ])+",
    ),
    (Format::DayMonth, r"{day}[ .\t-]*{monthtext}"),
    (
        Format::MonthDayTime,
        r"{monthtext}[ .\t-]*{day}(?-i:[,.stndrh\t ])+t?{hour24}[:.]{minute}(?:[:.]{second}|[:.]{second2}{space}?{zone})?",
    ),
    (
        Format::MonthDayTime12,
        r"{monthtext}[ .\t-]*{day}(?-i:[,.stndrh\t ])+{hour12}(?:[:.]{minute2}|[:.]{minute}[:.]{second2}){space}?{meridian}",
    ),
    (
        Format::MonthAbbreviationDayYear,
        "{monthabbr}-{day2}-{year}",
    ),
    (
        Format::YearMonthAbbreviationDay,
        "{year}-{monthabbr}-{day2}",
    ),
    (Format::Year, "{year4}"),
    (Format::Month, "{monthname}"),
    (Format::DateNoColon, "{year4}{month2}{day2}"),
    (
        Format::CommonLog,
        "{day}/{monthabbr}/{year4}:{hour24two}:{minute2}:{second2}{space}{correction}",
    ),
    (
        Format::DateTime,
        "{year4}-{month}-{day}(?-i:T){hour24}:{minute}:{second}|{year4}-{month2}-{day2}(?-i:T){hour24two}:{minute2}:{second2}[.][0-9]+{correction}?",
    ),
    (
        Format::DateTime,
        "{year4}:{month2}:{day2} {hour24two}:{minute2}:{second2}",
    ),
    (
        Format::DateTimeNoColon,
        "{year4}{month2}{day2}(?:T{hour24}:{minute2}:{second2}|t{hour24}{minute2}{second2})",
    ),
    (
        Format::IsoWeek,
        "{year4}-?(?-i:W)(?:0[1-9]|[1-4][0-9]|5[0-3])(?:-?[0-7])?",
    ),
    (
        Format::YearDay,
        r"{year4}[.-]?(?:00[1-9]|0[1-9][0-9]|[12][0-9]{2}|3[0-5][0-9]|36[0-6])",
    ),
    (
        Format::RelativeTextWeek,
        "(?:next|last|previous|this){space}week",
    ),
    (Format::RelativeText, "{ordinal}{space}{unit}"),
    (Format::Ago, "ago"),
    (Format::DayName, "{dayfull}s?|{dayabbr}|weekdays?"),
    (
        Format::Relative,
        r"[+-]*[ \t]*[0-9]{1,13}{space}?(?:{unit}|week)",
    ),
    (Format::Zone, "{zone}"),
    (Format::Separator, r"[ .,\t\n]"),
    (Format::End, r"\x00"),
];

const PARTS: &[(&str, &str)] = &[
    ("zone", "(?:{correction}|{zonename})"),
    (
        "zonename",
        r"(?:\(?[a-z]{1,6}\)?|(?-i:[A-Z][a-z]+(?:[_/-][A-Za-z]+)+))",
    ),
    (
        "correction",
        "(?:(?-i:GMT)?[+-](?:{hour24}(?::?{minute})?|{hour24two}{minute2}{second2}|{hour24two}:{minute2}:{second2}))",
    ),
    (
        "unit",
        r"(?:ms|µs|(?:msec|millisecond|µsec|microsecond|usec|sec|second|min|minute|hour|day|fortnight|forthnight|month|year)s?|weeks|weekdays?|{dayfull}s?|{dayabbr})",
    ),
    (
        "ordinal",
        "(?:first|second|third|fourth|fifth|sixth|seventh|eighth?|ninth|tenth|eleventh|twelfth|next|last|previous|this)",
    ),
    (
        "dayfull",
        "(?:sunday|monday|tuesday|wednesday|thursday|friday|saturday)",
    ),
    ("dayabbr", "(?:sun|mon|tue|wed|thu|fri|sat)"),
    ("space", r"(?:[ \t]+)"),
    ("meridian", r"(?:[ap]\.?m\.?[\x00\t ])"),
    ("hour24two", "(?:[01][0-9]|2[0-4])"),
    ("hour24", "(?:[01]?[0-9]|2[0-4])"),
    ("hour12", "(?:0?[1-9]|1[0-2])"),
    ("minute2", "[0-5][0-9]"),
    ("minute", "[0-5]?[0-9]"),
    ("second2", "(?:[0-5][0-9]|60)"),
    ("second", "(?:[0-5]?[0-9]|60)"),
    (
        "monthtext",
        "(?:{monthname}|(?-i:I{1,3}|I[VX]|VI{0,3}|XI{0,2}))",
    ),
    (
        "monthname",
        "(?:january|february|march|april|may|june|july|august|september|october|november|december|{monthabbr})",
    ),
    (
        "monthabbr",
        "(?:jan|feb|mar|apr|may|jun|jul|aug|sept?|oct|nov|dec)",
    ),
    ("month2", "(?:0[0-9]|1[0-2])"),
    ("month", "(?:0?[0-9]|1[0-2])"),
    ("day2", "(?:0[0-9]|[12][0-9]|3[01])"),
    ("day", "(?:(?:[0-2]?[0-9]|3[01])(?-i:st|nd|rd|th)?)"),
    ("year4", "[0-9]{4}"),
    ("year", "[0-9]{1,4}"),
];

/// The automaton of all formats, with the states it has made so far.
struct Automaton {
    dfa: DFA,
    caches: Pool<Cache, Box<dyn Fn() -> Cache + Send + Sync + UnwindSafe + RefUnwindSafe>>,
}

impl Automaton {
    fn get() -> Option<&'static Self> {
        static AUTOMATON: OnceLock<Option<Automaton>> = OnceLock::new();
        AUTOMATON.get_or_init(Self::build).as_ref()
    }

    fn build() -> Option<Self> {
        let patterns: Vec<String> = FORMATS
            .iter()
            .map(|(_, format)| {
                // A part can hold parts that follow it in the list.
                let format = PARTS
                    .iter()
                    .fold((*format).to_owned(), |format, (name, part)| {
                        format.replace(&format!("{{{name}}}"), part)
                    });
                format!("(?i-u:{format})")
            })
            .collect();
        let dfa = DFA::builder()
            .configure(DFA::config().match_kind(MatchKind::All))
            .syntax(syntax::Config::new().utf8(false))
            .thompson(thompson::Config::new().utf8(false))
            .build_many(&patterns)
            .ok()?;
        let maker = dfa.clone();
        Some(Self {
            dfa,
            caches: Pool::new(Box::new(move || maker.create_cache())),
        })
    }

    /// The longest format at `start`, and where it ends.
    fn next(&self, cache: &mut Cache, text: &[u8], start: usize) -> Option<(Format, usize)> {
        let input = Input::new(text).range(start..).anchored(Anchored::Yes);
        let found = self.dfa.try_search_fwd(cache, &input).ok()??;
        let (format, _) = FORMATS.get(found.pattern().as_usize())?;
        Some((*format, found.offset()))
    }
}

/// Reads a token's numbers and words one after another.
struct Token<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Token<'a> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn skip_while(&mut self, skip: impl Fn(u8) -> bool) {
        while self.peek().is_some_and(&skip) {
            self.at += 1;
        }
    }

    fn take_while(&mut self, take: impl Fn(u8) -> bool) -> &'a [u8] {
        let start = self.at;
        self.skip_while(take);
        &self.text[start..self.at]
    }

    /// The next number, of at most `length` digits.
    fn digits(&mut self, length: usize) -> &'a [u8] {
        self.skip_while(|b| !b.is_ascii_digit());
        let start = self.at;
        let end = self.text.len().min(start.saturating_add(length));
        while self.at < end && self.text[self.at].is_ascii_digit() {
            self.at += 1;
        }
        &self.text[start..self.at]
    }

    fn number(&mut self, length: usize) -> i64 {
        number(self.digits(length))
    }

    /// A year: one below 70 is 20xx, one below 100 is 19xx, unless it is
    /// written with four digits.
    fn year(&mut self) -> i64 {
        let digits = self.digits(4);
        let year = number(digits);
        match year {
            _ if digits.len() == 4 => year,
            0..70 => year + 2000,
            70..100 => year + 1900,
            _ => year,
        }
    }

    /// The next word, in lower case.
    fn word(&mut self) -> Vec<u8> {
        self.skip_while(|b| !b.is_ascii_alphabetic());
        self.take_while(|b| b.is_ascii_alphabetic())
            .to_ascii_lowercase()
    }

    fn month(&mut self) -> i64 {
        month_number(&self.word())
    }

    /// The digits after a `.` or `:`, in microseconds: PHP keeps six.
    fn fraction(&mut self) -> i64 {
        let digits = self.digits(usize::MAX);
        (0..6).fold(0, |value, i| {
            value * 10 + digits.get(i).map_or(0, |b| i64::from(b - b'0'))
        })
    }

    /// Whether the token goes on with a digit after a `.` or `:`.
    fn has_part(&self) -> bool {
        matches!(self.text.get(self.at..self.at + 2), Some([b'.' | b':', digit]) if digit.is_ascii_digit())
    }
}

fn number(digits: &[u8]) -> i64 {
    digits.iter().fold(0i64, |value, b| {
        value.saturating_mul(10).saturating_add(i64::from(b - b'0'))
    })
}

/// The month a month name, its abbreviation or a Roman number names.
fn month_number(lower: &[u8]) -> i64 {
    const NAMES: [&[u8]; 12] = [
        b"jan", b"feb", b"mar", b"apr", b"may", b"jun", b"jul", b"aug", b"sep", b"oct", b"nov",
        b"dec",
    ];
    const ROMAN: [&[u8]; 12] = [
        b"i", b"ii", b"iii", b"iv", b"v", b"vi", b"vii", b"viii", b"ix", b"x", b"xi", b"xii",
    ];
    (1..)
        .zip(NAMES.iter().zip(ROMAN))
        .find(|(_, (name, roman))| lower.starts_with(name) || lower == *roman)
        .map_or(0, |(month, _)| month)
}

/// The day (0 is Sunday) that a day name or its abbreviation names.
fn weekday_number(lower: &[u8]) -> Option<i64> {
    const NAMES: [&[u8]; 7] = [b"sun", b"mon", b"tue", b"wed", b"thu", b"fri", b"sat"];
    (0..)
        .zip(NAMES)
        .find(|(_, name)| lower.starts_with(name))
        .map(|(day, _)| day)
}

/// `first` to `twelfth`, `next`, `last`, `previous` and `this`.
const fn ordinal_number(lower: &[u8]) -> i64 {
    match lower {
        b"last" | b"previous" => -1,
        b"this" => 0,
        b"second" => 2,
        b"third" => 3,
        b"fourth" => 4,
        b"fifth" => 5,
        b"sixth" => 6,
        b"seventh" => 7,
        b"eight" | b"eighth" => 8,
        b"ninth" => 9,
        b"tenth" => 10,
        b"eleventh" => 11,
        b"twelfth" => 12,
        _ => 1,
    }
}

/// Reads a date text, or gives its first error.
pub(crate) fn parse(text: &str) -> Result<Parsed, ParseError> {
    let scan = scan(text);
    match scan.errors.first() {
        Some(error) => Err(ParseError(*error)),
        None => Ok(scan.parsed),
    }
}

const fn is_blank(byte: u8) -> bool {
    byte.is_ascii_whitespace() || byte == 0x0b
}

/// Reads a date text with all its warnings and errors.
pub(crate) fn scan(text: &str) -> Scan {
    let text = text.as_bytes();
    let start = text.iter().take_while(|&&b| is_blank(b)).count();
    let end = text
        .iter()
        .rposition(|&b| !is_blank(b))
        .map_or(0, |at| at + 1);
    let mut scanner = Scanner {
        text: text.get(start..end).unwrap_or_default().to_vec(),
        start: 0,
        out: Scan::default(),
    };
    if scanner.text.is_empty() {
        scanner.out.errors.push(Notice {
            position: 0,
            character: b' ',
            message: "Empty string",
        });
        return scanner.out;
    }
    scanner.run();
    scanner.out
}

struct Scanner {
    text: Vec<u8>,
    /// Where the current token starts.
    start: usize,
    out: Scan,
}

impl Scanner {
    fn notice(&self, position: usize, message: &'static str) -> Notice {
        Notice {
            position,
            character: self.text.get(position).copied().unwrap_or(0),
            message,
        }
    }

    fn error(&mut self, message: &'static str) {
        let notice = self.notice(self.start, message);
        self.out.errors.push(notice);
    }

    fn run(&mut self) {
        let Some(automaton) = Automaton::get() else {
            return self.error(UNEXPECTED);
        };
        let mut cache = automaton.caches.get();
        // PHP reads the end of the text as a byte of the last token.
        let mut text = self.text.clone();
        text.push(0);
        while self.start < text.len() {
            let Some((format, end)) = automaton.next(&mut cache, &text, self.start) else {
                self.error(UNEXPECTED);
                self.start += 1;
                continue;
            };
            if format == Format::End {
                break;
            }
            let mut token = Token {
                text: &text[..end],
                at: self.start,
            };
            self.read(format, &mut token);
            self.start = end;
        }
        self.check();
    }

    /// The warnings for a date or a time that does not exist.
    fn check(&mut self) {
        let p = &self.out.parsed;
        let invalid_time = p.have_time
            && !(p.hour.is_none_or(|h| (0..24).contains(&h))
                && p.minute.is_none_or(|i| (0..60).contains(&i))
                && p.second.is_none_or(|s| (0..60).contains(&s)));
        let invalid_date = p.have_date
            && match (p.year, p.month, p.day) {
                (year, Some(month), Some(day)) => {
                    !(1..=12).contains(&month)
                        || !(1..=days_in_month(year.unwrap_or(2000), month)).contains(&day)
                }
                _ => true,
            };
        let at = self.text.len() + 1;
        for (invalid, message) in [
            (invalid_time, "The parsed time was invalid"),
            (invalid_date, "The parsed date was invalid"),
        ] {
            if invalid {
                self.out.warnings.push(Notice {
                    position: at,
                    character: 0,
                    message,
                });
            }
        }
    }

    /// Whether the token can set the date; an error when the text has one.
    fn new_date(&mut self) -> bool {
        if self.out.parsed.have_date {
            self.error(DOUBLE_DATE);
            return false;
        }
        self.out.parsed.have_date = true;
        true
    }

    fn new_time(&mut self) -> bool {
        if self.out.parsed.have_time {
            self.error(DOUBLE_TIME);
            return false;
        }
        self.unset_time();
        self.out.parsed.have_time = true;
        true
    }

    const fn set_date(&mut self, year: i64, month: i64, day: i64) {
        let p = &mut self.out.parsed;
        (p.year, p.month, p.day) = (Some(year), Some(month), Some(day));
    }

    const fn set_time(&mut self, hour: i64, minute: i64, second: i64, fraction: i64) {
        let p = &mut self.out.parsed;
        (p.hour, p.minute) = (Some(hour), Some(minute));
        (p.second, p.fraction) = (Some(second), Some(fraction));
    }

    /// `now`, `today` and the other words that change the time.
    const fn unset_time(&mut self) {
        self.set_time(0, 0, 0, 0);
        self.out.parsed.have_time = false;
    }

    /// The hour that `am` or `pm` after it makes.
    fn meridian(token: &mut Token, hour: i64) -> i64 {
        token.skip_while(|b| !matches!(b, b'a' | b'A' | b'p' | b'P'));
        match token.peek() {
            Some(b'a' | b'A') if hour == 12 => 0,
            Some(b'p' | b'P') if hour != 12 => hour + 12,
            _ => hour,
        }
    }

    /// `H[:M[:S[:fraction]]]` and `am` or `pm`.
    fn time12(&mut self, token: &mut Token) {
        let hour = token.number(2);
        let mut parts = [0; 2];
        for part in &mut parts {
            if token.has_part() {
                *part = token.number(2);
            }
        }
        let fraction = if token.has_part() {
            token.fraction()
        } else {
            0
        };
        let hour = Self::meridian(token, hour);
        self.set_time(hour, parts[0], parts[1], fraction);
    }

    /// `H:M[:S[.fraction]]`.
    fn time24(&mut self, token: &mut Token) {
        let (hour, minute) = (token.number(2), token.number(2));
        let second = if token.has_part() { token.number(2) } else { 0 };
        let fraction = if token.has_part() {
            token.fraction()
        } else {
            0
        };
        self.set_time(hour, minute, second, fraction);
    }

    fn read(&mut self, format: Format, token: &mut Token) {
        match format {
            Format::End | Format::Separator | Format::Now => {}
            Format::Yesterday | Format::Tomorrow => {
                self.out.parsed.have_relative = true;
                self.unset_time();
                self.out.parsed.relative.day = if format == Format::Tomorrow { 1 } else { -1 };
            }
            Format::Noon => {
                self.unset_time();
                self.out.parsed.have_time = true;
                self.out.parsed.hour = Some(12);
            }
            Format::Midnight => self.unset_time(),
            Format::Timestamp => self.timestamp(token),
            Format::FirstOrLastDayOf => {
                self.out.parsed.have_relative = true;
                self.out.parsed.relative.day_of = if token.word() == b"first" {
                    DayOf::First
                } else {
                    DayOf::Last
                };
            }
            Format::BackOrFrontOf => {
                self.unset_time();
                self.out.parsed.have_time = true;
                let back = token.word() == b"back";
                // The hour goes back before `am` or `pm` changes it.
                let hour = token.number(2) - i64::from(!back);
                let hour = Self::meridian(token, hour);
                self.set_time(hour, if back { 15 } else { 45 }, 0, 0);
            }
            Format::WeekdayOf => self.weekday_of(token),
            Format::Time12
            | Format::Time24
            | Format::TimeNoColon
            | Format::TimeNoColonSeconds
            | Format::MonthDayTime
            | Format::MonthDayTime12
            | Format::CommonLog
            | Format::DateTime
            | Format::DateTimeNoColon => self.time(format, token),
            Format::RelativeText
            | Format::RelativeTextWeek
            | Format::Ago
            | Format::DayName
            | Format::Relative => self.relative(format, token),
            Format::Zone => self.zone(token),
            _ => self.date(format, token),
        }
    }

    fn timestamp(&mut self, token: &mut Token) {
        self.out.parsed.have_relative = true;
        self.unset_time();
        self.out.parsed.have_date = false;
        if self.out.parsed.have_zone {
            // PHP keeps the zone and forgets the date.
            self.set_date(0, 0, 0);
            return self.second_zone();
        }
        self.set_date(1970, 1, 1);
        let negative = token.text.get(token.at + 1) == Some(&b'-');
        let sign = if negative { -1 } else { 1 };
        let seconds = sign * token.number(usize::MAX);
        let p = &mut self.out.parsed;
        p.relative.second = p.relative.second.wrapping_add(seconds);
        if token.has_part() {
            p.relative.microsecond = sign * token.fraction();
        } else if token.at < token.text.len() {
            self.error("Found unexpected data");
        }
        self.out.parsed.zone = Some(DateTimeZone::offset(0));
        self.out.parsed.is_localtime = true;
        self.out.parsed.have_zone = true;
    }

    fn time(&mut self, format: Format, token: &mut Token) {
        match format {
            Format::Time12 => {
                if self.new_time() {
                    self.time12(token);
                }
            }
            Format::MonthDayTime12 => {
                if self.new_date() {
                    let p = &mut self.out.parsed;
                    (p.month, p.day) = (Some(token.month()), Some(token.number(2)));
                    if self.new_time() {
                        self.time12(token);
                    }
                }
            }
            Format::Time24 => {
                if self.new_time() {
                    self.time24(token);
                }
            }
            Format::TimeNoColon => {
                // The first is a time, the second a year.
                let p = &mut self.out.parsed;
                if p.have_time && p.year_after_time {
                    self.error(DOUBLE_TIME);
                } else if p.have_time {
                    p.year_after_time = true;
                    p.year = Some(token.year());
                } else {
                    p.have_time = true;
                    (p.hour, p.minute) = (Some(token.number(2)), Some(token.number(2)));
                    p.second = Some(0);
                }
            }
            Format::TimeNoColonSeconds => {
                if self.new_time() {
                    self.set_time(token.number(2), token.number(2), token.number(2), 0);
                }
            }
            Format::MonthDayTime => {
                if self.new_date() {
                    let p = &mut self.out.parsed;
                    (p.month, p.day) = (Some(token.month()), Some(token.number(2)));
                    if self.new_time() {
                        let (hour, minute) = (token.number(2), token.number(2));
                        // PHP takes seconds after a `.` for a zone.
                        let second = if token.peek() == Some(b':') {
                            token.number(2)
                        } else {
                            0
                        };
                        self.set_time(hour, minute, second, 0);
                        self.zone_after(token);
                    }
                }
            }
            Format::CommonLog => {
                if self.new_time() && self.new_date() {
                    let (day, month) = (token.number(2), token.month());
                    self.set_date(token.number(4), month, day);
                    self.set_time(token.number(2), token.number(2), token.number(2), 0);
                    self.zone_after(token);
                }
            }
            Format::DateTime => {
                if self.new_time() && self.new_date() {
                    self.set_date(token.number(4), token.number(2), token.number(2));
                    self.time24(token);
                    self.zone_after(token);
                }
            }
            _ => {
                if self.new_time() && self.new_date() {
                    self.set_date(token.number(4), token.number(2), token.number(2));
                    self.set_time(token.number(2), token.number(2), token.number(2), 0);
                }
            }
        }
    }

    fn date(&mut self, format: Format, token: &mut Token) {
        // A year is no date: a text can have both.
        if format == Format::Year {
            self.out.parsed.year = Some(token.number(4));
            return;
        }
        if !self.new_date() {
            return;
        }
        match format {
            Format::AmericanDate => {
                let p = &mut self.out.parsed;
                (p.month, p.day) = (Some(token.number(2)), Some(token.number(2)));
                // PHP does not read the year after a day with `st` or `th`.
                if token.peek() == Some(b'/') {
                    p.year = Some(token.year());
                }
            }
            Format::YearMonthDay => {
                let sign = token.peek();
                let year = if matches!(sign, Some(b'+' | b'-')) {
                    let year = token.number(19);
                    if sign == Some(b'-') { -year } else { year }
                } else {
                    token.year()
                };
                self.set_date(year, token.number(2), token.number(2));
            }
            Format::YearMonth => self.set_date(token.number(4), token.number(2), 1),
            Format::PointedDate => {
                let (day, month) = (token.number(2), token.number(2));
                self.set_date(token.year(), month, day);
            }
            Format::DayMonthYear => {
                let day = token.number(2);
                Self::skip_suffix(token);
                let month = token.month();
                self.set_date(token.year(), month, day);
            }
            Format::MonthYear => {
                let month = token.month();
                self.set_date(token.number(4), month, 1);
            }
            Format::YearTextualMonth => self.set_date(token.number(4), token.month(), 1),
            Format::MonthDayYear | Format::MonthAbbreviationDayYear => {
                let (month, day) = (token.month(), token.number(2));
                self.set_date(token.year(), month, day);
            }
            Format::MonthDay => {
                let p = &mut self.out.parsed;
                p.year = None;
                (p.month, p.day) = (Some(token.month()), Some(token.number(2)));
            }
            Format::DayMonth => {
                let day = token.number(2);
                Self::skip_suffix(token);
                let p = &mut self.out.parsed;
                (p.month, p.day) = (Some(token.month()), Some(day));
            }
            Format::YearMonthAbbreviationDay => {
                self.set_date(token.year(), token.month(), token.number(2));
            }
            Format::Month => self.out.parsed.month = Some(token.month()),
            Format::DateNoColon => {
                self.set_date(token.number(4), token.number(2), token.number(2));
            }
            Format::YearDay => self.set_date(token.number(4), 1, token.number(3)),
            _ => self.iso_week(token),
        }
    }

    /// The `st`, `nd`, `rd` or `th` of a day.
    fn skip_suffix(token: &mut Token) {
        let suffix = token
            .text
            .get(token.at..token.at + 2)
            .map(<[u8]>::to_ascii_lowercase);
        if matches!(suffix.as_deref(), Some(b"st" | b"nd" | b"rd" | b"th")) {
            token.at += 2;
        }
    }

    /// `YYYY-Www[-D]`: the first of January and the days to the date.
    fn iso_week(&mut self, token: &mut Token) {
        let (year, week) = (token.number(4), token.number(2));
        let day = token.digits(1);
        let day = if day.is_empty() { 1 } else { number(day) };
        self.set_date(year, 1, 1);
        let first = super::civil::days_from_civil(year, 1, 1);
        let p = &mut self.out.parsed;
        p.have_relative = true;
        p.relative.day = from_iso_week(year, week, day) - first;
    }

    fn weekday_of(&mut self, token: &mut Token) {
        self.unset_time();
        let amount = ordinal_number(&token.word());
        let day = weekday_number(&token.word()).unwrap_or(0);
        let (special, weeks, behavior) = if amount > 0 {
            (Special::DayOfWeekInMonth, amount - 1, 1)
        } else {
            (Special::LastDayOfWeekInMonth, amount, u8::from(amount == 0))
        };
        let p = &mut self.out.parsed;
        p.have_relative = true;
        p.relative.special = special;
        p.relative.weekdays = None;
        p.relative.day = p.relative.day.wrapping_add(weeks * 7);
        p.relative.weekday = Some(Weekday { day, behavior });
    }

    fn relative(&mut self, format: Format, token: &mut Token) {
        // `ago` alone is no relative part.
        self.out.parsed.have_relative |= format != Format::Ago;
        match format {
            Format::Ago => self.out.parsed.relative.negate(),
            Format::DayName => {
                self.unset_time();
                let word = token.word();
                let day = weekday_number(&word).unwrap_or(1);
                let r = &mut self.out.parsed.relative;
                let behavior = match r.weekday {
                    Some(Weekday { behavior: 2, .. }) => 2,
                    _ => 1,
                };
                r.weekday = Some(Weekday { day, behavior });
            }
            Format::RelativeTextWeek => {
                let amount = ordinal_number(&token.word());
                let r = &mut self.out.parsed.relative;
                r.day = r.day.wrapping_add(amount * 7);
                r.weekday = Some(Weekday {
                    day: r.weekday.map_or(1, |w| w.day),
                    behavior: 2,
                });
            }
            Format::RelativeText => {
                let amount = ordinal_number(&token.word());
                let unit = Self::unit_word(token);
                let behavior = u8::from(amount == 0);
                self.add(amount, &unit, behavior, true);
            }
            _ => {
                let signs = token.take_while(|b| !b.is_ascii_digit());
                let is_negative = signs.iter().fold(false, |is, &b| is ^ (b == b'-'));
                let value = token.number(usize::MAX);
                let value = if is_negative { -value } else { value };
                let unit = Self::unit_word(token);
                self.add(value, &unit, 1, false);
            }
        }
    }

    fn unit_word(token: &mut Token) -> Vec<u8> {
        token.skip_while(|b| matches!(b, b' ' | b'\t'));
        token.take_while(|_| true).to_ascii_lowercase()
    }

    /// Adds `value` of a unit.
    fn add(&mut self, value: i64, unit: &[u8], behavior: u8, unset_time: bool) {
        let r = &mut self.out.parsed.relative;
        let (field, factor) = match unit {
            b"ms" | b"msec" | b"msecs" | b"millisecond" | b"milliseconds" => {
                (&mut r.microsecond, 1000)
            }
            b"sec" | b"secs" | b"second" | b"seconds" => (&mut r.second, 1),
            b"min" | b"mins" | b"minute" | b"minutes" => (&mut r.minute, 1),
            b"hour" | b"hours" => (&mut r.hour, 1),
            b"day" | b"days" => (&mut r.day, 1),
            b"week" | b"weeks" => (&mut r.day, 7),
            b"fortnight" | b"fortnights" | b"forthnight" | b"forthnights" => (&mut r.day, 14),
            b"month" | b"months" => (&mut r.month, 1),
            b"year" | b"years" => (&mut r.year, 1),
            b"weekday" | b"weekdays" => {
                r.weekdays = Some(value);
                r.special = Special::None;
                if unset_time {
                    self.unset_time();
                }
                return;
            }
            _ => {
                if let Some(day) = weekday_number(unit) {
                    let weeks = if value > 0 { value - 1 } else { value };
                    r.day = r.day.wrapping_add(weeks.wrapping_mul(7));
                    r.weekday = Some(Weekday { day, behavior });
                    if unset_time {
                        self.unset_time();
                    }
                    return;
                }
                (&mut r.microsecond, 1)
            }
        };
        *field = field.wrapping_add(value.wrapping_mul(factor));
    }

    /// The zone after a time in the same token, when it has one. It
    /// replaces the zone of the text, and a zone after it replaces it.
    fn zone_after(&mut self, token: &mut Token) {
        if token.at < token.text.len() {
            self.set_zone(token);
        }
    }

    fn zone(&mut self, token: &mut Token) {
        if self.out.parsed.have_zone {
            self.second_zone();
        } else {
            self.out.parsed.have_zone = true;
            self.set_zone(token);
        }
    }

    /// A second zone is a warning, a third one an error.
    fn second_zone(&mut self) {
        if self.out.parsed.has_second_zone {
            self.error(DOUBLE_ZONE);
        } else {
            let notice = self.notice(self.start, DOUBLE_ZONE);
            self.out.warnings.push(notice);
            self.out.parsed.has_second_zone = true;
        }
    }

    fn set_zone(&mut self, token: &mut Token) {
        self.out.parsed.is_localtime = true;
        token.skip_while(|b| matches!(b, b' ' | b'\t' | b'('));
        let text = &token.text[token.at..];
        if let [_, _, _, b'+' | b'-', ..] = text
            && text.starts_with(b"GMT")
        {
            token.at += 3;
        }
        let zone = match token.peek() {
            Some(sign @ (b'+' | b'-')) => {
                let seconds = correction(token);
                Some(DateTimeZone::offset(if sign == b'-' {
                    -seconds
                } else {
                    seconds
                }))
            }
            _ => zone_name(token.take_while(|b| b != b')')),
        };
        let found = zone.is_some();
        if let Some(dst) = zone.as_ref().and_then(DateTimeZone::fixed_dst) {
            self.out.parsed.dst = Some(dst);
        }
        // An unknown zone after one of a time token leaves that zone without its
        // offset.
        let before = &mut self.out.parsed.zone;
        *before = zone.or_else(|| before.take().map(DateTimeZone::without_offset));
        if !found {
            self.error(NOT_FOUND);
        }
    }
}

/// The seconds of `+H`, `+HMM`, `+HHMM`, `+H:M`, `+HHMMSS` or `+HH:MM:SS`.
fn correction(token: &mut Token) -> i32 {
    token.at += 1;
    let digits = token.take_while(|b| b.is_ascii_digit());
    let mut rest = || {
        if token.peek() == Some(b':') {
            token.number(2)
        } else {
            0
        }
    };
    let (hours, minutes, seconds) = match *digits {
        [_] | [_, _] => (number(digits), rest(), rest()),
        [_, _, _] => (number(&digits[..1]), number(&digits[1..]), 0),
        _ => (
            number(&digits[..2]),
            number(&digits[2..4]),
            number(&digits[4..]),
        ),
    };
    i32::try_from(hours * 3600 + minutes * 60 + seconds).unwrap_or(0)
}

/// The zone of an abbreviation or an identifier.
fn zone_name(name: &[u8]) -> Option<DateTimeZone> {
    let name = str::from_utf8(name).ok()?;
    // `UTC` as written is the identifier, another case the abbreviation,
    // as for `new DateTimeZone()`.
    if name == "UTC" {
        return Some(DateTimeZone::utc());
    }
    DateTimeZone::abbreviation(&name.to_ascii_lowercase())
        .or_else(|| DateTimeZone::identifier(name))
}
