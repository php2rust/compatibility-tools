//! The option `ciphers`: OpenSSL's cipher lists over the suites of rustls.
//!
//! A list names suites of TLS 1.2; those of TLS 1.3 stay whatever it says. A
//! word that OpenSSL knows and that fits no suite of rustls changes nothing,
//! as in OpenSSL a word without a suite. Any other word is refused, though
//! OpenSSL passes over it: it may stand for what was to be left out.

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
/// which the suites here do not have; `DEFAULT` counts at the start only.
const OTHERS: &str = "DEFAULT COMPLEMENTOFDEFAULT COMPLEMENTOFALL MEDIUM LOW EXP EXPORT \
    eNULL NULL aNULL kRSA RSA kDHE kEDH DH DHE EDH ADH AECDH aDSS DSS aDH aECDH kECDHr kECDHe \
    TLSv1 TLSv1.0 TLSv1.3 SSLv2 SSLv3 AESCCM AESCCM8 ARIA ARIA128 ARIA256 \
    CAMELLIA CAMELLIA128 CAMELLIA256 3DES DES RC2 RC4 IDEA SEED MD5 SHA SHA1 SHA256 SHA384 \
    GOST94 GOST89MAC aGOST kGOST PSK kPSK aPSK kECDHEPSK kDHEPSK kRSAPSK SRP kSRP aSRP AEAD";

/// OpenSSL's names of all suites before TLS 1.3, from its command `ciphers`.
const OPENSSL_SUITES: &str = include_str!("openssl_suites.txt");

/// The suites of TLS 1.2 that `list` chooses, in its order; the error says
/// what is refused.
pub fn chosen(list: &str) -> Result<Vec<&'static str>, String> {
    let (mut active, mut inactive, list) = match list.strip_prefix("DEFAULT") {
        Some(rest) => (SUITES.to_vec(), Vec::new(), rest),
        None => (Vec::new(), SUITES.to_vec(), list),
    };
    let elements = list.split([':', ' ', ';', ',']);
    for element in elements.filter(|element| !element.is_empty()) {
        let (words, command) = match element.split_once('@') {
            Some((words, command)) => (words, Some(command)),
            None => (element, None),
        };
        if !words.is_empty() {
            let (operator, words) = match words.split_at_checked(1) {
                Some((operator @ ("!" | "-" | "+"), words)) => (operator, words),
                _ => ("", words),
            };
            let fitting = fitting(words)?;
            let fits = |suite: &&str| fitting.contains(suite);
            match operator {
                "!" => {
                    active.retain(|suite| !fits(suite));
                    inactive.retain(|suite| !fits(suite));
                }
                "-" => {
                    let (mut removed, rest): (Vec<_>, _) = active.into_iter().partition(fits);
                    removed.append(&mut inactive);
                    (active, inactive) = (rest, removed);
                }
                "+" => {
                    let (last, mut first): (Vec<_>, Vec<_>) = active.into_iter().partition(fits);
                    first.extend(last);
                    active = first;
                }
                _ => {
                    let (added, rest): (Vec<_>, _) = inactive.into_iter().partition(fits);
                    active.extend(added);
                    inactive = rest;
                }
            }
        }
        match command {
            // Every connection here has what level 2 asks for
            None | Some("SECLEVEL=0" | "SECLEVEL=1" | "SECLEVEL=2") => {}
            // Those with 256 bits first
            Some("STRENGTH") => active.sort_by_key(|suite| suite.contains("AES128")),
            Some(command) => return Err(format!("'@{command}'")),
        }
    }
    if active.is_empty() {
        return Err("no cipher suite that rustls has".to_owned());
    }
    Ok(active)
}

/// The suites that all of `words`, joined by `+`, fit.
fn fitting(words: &str) -> Result<Vec<&'static str>, String> {
    let mut fitting = SUITES.to_vec();
    for word in words.split('+') {
        if !is_known(word) {
            return Err(format!("the unknown name '{word}'"));
        }
        fitting.retain(|suite| is_in(suite, word));
    }
    Ok(fitting)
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

    use super::{OPENSSL_SUITES, chosen};

    /// Lists that PHP takes and this crate does not: with a name that OpenSSL
    /// does not know, its Suite B, and levels above 2.
    const REFUSED: [&str; 21] = [
        "SUITEB128",
        "SUITEB128ONLY",
        "SUITEB192",
        "ALL:!SUITEB128",
        "ALL:!SUITEB128ONLY",
        "ALL:!SUITEB192",
        "ALL:!POLY1305",
        "ALL:!CHACHA20-POLY1305",
        "ALL:!GCM",
        "ALL:!AESGCM128",
        "ALL:!STRENGTH",
        "NONSENSE:AES128",
        "ALL:!NONSENSE",
        "ALL:-NONSENSE",
        "ALL:+NONSENSE",
        "ALL:TLS_AES_128_GCM_SHA256",
        "DEFAULTX",
        "ALL:@SECLEVEL=3",
        "ALL:@SECLEVEL=4",
        "ALL:@SECLEVEL=5",
        "ALL:!AES128+NONSENSE",
    ];

    /// The suites are those of PHP's `ClientHello`, in its order. Lists that
    /// leave none of rustls's suites are refused.
    #[test]
    fn recorded_lists() {
        let recorded: Json =
            serde_json::from_str(include_str!("../tests/data/ciphers.json")).unwrap();
        let names: Vec<&str> = OPENSSL_SUITES.lines().collect();
        assert_eq!(recorded["names"], Json::from(names));

        let mut refused = Vec::new();
        for case in recorded["cases"].as_array().unwrap() {
            // Without the option
            let Some(list) = case["ciphers"].as_str() else {
                continue;
            };
            let suites = case["suites"].as_array().filter(|s| !s.is_empty());
            match (chosen(list), suites) {
                (Ok(chosen), suites) => {
                    assert_eq!(
                        Some(&Json::from(chosen)),
                        suites.map(|_| &case["suites"]),
                        "{list}"
                    );
                }
                (Err(_), Some(_)) => refused.push(list),
                (Err(_), None) => {}
            }
        }
        assert_eq!(refused, REFUSED);
    }
}
