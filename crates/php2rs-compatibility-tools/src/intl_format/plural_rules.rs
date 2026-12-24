//! ICU's plural rules (`PluralRules::forLocale()`), on ICU4X's.
//!
//! ICU cuts the locale's name from the right until it has rules. ICU4X
//! instead goes to the parent locale (`sr-Latn` to the root, `pt-AO` to
//! `pt-PT`), and has no rules for the languages CLDR covers little: it
//! gives `other` for them without an error. This module chooses the name
//! ICU4X needs, and has the CLDR 48 rules of those languages.

#![expect(
    clippy::float_cmp,
    reason = "CLDR's rules compare the exact value of a number"
)]

use fixed_decimal::UnsignedDecimal;
use icu_locale_core::Locale;
use icu_plurals::PluralCategory::{self, Few, Many, One, Other, Two, Zero};
use icu_plurals::PluralRules as Icu4xRules;

/// The operands of a number in the rules of UTS 35.
#[derive(Debug, Clone, Copy)]
struct Operands {
    /// The absolute value.
    n: f64,
    /// The integer digits.
    i: f64,
    /// The number of fraction digits shown, with trailing zeros.
    v: usize,
}

impl Operands {
    fn new(number: &UnsignedDecimal) -> Option<Self> {
        let text = number.to_string();
        let (integer, fraction) = text.split_once('.').unwrap_or((&text, ""));
        Some(Self {
            n: text.parse().ok()?,
            i: integer.parse().ok()?,
            v: fraction.len(),
        })
    }
}

type Rule = fn(Operands) -> PluralCategory;

/// The rules of one locale, cardinal or ordinal.
#[derive(Debug)]
pub struct PluralRules(Source);

#[derive(Debug)]
enum Source {
    Icu4x(Icu4xRules),
    Own(Rule),
}

impl PluralRules {
    /// The rules of an ICU locale name.
    pub fn new(locale: &str, ordinal: bool) -> Result<Self, String> {
        let name = locale.split('@').next().unwrap_or_default();
        let mut subtags = name.split(['_', '-']);
        let language = subtags.next().unwrap_or_default();
        let own = if ordinal {
            own_ordinal(language)
        } else {
            own_cardinal(language)
        };
        if let Some(rule) = own {
            return Ok(Self(Source::Own(rule)));
        }
        // CLDR has rules for one name with a region, and for none with a
        // script.
        let id = match (language, subtags.next()) {
            ("pt", Some(region)) if region.eq_ignore_ascii_case("PT") => "pt-PT",
            // The old names, and a language with the rules of another.
            ("iw", _) => "he",
            ("mo", _) => "ro",
            ("prg", _) => "lv",
            ("sh", _) => "sr",
            ("tl", _) => "fil",
            _ => language,
        };
        let locale = Locale::try_from_str(id).map_err(|e| format!("the locale {id}: {e}"))?;
        let rules = if ordinal {
            Icu4xRules::try_new_ordinal(locale.into())
        } else {
            Icu4xRules::try_new_cardinal(locale.into())
        };
        rules
            .map(|rules| Self(Source::Icu4x(rules)))
            .map_err(|e| format!("the plural rules of {id}: {e}"))
    }

    /// The category of a number as it is shown.
    pub fn category_for(&self, number: &UnsignedDecimal) -> PluralCategory {
        match &self.0 {
            Source::Icu4x(rules) => rules.category_for(number),
            Source::Own(rule) => Operands::new(number).map_or(Other, rule),
        }
    }
}

/// The cardinal rules of the languages ICU4X has none for.
fn own_cardinal(language: &str) -> Option<Rule> {
    Some(match language {
        "asa" | "bem" | "bez" | "ce" | "cgg" | "ckb" | "fur" | "gsw" | "haw" | "jgo" | "jmc"
        | "kkj" | "kl" | "ksb" | "lg" | "mas" | "mgo" | "nd" | "nnh" | "nyn" | "os" | "rof"
        | "rwk" | "saq" | "seh" | "sn" | "teo" | "vun" | "wae" | "xog" => |x| match x.n {
            1.0 => One,
            _ => Other,
        },
        "naq" | "se" | "smn" => |x| match x.n {
            1.0 => One,
            2.0 => Two,
            _ => Other,
        },
        "ji" | "yi" => |x| if x.i == 1.0 && x.v == 0 { One } else { Other },
        "ff" | "kab" => |x| if x.i <= 1.0 { One } else { Other },
        "ln" | "mg" => |x| if x.n == 0.0 || x.n == 1.0 { One } else { Other },
        "tzm" => tamazight,
        "ksh" => |x| match x.n {
            0.0 => Zero,
            1.0 => One,
            _ => Other,
        },
        "lag" => |x| match x {
            Operands { n: 0.0, .. } => Zero,
            _ if x.i <= 1.0 => One,
            _ => Other,
        },
        "shi" => |x| match x {
            Operands { n: 1.0, .. } => One,
            _ if x.i == 0.0 => One,
            _ if x.n.fract() == 0.0 && x.n <= 10.0 => Few,
            _ => Other,
        },
        "gv" => manx,
        "kw" => cornish,
        _ => return None,
    })
}

/// The ordinal rules of the languages ICU4X has none for.
fn own_ordinal(language: &str) -> Option<Rule> {
    (language == "kw").then_some(cornish_ordinal)
}

/// `n = 0..1 or n = 11..99`.
fn tamazight(x: Operands) -> PluralCategory {
    let listed = x.n <= 1.0 || (11.0..=99.0).contains(&x.n);
    if x.n.fract() == 0.0 && listed {
        One
    } else {
        Other
    }
}

fn manx(x: Operands) -> PluralCategory {
    if x.v != 0 {
        return Many;
    }
    match x.i % 10.0 {
        1.0 => One,
        2.0 => Two,
        _ if x.i % 20.0 == 0.0 => Few,
        _ => Other,
    }
}

/// Whether `n % 100` is `digit` or `digit` after 20, 40, 60 or 80.
fn ends_with(n: f64, digit: f64) -> bool {
    n % 20.0 == digit
}

fn cornish(x: Operands) -> PluralCategory {
    let n = x.n;
    if n == 0.0 {
        return Zero;
    }
    if n == 1.0 {
        return One;
    }
    let thousands = n % 100_000.0;
    let two = ends_with(n, 2.0)
        || n % 1000.0 == 0.0
            && ((1_000.0..=20_000.0).contains(&thousands)
                || [40_000.0, 60_000.0, 80_000.0].contains(&thousands))
        || n % 1_000_000.0 == 100_000.0;
    if two {
        Two
    } else if ends_with(n, 3.0) {
        Few
    } else if ends_with(n, 1.0) {
        Many
    } else {
        Other
    }
}

fn cornish_ordinal(x: Operands) -> PluralCategory {
    if x.n % 100.0 == 5.0 {
        Many
    } else if [1.0, 2.0, 3.0, 4.0].contains(&(x.n % 20.0)) {
        One
    } else {
        Other
    }
}
