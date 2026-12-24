//! `idn_to_ascii()` and `idn_to_utf8()` against PHP 8.4.27 on ICU 72.1
//! (`oracle/recorders/intl_idn.php`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use php2rs_compatibility_tools::intl::idn::{
    IDNA_DEFAULT, IDNA_ERROR_HYPHEN_3_4, IDNA_NONTRANSITIONAL_TO_UNICODE, INTL_IDNA_VARIANT_UTS46,
    IdnConversion, idn_to_ascii, idn_to_utf8,
};
use php2rs_compatibility_tools::value::{Key, Thrown, Value as PhpValue};
use serde_json::{Value, json};

static DATA: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("data/idn.json")).expect("idn.json"));

/// What ICU 72.1 makes of each code point that it allows.
static CODE_POINTS: LazyLock<BTreeMap<char, String>> = LazyLock::new(|| {
    let character = |value: &Value| {
        let code = value.as_u64().expect("a code point");
        char::from_u32(u32::try_from(code).expect("a code point")).expect("a character")
    };
    let recorded = &DATA["code_points"];
    let mut all = BTreeMap::new();
    for (kind, is_valid) in [("valid", true), ("ignored", false)] {
        for range in recorded[kind].as_array().expect("ranges") {
            all.extend((character(&range[0])..=character(&range[1])).map(|c| {
                let result = if is_valid {
                    c.to_string()
                } else {
                    String::new()
                };
                (c, result)
            }));
        }
    }
    for mapped in recorded["mapped"].as_array().expect("mapped") {
        let result = mapped[1].as_str().expect("a mapping").to_owned();
        all.insert(character(&mapped[0]), result);
    }
    all
});

/// What this port makes of each code point that it allows.
static PORTED: LazyLock<BTreeMap<char, String>> = LazyLock::new(|| {
    ('\0'..=char::MAX)
        .filter_map(|c| {
            let conversion = call(
                "idn_to_utf8",
                format!("中{c}中").as_bytes(),
                IDNA_NONTRANSITIONAL_TO_UNICODE,
            );
            let info = conversion.info()?;
            let result = info.result.strip_prefix('中')?.strip_suffix('中')?;
            (info.errors & !IDNA_ERROR_HYPHEN_3_4 == 0).then(|| (c, result.to_owned()))
        })
        .collect()
});

fn function(name: &str) -> fn(&[u8], i64, i64) -> Result<IdnConversion, Thrown> {
    match name {
        "idn_to_ascii" => idn_to_ascii,
        "idn_to_utf8" => idn_to_utf8,
        name => panic!("{name}"),
    }
}

fn call(name: &str, domain: &[u8], options: i64) -> IdnConversion {
    function(name)(domain, options, INTL_IDNA_VARIANT_UTS46).expect("no ValueError")
}

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).expect("hex"))
        .collect()
}

#[test]
fn recorded_on_icu_72() {
    assert_eq!(DATA["icu"], "72.1");
}

/// Every code point. The only difference is Unicode's version: characters
/// that Unicode 15 does not allow and Unicode 17 does.
#[test]
fn code_points() {
    let newer = PORTED
        .keys()
        .filter(|c| !CODE_POINTS.contains_key(c))
        .count();
    assert_eq!(newer, 10_681);
    let different: Vec<_> = CODE_POINTS
        .iter()
        .filter(|(c, result)| PORTED.get(c) != Some(result))
        .collect();
    assert!(different.is_empty(), "{different:?}");
}

#[test]
fn conversions() {
    let newer: BTreeSet<char> = PORTED
        .keys()
        .filter(|c| !CODE_POINTS.contains_key(c))
        .copied()
        .collect();
    let mut failures = Vec::new();
    let mut compared = 0;
    let mut set_apart = 0;
    for case in DATA["cases"].as_array().expect("cases") {
        let name = case[0].as_str().expect("a function");
        let domain = case[1].as_str().map_or_else(
            || bytes(case[1]["hex"].as_str().expect("hex")),
            |domain| domain.as_bytes().to_vec(),
        );
        if String::from_utf8_lossy(&domain).contains(|c| newer.contains(&c)) {
            set_apart += 1;
            continue;
        }
        compared += 1;
        let options = case[2].as_i64().expect("options");
        let conversion = call(name, &domain, options);
        let info = conversion.info().map_or_else(
            || json!([]),
            |info| json!([info.result, info.is_transitional_different, info.errors]),
        );
        let result = conversion
            .into_domain()
            .map_or(Value::Bool(false), Value::String);
        if result != case[3] || info != case[4] {
            failures.push(format!("{case}: {result} {info}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {compared} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
    eprintln!("{compared} compared, {set_apart} with characters of newer Unicode set apart");
    assert!(compared > 6_000 && set_apart < compared / 20);
}

#[test]
fn value_errors() {
    for name in ["idn_to_ascii", "idn_to_utf8"] {
        let thrown = &DATA["thrown"][name];
        for (case, domain, variant) in [("empty", "", INTL_IDNA_VARIANT_UTS46), ("variant", "a", 0)]
        {
            let error =
                function(name)(domain.as_bytes(), IDNA_DEFAULT, variant).expect_err("PHP throws");
            assert_eq!(
                thrown[case],
                format!("{}: {}", error.class, error.message),
                "{name} {case}"
            );
        }
    }
}

#[test]
fn info_is_an_array() {
    let array = call("idn_to_ascii", "faß..de".as_bytes(), IDNA_DEFAULT).info_array();
    let entries: Vec<(&Key, &PhpValue)> = array.iter().collect();
    assert_eq!(
        entries,
        [
            (&Key::from("result"), &PhpValue::from("fass..de")),
            (&Key::from("isTransitionalDifferent"), &PhpValue::from(true)),
            (&Key::from("errors"), &PhpValue::from(1_i64)),
        ]
    );
    let too_long = call("idn_to_ascii", "a".repeat(255).as_bytes(), IDNA_DEFAULT);
    assert!(too_long.info_array().is_empty());
    assert_eq!(too_long.into_domain(), None);
}
