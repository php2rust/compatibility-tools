//! `IntlDateFormatter::parse()` with the `RELATIVE_*` date types against
//! `data/date_relative_parse.json`
//! (`oracle/recorders/intl_format_date_relative_parse.php`).

use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

use php2rs_compatibility_tools::intl_format::{Error, IntlDateFormatter};
use serde_json::{Value as Json, json};

const DAY: i64 = 86_400;

fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| i64::try_from(now.as_secs()).unwrap_or(0))
}

#[test]
fn parse() {
    let data = env::var("DATE_RELATIVE_JSON").map_or_else(
        |_| include_str!("data/date_relative_parse.json").to_owned(),
        |path| fs::read_to_string(path).unwrap(),
    );
    let data: Json = serde_json::from_str(&data).unwrap();
    let (mut equal, mut refused, mut failures) = (0, 0, Vec::new());
    for case in data["cases"].as_array().unwrap() {
        let locale = case["locale"].as_str().unwrap();
        let style = |i: usize| i32::try_from(case["formatter"][i].as_i64().unwrap()).unwrap();
        let zone = case["formatter"][2].as_str().unwrap();
        // The offsets of the three zones.
        let offset = match zone {
            "Asia/Tokyo" => 32_400,
            "Pacific/Pago_Pago" => -39_600,
            _ => 0,
        };
        let answers = case["answers"].as_array().unwrap();
        let mut f = match IntlDateFormatter::new(
            Some(locale),
            style(0),
            style(1),
            Some(zone),
            None,
            None,
        ) {
            Ok(f) => f,
            Err(Error::Unsupported(_)) => {
                refused += answers.len();
                continue;
            }
            Err(e) => panic!("{locale}: {e:?}"),
        };
        if let Some(lenient) = case["formatter"][3].as_bool() {
            f.set_lenient(lenient);
        }
        for answer in answers {
            let text = answer[0].as_str().unwrap();
            let mut end = usize::try_from(answer[1].as_u64().unwrap()).unwrap();
            let midnight = (now() + offset).div_euclid(DAY) * DAY - offset;
            let result = match f.parse(text, Some(&mut end)) {
                Ok(None) => json!(false),
                Ok(Some(at)) => {
                    let at_day = at - midnight;
                    let (day, second) = (at_day.div_euclid(DAY), at_day.rem_euclid(DAY));
                    if at_day.abs() >= 10 * DAY {
                        json!(at)
                    } else if style(1) == -1 {
                        json!(["now", day])
                    } else {
                        json!(["day", day, second])
                    }
                }
                Err(Error::Unsupported(_)) => {
                    refused += 1;
                    continue;
                }
                Err(e) => panic!("{locale} {text:?}: {e:?}"),
            };
            let got = json!([text, answer[1], result, end, f.get_error_code()]);
            if &got == answer {
                equal += 1;
            } else {
                failures.push(format!("{locale} {}: {got} != {answer}", case["formatter"]));
            }
        }
    }
    eprintln!(
        "relative parse: {equal} equal, {refused} refused, {} differ",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{}",
        failures[..failures.len().min(40)].join("\n")
    );
}
