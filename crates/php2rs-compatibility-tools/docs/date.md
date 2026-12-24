# php2rs_compatibility_tools::date

PHP's date extension: `DateTimeImmutable`, `DateTimeZone`, the date text
parser behind the constructor and `modify()`, `format()`,
`createFromFormat()`, `createFromTimestamp()`, the setters, `add()`,
`sub()`, `diff()` and the default time zone. Written from the PHP manual and from answers recorded from PHP
8.4.27; no PHP source code is used. MIT.

Moved from symfony-rs's symfony-clock crate (`src/php/`), which now
re-exports it as `symfony_clock::php`.

| Contract | Evidence |
|---|---|
| `DateTimeZone::new()`: IANA identifiers (any case, name kept as written), offsets, and every abbreviation of `listAbbreviations()` (`EST`, `EDT`, `GMT`, `Z`, military letters; type 2, with the offset and DST flag PHP gives each key, `data/abbreviations.tsv`); `getName()`, `timezone_type` | oracle `timezones` (52, 1 refused); `tests/date/data/zones.json` `abbreviations` (288) |
| Zone abbreviations of two letters or more in date texts (`2026-05-14 09:00 EDT`, any case) and in `createFromFormat()`'s `T`; offsets after a time with seconds (`+01:23:45`, `+012345`; `:60` carries into the minutes). Refused: malformed offsets (`+01:23:4`, `+1:23:45`), where PHP throws | `zones.json` `parse` (487, 3 refused), `from_format` (238) |
| `DateTimeZone::getTransitions($begin, $end)`: `false` for offset and abbreviation zones; the state at `$begin`, then every transition from `$begin` to `$end` (both included). Refused for zones with a negative DST save (Morocco, Ireland, Namibia, Prague, Bratislava), whose DST flags jiff's database gives the other way round | `zones.json` `transitions` (150, 18 refused) |
| `date_parse()` and `new DateTimeImmutable($text, $zone)`: ISO dates, slash dates (`2000/01/01`), American dates (`12/31/2024`), pointed dates (`01-01-2021`, `1.1.2021`), textual dates (`March 10, 2014`, `March 2014`, `15 Aug 2005`, `15-Aug-05`; `Sep 8` without a year, refused when `s t n d r h` follow the day), times (`3:07`, `3:7`), zones, military letters, `@timestamp`, relative offsets and words in the recorded texts, `next`/`last`/`previous`/`this` with a unit, day names (`Mon, 15 Aug 2005 15:52:01 +0000`, `next monday`, `first monday of`), `first day of` and `last day of` (day 1 or the month's last day after the offsets); a word that a unit only starts (`+1 minut`) is that unit and then a zone word, as PHP's scanner reads it; PHP's error for a month, day, hour, minute or second that is too high (`2024-13-01`, `25:00`). Refused: ordinals, week numbers, 12-hour times | oracle `parse` (484 texts x 4 zones, 73 refused); `tests/date/data/date_ranges.json`: 21 patterns with 10,000 pairs of numbers each (3,970 refused) and 979 texts (59 refused) |
| `DateInterval::createFromDateString()` (`RelativeInterval`): offsets (any number of digits before a unit), `ago`, `first day of`/`last day of`, day names and their abbreviations (`monday`, `Tue`, lists with commas), `next`/`last`/`previous`/`this` with a day name or `week`, `first`... `twelfth`/`next`/`last` `<day> of`; the `y m d h i s f` properties; PHP's errors for malformed texts (`1 dya`, `3600.5`, `-3600`) and "contains non-relative elements" | `tests/date/data/relative.json` `parse` (77 texts, 1 refused: `-2400`) |
| A `DatePeriod` step (`period_step()` for a text interval, `period_step_iso()` for an ISO 8601 one: every field on the wall-clock date) and `add()` of a text interval (`add_relative()`: drops `first/last day of` without a day name) | `relative.json` `period` (342 runs of 8 dates), `iso_period` (42), `add` (342) |
| `modify()`, with PHP's gap and fold rules | oracle `modify` (9,020, 1,460 refused) |
| `format()`: all format characters | oracle `format` (44 instants, every character) |
| `createFromFormat()` with `getLastErrors()` warnings and errors (also the warnings of a parse that gives a date: `create_from_format_with_errors()`), escaped characters, literal characters (digits and other bytes that are no format character; "The format separator does not match"), two-digit years (`y`: 70 to 99 are 19xx, the rest 20xx), textual months (`F`, `M`: names, three-letter forms, `sept`, Roman numerals), the day of the year (`z`, after the year), 12-hour clocks (`g`, `h`; "Hour cannot be higher than 12") with the meridian (`a`, `A`: `am`, `pm`, `a.m.`, `p.m.`), `+` (trailing data as a warning), a partial time (the time fields not given are 0), zones (`e P p T O`) given as offsets (`+02:00`, `-0530`, `GMT+2`), `Z`, `UTC`, a zone abbreviation of two letters or more or an IANA identifier | oracle `from_format` (554, 12 refused: military letters, the format character `x`, `z` before the year, a meridian before the hour or not `am`/`pm`) |
| `createFromTimestamp()` of ints and floats, `DateRangeError` | oracle `timestamps` (636) |
| `setTime()`, `setDate()`, `setISODate()`, `setTimestamp()`, `setMicrosecond()`, `setTimezone()` | oracle `setters` (264, 5 refused) |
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

## Differences

- Date texts: the parser reads the part of PHP's grammar that the
  recorded cases use. Other texts are refused with
  `DateError::Unsupported`, never answered differently. The test pins the
  number of refused cases in each section.
- A setter that gives a local time in a DST gap is refused
  (`DateError::Unsupported`); PHP keeps the written local time.
- `date_parse()` returns the date and time fields only, not PHP's
  `warnings`, `errors` or relative parts.
- Zone data comes from jiff's bundled tzdb, so answers do not change with
  the host. PHP bundles its own copy; zones whose rules changed between
  the two copies can differ.
- php2rs_compatibility_tools::value has an older, smaller date module (`datetime`,
  `date_create`, `dateparse`) that Yaml, HttpFoundation and DBAL use.
  The two will merge into this crate.
