//! ICU 78.3's number data per locale (`data/number_formats.tsv`,
//! `data/number_currencies.tsv`, `data/currency_digits.tsv`, written by
//! `scripts/intl_format_number_data.py` from the recorded answers, and
//! `data/number_approximately.tsv`, by `scripts/intl_format_approximately.py`,
//! and `data/numbering_*.tsv`, by `scripts/intl_format_numbering.py`).
//!
//! Upstream: none (PHP's ext/intl)

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::intl_format::date_patterns::Table;

/// The patterns of the `DECIMAL`, `PERCENT`, `CURRENCY` and `SCIENTIFIC`
/// styles, the 18 symbols, the currency.
const FORMATS: usize = 4 + SYMBOLS + 1;

/// The number of symbols (`NumberFormatter`'s `*_SYMBOL` constants).
pub const SYMBOLS: usize = 18;

/// `NumberFormatter::ZERO_DIGIT_SYMBOL`.
const ZERO_DIGIT: usize = 4;

fn formats() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        Table::read(
            include_str!("../../data/intl_format/number_formats.tsv"),
            FORMATS,
        )
    })
}

fn currencies() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        Table::read_variable(include_str!("../../data/intl_format/number_currencies.tsv"))
    })
}

fn currency_formats() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        Table::read_variable(include_str!(
            "../../data/intl_format/number_currency_formats.tsv"
        ))
    })
}

fn digits() -> &'static HashMap<&'static str, u8> {
    static TABLE: OnceLock<HashMap<&'static str, u8>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../../data/intl_format/currency_digits.tsv")
            .lines()
            .filter_map(|line| {
                let (code, digits) = line.split_once('\t')?;
                Some((code, digits.parse().ok()?))
            })
            .collect()
    })
}

/// The approximately signs that are not `~`, by locale.
fn approximately() -> &'static HashMap<&'static str, &'static str> {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE.get_or_init(|| {
        include_str!("../../data/intl_format/number_approximately.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect()
    })
}

/// What the locale keyword `numbers` changes: per change its new values,
/// and per locale the change of each numbering system.
struct Numbering {
    /// The numbering systems and their ten digits.
    systems: HashMap<&'static str, &'static str>,
    /// Per change, the index of a value (the patterns, the symbols, the
    /// approximately sign) and the value.
    changes: Vec<Vec<(usize, &'static str)>>,
    /// The change most systems make, then `system=change` for the others.
    locales: Table,
}

fn numbering() -> &'static Numbering {
    static TABLE: OnceLock<Numbering> = OnceLock::new();
    TABLE.get_or_init(|| {
        let text = include_str!("../../data/intl_format/numbering_locales.tsv");
        Numbering {
            systems: include_str!("../../data/intl_format/numbering_systems.tsv")
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .collect(),
            changes: text
                .lines()
                .filter_map(|line| line.strip_prefix('\t'))
                .map(|line| {
                    line.split('\t')
                        .filter_map(|change| {
                            let (index, value) = change.split_once('=')?;
                            Some((index.parse().ok()?, value))
                        })
                        .collect()
                })
                .collect(),
            locales: Table::read_variable(text),
        }
    })
}

/// The ten digits of a numbering system (`None` for a rule set, as
/// `roman`).
pub fn digits_of(system: &str) -> Option<&'static str> {
    numbering().systems.get(system).copied()
}

/// A locale's number data.
#[derive(Debug, Clone)]
pub struct Locale {
    /// The patterns of the `DECIMAL`, `PERCENT`, `CURRENCY` and
    /// `SCIENTIFIC` styles.
    pub patterns: [&'static str; 4],
    /// The symbols, in the order of `NumberFormatter`'s `*_SYMBOL`
    /// constants.
    pub symbols: [&'static str; SYMBOLS],
    /// The currency of its region (`XXX` without one).
    pub currency: &'static str,
    /// The approximately sign: what `~` in a prefix or suffix writes.
    pub approximately: &'static str,
    /// The ten digits of the numbering system the locale keyword
    /// `numbers` names.
    pub digits: Option<&'static str>,
    currencies: Vec<&'static str>,
    formats: Vec<&'static str>,
}

impl Locale {
    /// The data of one of the locales ICU ships.
    pub fn of(id: &str) -> Option<Self> {
        let values = formats().values(id)?;
        let currencies = currencies().values(id)?;
        let formats = currency_formats().values(id)?;
        let mut values = values.into_iter();
        let patterns = [(); 4].map(|()| values.next().unwrap_or_default());
        let symbols = [(); SYMBOLS].map(|()| values.next().unwrap_or_default());
        Some(Self {
            patterns,
            symbols,
            currency: values.next()?,
            approximately: approximately().get(id).copied().unwrap_or("~"),
            digits: None,
            currencies,
            formats,
        })
    }

    /// The data with a numbering system (`@numbers=<system>`), or `None`
    /// for a name that is not one with ten digits.
    pub fn with_numbering(mut self, id: &str, system: &str) -> Option<Self> {
        let numbering = numbering();
        let digits = *numbering.systems.get(system)?;
        let row = numbering.locales.values(id)?;
        let (most, others) = row.split_first()?;
        let change = others
            .iter()
            .find_map(|other| other.strip_prefix(system)?.strip_prefix('='))
            .unwrap_or(most);
        for &(index, value) in numbering.changes.get(change.parse::<usize>().ok()?)? {
            if let Some(pattern) = self.patterns.get_mut(index) {
                *pattern = value;
            } else if let Some(symbol) = self.symbols.get_mut(index - 4) {
                *symbol = value;
            } else {
                self.approximately = value;
            }
        }
        let zero_end = digits.chars().next()?.len_utf8();
        self.symbols[ZERO_DIGIT] = &digits[..zero_end];
        self.digits = Some(digits);
        Some(self)
    }

    /// The symbol of a currency (an ISO 4217 code, uppercase) in the
    /// locale: its own, or the code.
    pub fn currency_symbol<'a>(&self, code: &'a str) -> &'a str
    where
        'static: 'a,
    {
        self.currencies
            .iter()
            .find_map(|entry| {
                entry
                    .split_once('=')
                    .and_then(|(c, symbol)| (c == code).then_some(symbol))
            })
            .unwrap_or(code)
    }
}

impl Locale {
    /// The decimal and grouping separators of a currency with its own in
    /// the locale (ICU's `Currencies/<code>` format: the escudo's `$`).
    pub fn currency_separators(&self, code: &str) -> Option<(&'static str, &'static str)> {
        self.formats.iter().find_map(|entry| {
            let mut parts = entry.split('=');
            (parts.next()? == code).then_some(())?;
            Some((parts.next()?, parts.next()?))
        })
    }
}

/// The fraction digits ICU formats a currency with.
pub fn currency_digits(code: &str) -> u8 {
    digits().get(code).copied().unwrap_or(2)
}
