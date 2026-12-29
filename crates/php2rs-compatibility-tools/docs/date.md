# php2rs_compatibility_tools::date

PHP's date extension: `DateTimeImmutable`, `DateTimeZone`, the date text
parser behind the constructor and `modify()`, `format()`,
`createFromFormat()`, `createFromTimestamp()`, the setters, `add()`,
`sub()`, `diff()` and the default time zone. Written from the PHP manual and from answers recorded from PHP
8.4.27; no PHP source code is used. MIT.

The dates of `value` (`DateTimeImmutable` and `DateTime` in
`value::datetime`, `date_create()`, `strtotime()`) are read and written by
this module, so it comes with the feature `value`.

Moved from symfony-rs's symfony-clock crate (`src/php/`), which now
re-exports it as `symfony_clock::php`.

| Contract | Evidence |
|---|---|
| `DateTimeZone::new()`: IANA identifiers (any case, name kept as written), offsets, and every abbreviation of `listAbbreviations()` (`EST`, `EDT`, `GMT`, `Z`, military letters; type 2, with the offset and DST flag PHP gives each key, `data/date/abbreviations.tsv`), also in parentheses; `getName()`, `timezone_type` | oracle `timezones` (52); `tests/date/data/zones.json` `abbreviations` (288) |
| Zones in date texts and in `createFromFormat()`: abbreviations of any case, identifiers, offsets with seconds (`+01:23:45`, `+012345`; `:60` carries into the minutes) | `zones.json` `parse` (487), `from_format` (238); `zone_after.json` |
| `DateTimeZone::getTransitions($begin, $end)`: `false` for offset and abbreviation zones; the state at `$begin`, then every transition from `$begin` to `$end` (both included). The DST flags of the zones with a negative save (Morocco, Ireland, Namibia, Prague, Bratislava) are PHP's | `zones.json` `transitions` (150); `gap.json` `transitions` and `flags` |
| `date_parse()`, `new DateTimeImmutable($text, $zone)` and `modify()`: every format of the manual's page "Supported Date and Time Formats", with the longest match first as in PHP; PHP's warnings and errors with their positions, the zone and the relative part. The formats are one table (`src/date/parse.rs`), read by the lazy DFA of `regex-automata` | `date_texts.json` (examples of the manual and random texts); oracle `parse`, `modify` (9,020); `signed_year.json`, `year_after_time.json`, `date_ranges.json` |
| `DateInterval::createFromDateString()` (`RelativeInterval`): the same texts; the `y m d h i s f` properties; PHP's errors for malformed texts and "contains non-relative elements" | `date_texts.json`; `tests/date/data/relative.json` `parse` (77 texts) |
| A `DatePeriod` step (`period_step()` for a text interval, `period_step_iso()` for an ISO 8601 one: every field on the wall-clock date) and `add()` of a text interval (`add_relative()`: drops `first/last day of` without a day name) | `relative.json` `period` (342 runs of 8 dates), `iso_period` (42), `add` (342) |
| `modify()`, `setTime()`, `setDate()` and `setISODate()` at a DST gap and fold: a date that a setter puts in a gap keeps the written time until its next change | `gap.json`; oracle `modify` |
| `format()`: all format characters | oracle `format` (44 instants, every character) |
| `createFromFormat()` with every format character of the manual's table, and `getLastErrors()`: the warnings and errors with their positions and counts, also the warnings of a parse that gives a date (`create_from_format_with_errors()`) | `from_format.json` (3,504 random formats and texts); oracle `from_format` (554) |
| `createFromTimestamp()` of ints and floats, `DateRangeError` | oracle `timestamps` (636) |
| `setTime()`, `setDate()`, `setISODate()`, `setTimestamp()`, `setMicrosecond()`, `setTimezone()` | oracle `setters` (264) |
| `add()` and `sub()` of a `DateInterval` (`y m d` on the wall-clock date, `h i s f` as elapsed time, `invert`); refused: microseconds that end in a fold hour | oracle `shift` in `tests/date/data/intervals.json` (2,208 dates x add and sub, 0 refused) |
| `diff()`: `y m d h i s f invert days` from a date whose zone has a fixed offset (offset zones, abbreviations, `UTC`): across two offsets the target is read in the first date's offset; a target in an identifier zone is first read at the offset it has then. Refused: from an identifier zone other than `UTC`, and two offsets that put the target in another month (PHP's fields are irregular there) | oracle `diff` (2,409, 321 refused) |
| `date_default_timezone_get()` / `date_default_timezone_set()` (a process-wide `RwLock`, UTC by default) | oracle `default_timezone` |
| `object`: `DateTimeImmutable`, `DateTime` (a mutable handle) and `DateTimeZone` as php2rs_compatibility_tools::value objects: class, `instanceof DateTimeInterface`, `(array)` properties, `format()`, `getTimestamp()`, `getMicrosecond()`, `getOffset()`, `getTimezone()`, `getName()`; `setTimezone()` and `modify()` on `DateTimeImmutable` (new object) and on `DateTime` in place (Rust methods); `==`, `<`, `<=>` by instant across classes and zones (`PhpObject::compare_to`); the `TypeError` of a wrong argument. A null string argument (PHP: `""` and a deprecation) is refused | `tests/date/data/objects.json` (8 dates, 64 comparisons, 8 zones, 9 calls, 4 errors) |
| `DateTimeZone::listIdentifiers()`: every group mask (canonical IDs whose area bit is set), `ALL_WITH_BC` (all 598 IDs, backward links too), `PER_COUNTRY` with a case-sensitive two-letter code, PHP's `ValueError` for any other code; timezonedb 2026.5 as `data/timezonedb.tsv` | oracle `groups` (32 masks), `countries` (247), `country_codes` (15 edge cases) |
| `DatePeriod` (`period`): `new DatePeriod($start, $interval, $end or $recurrences, $options)` with an ISO 8601 or a text interval, `EXCLUDE_START_DATE`, `INCLUDE_END_DATE`; `foreach` (dates of the start date's class, keys from 0, without end for an interval that does not move forward), the `start current end interval recurrences include_start_date include_end_date` properties, `getStartDate()`, `getEndDate()`, `getDateInterval()`, `getRecurrences()`; `DateMalformedPeriodStringException` for recurrences below 1. A text interval is a `DateInterval` object too (`from_string`, `date_string`, its `y`... `f`) | `tests/date/data/period.json` (1,800 constructions, 0 refused) |
| `DateDiff` as a PHP object: the `DateInterval` that `diff()` returns (`(array)` and `__serialize()` with `days`); `DatePeriod::from_values()` takes the interval object and keeps that `days` in `getDateInterval()` and the `interval` property | `tests/date/data/diff_objects.json` (4 intervals and their periods) |
| `DateTimeZone::getLocation()`: `country_code`, `latitude`, `longitude`, `comments` from PHP's index (`data/timezonedb.tsv`), `false` for offsets, abbreviations and the identifiers PHP has no location for | `list_identifiers.json` `locations` (598) |
| `PhpObject::internal_parent()`: an object of a class that extends `DateTime` or `DateTimeImmutable` is read as its date (`object::date_of()`) | `object::date_of` |
| Exception classes and messages (`DateMalformedStringException`, `DateMalformedPeriodStringException`, `DateInvalidTimeZoneException`, `DateRangeError`, ...) | the oracle answers compare class and message |

Vectors: `scripts/record.sh date` runs `oracle/recorders/php_date.php` and
writes `tests/date/data/php_date.json`; `tests/date/php_date.rs` replays it.
`oracle/recorders/php_date_objects.php` writes `tests/date/data/objects.json`
(`tests/date/objects.rs`), and `oracle/recorders/php_date_intervals.php`
writes `tests/date/data/intervals.json` (`tests/date/intervals.rs`).
`scripts/record.sh date-list-identifiers` runs
`oracle/recorders/php_date_list_identifiers.php`, writes
`tests/date/data/list_identifiers.json` and `data/timezonedb.tsv`;
`tests/date/list_identifiers.rs` replays it.
`scripts/record.sh date-relative` runs
`oracle/recorders/php_date_relative.php` and writes
`tests/date/data/relative.json`; `tests/date/relative.rs` replays it.
`scripts/record.sh date-texts`, `date-from-format` and `date-gap` write
`date_texts.json`, `from_format.json` and `gap.json`. The first two
recorders take a seed and a number of texts: `DATE_TEXTS` and
`DATE_FORMATS` name another file for `tests/date/texts.rs` and
`tests/date/from_format.rs`, to compare more random texts with PHP.

## Differences

- A text that gives a date outside the range of the timestamps is refused
  with `DateError::Unsupported`; the numbers of PHP overflow there.
- Zone data comes from jiff's bundled tzdb, so answers do not change with
  the host. PHP bundles its own copy; zones whose rules changed between
  the two copies can differ.
