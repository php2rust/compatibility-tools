//! `round()` with each rounding mode against PHP 8.4.27
//! (`tests/value/data/round_modes.json`,
//! `oracle/recorders/php_value_round_modes.php`).
//!
//! Upstream: none
#![allow(clippy::unwrap_used, reason = "recorded test vectors")]

use php2rs_compatibility_tools::value::numeric::{RoundingMode, round_with_mode};
use serde_json::Value as Json;

/// The order of `RoundingMode::cases()`, as in the records.
const MODES: [RoundingMode; 8] = [
    RoundingMode::HalfAwayFromZero,
    RoundingMode::HalfTowardsZero,
    RoundingMode::HalfEven,
    RoundingMode::HalfOdd,
    RoundingMode::TowardsZero,
    RoundingMode::AwayFromZero,
    RoundingMode::NegativeInfinity,
    RoundingMode::PositiveInfinity,
];

fn float(hex: &Json) -> f64 {
    f64::from_bits(u64::from_str_radix(hex.as_str().unwrap(), 16).unwrap())
}

#[test]
fn rounds_with_each_mode() {
    let data: Json = serde_json::from_str(include_str!("data/round_modes.json")).unwrap();
    let names: Vec<_> = MODES.iter().map(|mode| format!("{mode:?}")).collect();
    assert_eq!(data["modes"], Json::from(names));
    let mut failures = Vec::new();
    for case in data["cases"].as_array().unwrap() {
        let num = float(&case[0]);
        let precision = case[1].as_i64().unwrap();
        for (index, mode) in MODES.into_iter().enumerate() {
            let expected = float(&case[index + 2]);
            let got = round_with_mode(num, precision, mode);
            let is_same =
                got.to_bits() == expected.to_bits() || (got.is_nan() && expected.is_nan());
            if !is_same {
                failures.push(format!(
                    "round({num:?}, {precision}, {mode:?}): {got:?}, PHP {expected:?}"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(20)].join("\n")
    );
}
