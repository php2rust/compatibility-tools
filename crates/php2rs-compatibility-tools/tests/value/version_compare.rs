//! `version_compare()` against PHP 8.4's answers recorded by
//! `oracle/recorders/php_value_version_compare.php` (`scripts/record.sh
//! value-version-compare`): every pair of 40 versions, with and without
//! each operator.
//!
//! Upstream: none

use php2rs_compatibility_tools::value::vectors::Error;
use php2rs_compatibility_tools::value::version::{version_compare, version_compare_op};

#[test]
fn recorded_version_compare() -> Result<(), Error> {
    let data: serde_json::Value = serde_json::from_str(include_str!("data/version_compare.json"))?;
    let rows = data.as_array().ok_or("rows")?;
    assert_eq!(1600, rows.len());
    let mut wrong = Vec::new();
    for row in rows {
        let a = row["a"].as_str().ok_or("a")?;
        let b = row["b"].as_str().ok_or("b")?;
        let expected = row["compare"].as_i64().ok_or("compare")?;
        if i64::from(version_compare(a.as_bytes(), b.as_bytes())) != expected {
            wrong.push(format!("{a:?} {b:?}: {expected}"));
        }
        for (operator, expected) in row["operators"].as_object().ok_or("operators")? {
            if version_compare_op(a.as_bytes(), b.as_bytes(), operator) != expected.as_bool() {
                wrong.push(format!("{a:?} {operator} {b:?}: {expected}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    Ok(())
}
