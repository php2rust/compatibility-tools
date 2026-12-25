//! The option `ciphers`: OpenSSL's cipher lists over the suites of rustls.
//!
//! A list names suites of TLS 1.2; those of TLS 1.3 stay whatever it says. As
//! in OpenSSL, a name that it knows can stand for suites that are not there,
//! and one that it does not know is passed over, up to the next separator.

/// The suites of TLS 1.2 that rustls has, in the order of OpenSSL's `ALL`.
const SUITES: [&str; 6] = [
    "ECDHE-ECDSA-AES256-GCM-SHA384",
    "ECDHE-RSA-AES256-GCM-SHA384",
    "ECDHE-ECDSA-CHACHA20-POLY1305",
    "ECDHE-RSA-CHACHA20-POLY1305",
    "ECDHE-ECDSA-AES128-GCM-SHA256",
    "ECDHE-RSA-AES128-GCM-SHA256",
];

/// The words for all of them.
const EVERY: [&str; 8] = [
    "ALL", "HIGH", "TLSv1.2", "ECDHE", "kECDHE", "EECDH", "kEECDH", "ECDH",
];

/// OpenSSL's words for other suites. `SHA256` and `SHA384` are about the MAC,
/// which the suites here do not have.
const OTHERS: &str = "COMPLEMENTOFDEFAULT COMPLEMENTOFALL MEDIUM LOW EXP EXPORT \
    eNULL NULL aNULL kRSA RSA kDHE kEDH DH DHE EDH ADH AECDH aDSS DSS aDH aECDH kECDHr kECDHe \
    TLSv1 TLSv1.0 TLSv1.3 SSLv2 SSLv3 AESCCM AESCCM8 ARIA ARIA128 ARIA256 \
    CAMELLIA CAMELLIA128 CAMELLIA256 3DES DES RC2 RC4 IDEA SEED MD5 SHA SHA1 SHA256 SHA384 \
    GOST94 GOST89MAC aGOST kGOST PSK kPSK aPSK kECDHEPSK kDHEPSK kRSAPSK SRP kSRP aSRP AEAD";

/// OpenSSL's names of all suites before TLS 1.3, from its command `ciphers`.
const OPENSSL_SUITES: &str = include_str!("openssl_suites.txt");

const SEPARATORS: [char; 4] = [':', ' ', ';', ','];

/// Why a list chooses nothing.
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    /// OpenSSL takes no such list either, and PHP has no warning of its own.
    Rejected,
    /// OpenSSL may take it.
    Unsupported(String),
}

/// The suites of TLS 1.2 that `list` chooses, in its order.
pub fn chosen(list: &str) -> Result<Vec<&'static str>, Refusal> {
    if ["SUITEB128", "SUITEB192"]
        .iter()
        .any(|name| list.starts_with(name))
    {
        return Err(Refusal::Unsupported("Suite B".to_owned()));
    }
    let (mut suites, mut rest) = match list.strip_prefix("DEFAULT") {
        Some(rest) => (Suites::new(SUITES.to_vec(), Vec::new()), rest),
        None => (Suites::new(Vec::new(), SUITES.to_vec()), list),
    };
    loop {
        rest = rest.trim_start_matches(SEPARATORS);
        let (operator, after) = match rest.split_at_checked(1) {
            None if rest.is_empty() => break,
            Some((operator @ ("!" | "-" | "+" | "@"), after)) => (operator, after),
            _ => ("", rest),
        };
        rest = if operator == "@" {
            let (command, after) = name(after)?;
            suites.command(command)?;
            after_element(after)
        } else {
            match fitting(after)? {
                (None, after) => after_element(after),
                (Some(fitting), after) => {
                    suites.apply(operator, &fitting);
                    after
                }
            }
        };
    }
    suites.active()
}

/// The suites while a list is read.
struct Suites {
    active: Vec<&'static str>,
    inactive: Vec<&'static str>,
    /// Whether the list has added anything, be it suites that are not here.
    has_added: bool,
}

impl Suites {
    const fn new(active: Vec<&'static str>, inactive: Vec<&'static str>) -> Self {
        let has_added = !active.is_empty();
        Self {
            active,
            inactive,
            has_added,
        }
    }

    /// `!` removes for good, `-` until they are added again, `+` moves to the
    /// end, and no operator adds.
    fn apply(&mut self, operator: &str, fitting: &[&str]) {
        let fits = |suite: &&str| fitting.contains(suite);
        let from = if operator.is_empty() {
            &mut self.inactive
        } else {
            &mut self.active
        };
        let (mut taken, kept): (Vec<_>, Vec<_>) = from.drain(..).partition(fits);
        *from = kept;
        match operator {
            "!" => self.inactive.retain(|suite| !fits(suite)),
            "-" => {
                taken.append(&mut self.inactive);
                self.inactive = taken;
            }
            _ => self.active.append(&mut taken),
        }
        self.has_added |= operator.is_empty();
    }

    fn command(&mut self, command: &str) -> Result<(), Refusal> {
        match command {
            // Those with 256 bits first
            "STRENGTH" => self.active.sort_by_key(|suite| suite.contains("AES128")),
            // Every connection here has what level 2 asks for
            "SECLEVEL=0" | "SECLEVEL=1" | "SECLEVEL=2" => {}
            "SECLEVEL=3" | "SECLEVEL=4" | "SECLEVEL=5" => {
                return Err(Refusal::Unsupported(format!("@{command}")));
            }
            _ => return Err(Refusal::Rejected),
        }
        Ok(())
    }

    fn active(self) -> Result<Vec<&'static str>, Refusal> {
        if !self.active.is_empty() {
            return Ok(self.active);
        }
        if self.has_added {
            let what = "no cipher suite that rustls has";
            return Err(Refusal::Unsupported(what.to_owned()));
        }
        Err(Refusal::Rejected)
    }
}

/// The name at the start of `text`, and what comes after it.
fn name(text: &str) -> Result<(&str, &str), Refusal> {
    let is_in_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '=');
    let end = text.find(|c: char| !is_in_name(c)).unwrap_or(text.len());
    match text.split_at(end) {
        ("", _) => Err(Refusal::Rejected),
        found => Ok(found),
    }
}

/// From the next separator on.
fn after_element(text: &str) -> &str {
    text.trim_start_matches(|c: char| !SEPARATORS.contains(&c))
}

/// The suites that all names joined by `+` at the start of `text` fit, and
/// what comes after the names; `None` after a name that is not known.
fn fitting(text: &str) -> Result<(Option<Vec<&'static str>>, &str), Refusal> {
    let mut fitting = SUITES.to_vec();
    let (mut word, mut after) = name(text)?;
    let mut is_joined = false;
    loop {
        if !is_known(word) {
            return Ok((None, after));
        }
        fitting.retain(|suite| is_in(suite, word));
        let Some(next) = after.strip_prefix('+') else {
            break;
        };
        (word, after) = name(next)?;
        is_joined = true;
    }
    // Names that exclude each other are passed over like an unknown one, but
    // not others without a suite
    let is_at_end = after.is_empty() || after.starts_with(SEPARATORS);
    if is_joined && fitting.is_empty() && !is_at_end {
        return Err(Refusal::Unsupported(format!("'{text}'")));
    }
    Ok((Some(fitting), after))
}

fn is_known(word: &str) -> bool {
    SUITES.iter().any(|suite| is_in(suite, word))
        || OTHERS.split_whitespace().any(|other| other == word)
        || OPENSSL_SUITES.lines().any(|name| name == word)
}

fn is_in(suite: &str, word: &str) -> bool {
    match word {
        "aRSA" => suite.contains("-RSA-"),
        "aECDSA" | "ECDSA" => suite.contains("-ECDSA-"),
        "AES" | "AESGCM" | "FIPS" => suite.contains("AES"),
        "AES128" | "AES256" | "CHACHA20" => suite.contains(word),
        _ => EVERY.contains(&word) || suite == word,
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    reason = "test helpers; a panic is a test failure"
)]
mod tests {
    use serde_json::Value as Json;

    use super::{OPENSSL_SUITES, Refusal, chosen};

    /// Lists that PHP takes and this crate does not.
    const UNSUPPORTED: [&str; 11] = [
        "SUITEB128",
        "SUITEB128ONLY",
        "SUITEB192",
        "ALL:@SECLEVEL=3",
        "ALL:@SECLEVEL=4",
        "ALL:@SECLEVEL=5",
        "SUITEB128:AES128",
        "SUITEB128X:AES128",
        "ALL:!aNULL+AES128!AES128",
        "ALL:!DH+ECDHE!AES128",
        "SUITEB192ONLY",
    ];

    /// The suites are those of PHP's `ClientHello`, in its order.
    #[test]
    fn recorded_lists() {
        let recorded: Json =
            serde_json::from_str(include_str!("../../tests/http_stream/data/ciphers.json"))
                .unwrap();
        let names: Vec<&str> = OPENSSL_SUITES.lines().collect();
        assert_eq!(recorded["names"], Json::from(names));

        let mut unsupported = Vec::new();
        for case in recorded["cases"].as_array().unwrap() {
            // Without the option
            let Some(list) = case["ciphers"].as_str() else {
                continue;
            };
            match chosen(list) {
                Ok(suites) => assert_eq!(Json::from(suites), case["suites"], "{list}"),
                Err(Refusal::Rejected) => {
                    let is_silent = case["suites"].is_null() && case["errors"].is_null();
                    assert!(is_silent, "{list}");
                }
                // None of the suites of rustls, or one of those above
                Err(Refusal::Unsupported(_)) => {
                    let suites = case["suites"].as_array();
                    if suites.is_some_and(|suites| !suites.is_empty()) {
                        unsupported.push(list);
                    }
                }
            }
        }
        assert_eq!(unsupported, UNSUPPORTED);
    }
}
