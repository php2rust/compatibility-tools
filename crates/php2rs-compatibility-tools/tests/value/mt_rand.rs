//! `mt_srand()`, `mt_rand()`, `mt_rand($min, $max)` and `shuffle()`
//! against PHP 8.4's answers recorded by
//! `oracle/recorders/php_value_mt_rand.php` (`scripts/record.sh
//! value-mt-rand`): 11 seeds, 20 draws each, 15 ranges and 12 lists.
//!
//! Upstream: none

use php2rs_compatibility_tools::value::random::{mt_rand, mt_rand_range, mt_srand, shuffle};
use php2rs_compatibility_tools::value::vectors::Error;
use serde_json::{Value, json};

#[test]
fn recorded_mt_rand() -> Result<(), Error> {
    let data: Value = serde_json::from_str(include_str!("data/mt_rand.json"))?;
    let rows = data.as_array().ok_or("rows")?;
    assert_eq!(11, rows.len());
    let mut wrong = Vec::new();
    for row in rows {
        let seed = row["seed"].as_i64().ok_or("seed")?;
        mt_srand(seed);
        let draws: Vec<i64> = (0..20).map(|_| mt_rand()).collect();
        if json!(draws) != row["mt_rand"] {
            wrong.push(format!("seed {seed}: mt_rand() {draws:?}"));
        }
        for range in row["ranges"].as_array().ok_or("ranges")? {
            let min = range["min"].as_i64().ok_or("min")?;
            let max = range["max"].as_i64().ok_or("max")?;
            mt_srand(seed);
            let got = match (0..20)
                .map(|_| mt_rand_range(min, max))
                .collect::<Result<Vec<_>, _>>()
            {
                Ok(draws) => json!(draws),
                Err(message) => json!({"throws": ["ValueError", message]}),
            };
            if got != range["draws"] {
                wrong.push(format!("seed {seed}: mt_rand({min}, {max}) {got}"));
            }
        }
        for list in row["shuffle"].as_array().ok_or("shuffle")? {
            let n = list.as_array().ok_or("list")?.len();
            mt_srand(seed);
            let mut values: Vec<usize> = (0..n).collect();
            shuffle(&mut values);
            if json!(values) != *list {
                wrong.push(format!("seed {seed}: shuffle of {n} {values:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    Ok(())
}
