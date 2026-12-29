//! ICU 78.3's date and time style patterns per locale
//! (`data/date_patterns.tsv`, written by `scripts/intl_format_date_patterns.py`
//! from the recorded answers), and how ICU finds the locale a locale string
//! names.
//!
//! Upstream: none (PHP's ext/intl)

use std::collections::HashMap;
use std::sync::OnceLock;

use icu_locale::{LocaleCanonicalizer, LocaleExpander};
use icu_locale_core::LanguageIdentifier;

use crate::intl;
use crate::intl_format::{Error, number_data};

/// The number of patterns per locale: date type x time type, each NONE,
/// FULL, LONG, MEDIUM, SHORT.
pub const STYLES: usize = 25;

/// The number of GMT pieces per locale: zoneStrings gmtFormat and
/// hourFormat, and `z` for Europe/London in winter (the GMT metazone's
/// short name, or the GMT format where the locale has none).
pub const GMT: usize = 3;

/// The number of values per locale for the relative date types: how the
/// date and the time are joined for each date style, and the words for the
/// days -3 to 3 (empty: none).
const RELATIVE: usize = STYLE_COUNT + 7;

/// FULL, LONG, MEDIUM and SHORT.
const STYLE_COUNT: usize = 4;

/// The number of names per locale ICU4X has none for: the flexible day
/// periods (`B`, `BBBB`, `BBBBB`: each hour's at half past, then noon's)
/// and the quarters (`QQQ`, `QQQQ`, `QQQQQ`, `qqq`, `qqqq`, `qqqqq`: Q1 to
/// Q4).
pub const NAMES: usize = 3 * 25 + 6 * 4;

/// Every locale ICU ships, with its own values or `None` (its truncation
/// parent's).
pub struct Table {
    rows: HashMap<&'static str, Option<Vec<&'static str>>>,
}

impl Table {
    pub fn read(text: &'static str, width: usize) -> Self {
        let mut rows = HashMap::new();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let Some(locale) = fields.next() else {
                continue;
            };
            let values: Vec<&'static str> = fields.collect();
            rows.insert(locale, (values.len() == width).then_some(values));
        }
        Self { rows }
    }

    /// A table whose lines have any number of values: the locale alone
    /// is its truncation parent's, the locale and a tab its own (none).
    pub fn read_variable(text: &'static str) -> Self {
        let mut rows = HashMap::new();
        for line in text.lines() {
            let mut fields = line.split('\t');
            let Some(locale) = fields.next() else {
                continue;
            };
            let own = line
                .contains('\t')
                .then(|| fields.filter(|f| !f.is_empty()).collect());
            rows.insert(locale, own);
        }
        Self { rows }
    }

    /// A locale's values: its own, or its truncation parent's.
    pub fn values(&self, id: &str) -> Option<Vec<&'static str>> {
        let mut key = id;
        loop {
            if let Some(Some(values)) = self.rows.get(key) {
                return Some(values.clone());
            }
            key = &key[..key.rfind('_')?];
        }
    }
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        Table::read(
            include_str!("../../data/intl_format/date_patterns.tsv"),
            STYLES,
        )
    })
}

fn names_table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| Table::read(include_str!("../../data/intl_format/date_names.tsv"), NAMES))
}

fn gmt_table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| Table::read(include_str!("../../data/intl_format/date_gmt.tsv"), GMT))
}

fn relative_table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        Table::read(
            include_str!("../../data/intl_format/date_relative.tsv"),
            RELATIVE,
        )
    })
}

/// What the `RELATIVE_*` date types write in a locale.
#[derive(Debug, Clone)]
pub struct Relative {
    /// The date's pattern (`{1}`) and the time's (`{0}`) joined.
    join: String,
    /// The words for the days -3 to 3 (`""`: none).
    words: Vec<&'static str>,
}

impl Relative {
    /// For a locale ICU ships and a date style (0: FULL), with the time's
    /// pattern (`None`: only the date).
    pub fn new(id: &str, style: usize, time: Option<&str>) -> Option<Self> {
        let values = relative_table().values(id)?;
        let (joins, words) = values.split_at_checked(STYLE_COUNT)?;
        Some(Self {
            join: time.map_or_else(
                || "{1}".to_owned(),
                |time| {
                    joins
                        .get(style)
                        .map_or("", |join| join)
                        .replace("{0}", time)
                },
            ),
            words: words.to_vec(),
        })
    }

    /// The pattern with a date pattern.
    pub fn pattern(&self, date: &str) -> String {
        self.join.replace("{1}", date)
    }

    /// Whether a time follows or precedes the date.
    pub fn has_time(&self) -> bool {
        self.join != "{1}"
    }

    /// The days that have a word, counted from today, with the word.
    pub fn words(&self) -> impl Iterator<Item = (i64, &'static str)> {
        (-3..)
            .zip(self.words.iter().copied())
            .filter(|(_, word)| !word.is_empty())
    }

    /// The pattern for a day, counted from today, that has a word.
    pub fn word_pattern(&self, day: i64) -> Option<String> {
        let word = self.words.get(usize::try_from(day + 3).ok()?)?;
        (!word.is_empty()).then(|| self.pattern(&format!("'{}'", word.replace('\'', "''"))))
    }
}

/// The locale ICU formats with, found from a locale string.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// The ICU locale (one of the locales ICU ships).
    pub(crate) id: &'static str,
    /// Its 25 style patterns.
    pub(crate) patterns: Vec<&'static str>,
    /// Its zoneStrings gmtFormat and hourFormat, and its `z` for
    /// Europe/London in winter.
    pub(crate) gmt: Vec<&'static str>,
    /// Its names ICU4X has none for ([`NAMES`]).
    pub(crate) names: Vec<&'static str>,
    /// The `@numbers=` keyword, if any.
    pub(crate) numbers: Option<String>,
    /// Whether the locale string has `@calendar=gregorian`.
    pub(crate) gregorian_keyword: bool,
}

/// The locales (and the locales under them) whose names, day periods or
/// digits in ICU4X 2.3's compiled data are not ICU 78.3's: ICU4X has no
/// data for them, or less, and falls back to the root locale's (`PM`,
/// Latin digits, `New York (+0)` for a zone ICU writes as `GMT-05:00`).
/// Found by `tests/date.rs` (every style of every locale); refused.
const ICU4X_GAPS: &[&str] = &[
    "agq",
    "asa",
    "az_Cyrl",
    "bas",
    "bem",
    "bez",
    "bgc",
    "bho",
    "bm",
    "bo",
    "bua",
    "ccp",
    "ce",
    "cgg",
    "ckb",
    "csw",
    "dav",
    "dje",
    "dua",
    "dyo",
    "dz",
    "ebu",
    "ewo",
    "ff",
    "fur",
    "gaa",
    "gsw",
    "guz",
    "gv",
    "haw",
    "ie",
    "ii",
    "jgo",
    "jmc",
    "kab",
    "kam",
    "kde",
    "khq",
    "ki",
    "kkj",
    "kl",
    "kln",
    "kok_Latn",
    "ksb",
    "ksf",
    "ksh",
    "kw",
    "lag",
    "lg",
    "lij",
    "lkt",
    "lmo",
    "ln",
    "lrc",
    "lu",
    "luo",
    "luy",
    "mas",
    "mer",
    "mfe",
    "mg",
    "mgh",
    "mgo",
    "mt",
    "mua",
    "mzn",
    "naq",
    "nd",
    "nds",
    "nmg",
    "nnh",
    "nso",
    "nus",
    "nyn",
    "oc",
    "os",
    "pa_Arab",
    "pms",
    "prg",
    "raj",
    "rn",
    "rof",
    "rw",
    "rwk",
    "sah",
    "saq",
    "sbp",
    "se",
    "seh",
    "ses",
    "sg",
    "shi",
    "smn",
    "sn",
    "sr_Cyrl_ME",
    "st",
    "szl",
    "teo",
    "tn",
    "tok",
    "twq",
    "tyv",
    "tzm",
    "uz_Arab",
    "vai",
    "vmw",
    "vun",
    "wae",
    "xog",
    "yav",
    "yi",
    "za",
    "zgh",
];

/// The actual locale of a locale ICU ships, as `getLocale()` reports it
/// (`data/date_actual.tsv`: the ones that are not the locale itself).
pub fn actual(id: &'static str) -> &'static str {
    static TABLE: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    TABLE
        .get_or_init(|| {
            include_str!("../../data/intl_format/date_actual.tsv")
                .lines()
                .filter_map(|line| line.split_once('\t'))
                .collect()
        })
        .get(id)
        .copied()
        .unwrap_or(id)
}

fn available(key: &str) -> Option<&'static str> {
    table().rows.get_key_value(key).map(|(k, _)| *k)
}

/// An ICU locale and the keywords of the locale string that selected it.
pub type Located = (&'static str, Vec<(String, String)>);

/// The ICU locale a locale string selects, as ICU 78.3 finds it, with its
/// keywords (`@numbers=latn` is `("numbers", "latn")`, keys lowercased):
/// the locale itself if ICU ships it, else with its likely script (`zh_TW`
/// is `zh_Hant_TW`), else its truncations (`fr_XX` is `fr`). A string
/// whose language ICU has no data for is PHP's `ValueError`.
pub fn locate(locale: &str, invalid: impl Fn() -> Error) -> Result<Located, Error> {
    let (base, keywords) = match locale.split_once('@') {
        Some((base, keywords)) => (base, Some(keywords)),
        None => (locale, None),
    };
    let keywords = keywords
        .into_iter()
        .flat_map(|k| k.split(';'))
        .filter_map(|keyword| {
            let (key, value) = keyword.split_once('=').unwrap_or((keyword, ""));
            let key = key.trim();
            (!key.is_empty()).then(|| (key.to_ascii_lowercase(), value.trim().to_owned()))
        })
        .collect();
    let parts = intl::locale_parse(base).ok_or_else(&invalid)?;
    let get = |name: &str| {
        parts
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    if get("grandfathered").is_some() {
        return Err(Error::Unsupported(format!(
            "the grandfathered locale \"{locale}\""
        )));
    }
    let language = get("language").ok_or_else(&invalid)?;
    if language.eq_ignore_ascii_case("c") || language.eq_ignore_ascii_case("posix") {
        return Err(Error::Unsupported(format!("the POSIX locale \"{locale}\"")));
    }
    // ICU's aliases (iw is he, in is id): CLDR's, through ICU4X.
    let mut bcp47 = language.to_owned();
    for key in ["script", "region"] {
        if let Some(value) = get(key) {
            bcp47.push('-');
            bcp47.push_str(value);
        }
    }
    let (mut lang, mut script, mut region) = (
        language.to_owned(),
        get("script").map(str::to_owned),
        get("region").map(str::to_owned),
    );
    if let Ok(mut id) = LanguageIdentifier::try_from_str(&bcp47) {
        let mut full = icu_locale_core::Locale::from(id.clone());
        LocaleCanonicalizer::new_extended().canonicalize(&mut full);
        id = full.id;
        lang = id.language.to_string();
        script = id.script.map(|s| s.to_string());
        region = id.region.map(|r| r.to_string());
    }
    let mut key = lang.clone();
    for part in [script.as_deref(), region.as_deref()].into_iter().flatten() {
        key.push('_');
        key.push_str(part);
    }
    for n in 0.. {
        match get(&format!("variant{n}")) {
            Some(v) => {
                key.push('_');
                key.push_str(v);
            }
            None => break,
        }
    }
    let mut found = available(&key);
    if found.is_none()
        && script.is_none()
        && let Ok(mut id) = LanguageIdentifier::try_from_str(&format!(
            "{lang}{}",
            region.as_deref().map_or_default(|r| format!("-{r}"))
        ))
    {
        LocaleExpander::new_extended().maximize(&mut id);
        if let Some(s) = id.script {
            let mut with_script = format!("{lang}_{s}");
            if let Some(r) = region.as_deref() {
                with_script.push('_');
                with_script.push_str(r);
            }
            found = available(&with_script);
        }
    }
    if found.is_none() {
        let mut k = key.as_str();
        while let Some(i) = k.rfind('_') {
            k = &k[..i];
            if let Some(a) = available(k) {
                found = Some(a);
                break;
            }
        }
    }
    let id = found.ok_or_else(&invalid)?;
    Ok((id, keywords))
}

/// The ICU locale a locale string selects for `IntlDateFormatter`
/// ([`locate`]), with its date data: refused where the data is not ICU's.
pub fn resolve(locale: &str, invalid: impl Fn() -> Error) -> Result<Resolved, Error> {
    // ICU's iw (he) has other hour patterns than he's.
    if intl::locale_parse(locale.split('@').next().unwrap_or_default())
        .and_then(|parts| parts.into_iter().find(|(k, _)| k == "language"))
        .is_some_and(|(_, language)| language.eq_ignore_ascii_case("iw"))
    {
        return Err(Error::Unsupported(format!("the legacy code \"{locale}\"")));
    }
    let (id, keywords) = locate(locale, &invalid)?;
    let mut numbers = None;
    let mut gregorian_keyword = false;
    for (key, value) in keywords {
        if key == "numbers" {
            let system = value.to_ascii_lowercase();
            if number_data::digits_of(&system).is_none() {
                return Err(Error::Unsupported(format!(
                    "the numbering system \"{system}\" in dates"
                )));
            }
            numbers = Some(system);
        } else if key == "calendar" && value.eq_ignore_ascii_case("gregorian") {
            gregorian_keyword = true;
        } else {
            return Err(Error::Unsupported(format!(
                "the locale keyword \"{key}\" (ICU changes the patterns for it)"
            )));
        }
    }
    if ICU4X_GAPS.iter().any(|gap| {
        id.strip_prefix(gap)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
    }) {
        return Err(Error::Unsupported(format!(
            "the locale {id}: ICU4X 2.3's data for it is not ICU 78.3's"
        )));
    }
    let patterns = table().values(id).ok_or_else(&invalid)?;
    let gmt = gmt_table().values(id).ok_or_else(&invalid)?;
    let names = names_table().values(id).ok_or_else(&invalid)?;
    Ok(Resolved {
        id,
        patterns,
        gmt,
        names,
        numbers,
        gregorian_keyword,
    })
}
