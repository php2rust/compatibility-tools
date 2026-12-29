//! The characters of `\pL` and `\pN` outside ASCII, as PHP 8.4.27's
//! `FILTER_FLAG_EMAIL_UNICODE` takes them
//! (`oracle/recorders/php_value_letters.php`).
//!
//! Upstream: none

use std::sync::OnceLock;

/// The first and the last code point of each range, in order.
fn ranges() -> &'static [(u32, u32)] {
    static RANGES: OnceLock<Vec<(u32, u32)>> = OnceLock::new();
    RANGES.get_or_init(|| {
        include_str!("../../../data/value/letters.tsv")
            .lines()
            .filter_map(|line| {
                let (first, last) = line.split_once('\t')?;
                Some((
                    u32::from_str_radix(first, 16).ok()?,
                    u32::from_str_radix(last, 16).ok()?,
                ))
            })
            .collect()
    })
}

pub(super) fn is_letter_or_number(c: char) -> bool {
    let code = u32::from(c);
    let ranges = ranges();
    let after = ranges.partition_point(|&(first, _)| first <= code);
    after
        .checked_sub(1)
        .is_some_and(|index| code <= ranges[index].1)
}
