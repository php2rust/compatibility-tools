//! Date texts with numbers in and out of range, day names, `15 Aug 2005`,
//! American dates and military letters, against PHP 8.4.27's answers
//! (`scripts/record.sh date-ranges`, `oracle/recorders/php_date_ranges.php`).
//! A text that the port refuses (`DateError::Unsupported`) is counted.
//!
//! Upstream: none

use php2rs_compatibility_tools::date::{DateError, DateTimeImmutable, date_parse};
use serde_json::{Value, json};

const F: &str = "Y-m-d H:i:s.u P e T I";

fn data() -> Value {
    serde_json::from_str(include_str!("data/date_ranges.json")).expect("date_ranges.json")
}

/// `sprintf($pattern, $a, $b)` for `%02d` and `%d`.
fn sprintf(pattern: &str, a: u64, b: u64) -> String {
    [a, b].iter().fold(pattern.to_owned(), |text, n| {
        if text.contains("%02d") {
            text.replacen("%02d", &format!("{n:02}"), 1)
        } else {
            text.replacen("%d", &n.to_string(), 1)
        }
    })
}

/// `position: message` of an error, without the byte.
fn error_key(text: &str, error: &DateError) -> String {
    let start = format!("Failed to parse time string ({text}) at position ");
    let rest = error.message().strip_prefix(&start).expect(text).to_owned();
    let (position, message) = rest.split_once(" (").expect("a byte");
    format!(
        "{position}{}",
        &message[message.find("): ").expect("a message") + 1..]
    )
}

#[test]
fn numbers() {
    let mut refused = Vec::new();
    let mut differ = Vec::new();
    for grid in data()["grids"].as_array().unwrap() {
        let pattern = grid["pattern"].as_str().unwrap();
        let mut count = 0;
        for (expected, ranges) in grid["answers"].as_object().unwrap() {
            for range in ranges.as_array().unwrap() {
                for n in range[0].as_u64().unwrap()..=range[1].as_u64().unwrap() {
                    let text = sprintf(pattern, n / 100, n % 100);
                    let actual = match DateTimeImmutable::new(&text, None) {
                        Ok(_) => "ok".to_owned(),
                        Err(DateError::Unsupported(_)) => {
                            count += 1;
                            continue;
                        }
                        Err(e) => error_key(&text, &e),
                    };
                    if *expected != actual {
                        differ.push(format!("{text}: PHP {expected}, Rust {actual}"));
                    }
                }
            }
        }
        if count > 0 {
            refused.push((pattern.to_owned(), count));
        }
    }
    assert!(
        differ.is_empty(),
        "{} differ:\n{}",
        differ.len(),
        differ[..differ.len().min(60)].join("\n")
    );
    // A day or a month of one digit beside one that is too high.
    let expected = [
        ("%d/%d/2024", 1550),
        ("%d.%d.2024", 870),
        ("%d-%d-2024", 1550),
    ];
    assert_eq!(expected.map(|(p, n)| (p.to_owned(), n)).to_vec(), refused);
}

#[test]
fn texts() {
    let mut refused = Vec::new();
    let mut differ = Vec::new();
    for case in data()["texts"].as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let mut row = json!({"text": text});
        match DateTimeImmutable::new(text, None) {
            Ok(date) => {
                let p = date_parse(text).expect(text);
                let fields = [p.year, p.month, p.day, p.hour, p.minute, p.second]
                    .map(|field| field.map_or(json!(false), |n| json!(n)));
                row["date"] = json!(date.format(F));
                row["date_parse"] = json!(fields);
            }
            Err(DateError::Unsupported(_)) => {
                refused.push(text.to_owned());
                continue;
            }
            Err(e) => row["message"] = json!(e.message()),
        }
        if *case != row {
            differ.push(format!("PHP {case}\n    Rust {row}"));
        }
    }
    assert!(
        differ.is_empty(),
        "{} differ:\n{}",
        differ.len(),
        differ[..differ.len().min(60)].join("\n")
    );
    assert_eq!(59, refused.len(), "refused: {refused:#?}");
}
