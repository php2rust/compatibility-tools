# php2rust-intl

A part of PHP's intl extension: the default locale, `locale_parse()`,
`locale_compose()` and `Collator`. Written from the PHP manual and from
answers recorded from PHP 8.4.27 built on ICU 78.3 (the ICU symfony/intl
v8.1.5's data comes from); no PHP or ICU source code is used, except in one
module (below). Collation is ICU4X 2.3's, which ships the same CLDR (48)
as ICU 78.3. MIT, and the Zend Engine License 2.00 for that module.

**The `zend_sort` exception.** `src/zend_sort.rs` is ported from php-src's
`Zend/zend_sort.c` at `php-8.4.27`: PHP's sort is not stable, and only its
own algorithm puts the values a collator calls equal where PHP puts them.
The module keeps php-src's licence notice and the libc++ notice it
carries; the Zend Engine License 2.00 is in `src/LICENSE-Zend`. The rest
of the crate stays free of PHP source.

Used by symfony-rs (symfony/intl: `Locale::getFallback()`, the sorted
`getNames()` lists) and Twig-rs (ext/intl's formatters).

| Contract | Evidence |
|---|---|
| `Locale::getDefault()`: `Locale::setDefault()`'s value (per thread), else ICU's default from `LC_ALL`, `LC_MESSAGES`, `LANG` (codeset dropped, `@modifier` as a variant, `C`/`POSIX` and none at all: `en_US_POSIX`) | oracle `default` (16 environments) |
| `Locale::setDefault()`: always `true`, the string kept as written, `""` back to ICU's default | oracle `set_default` (9) |
| `locale_parse()`: language (lower case, three-letter ISO 639 codes as two-letter, `und` dropped, longer than 11 bytes: `[]`), script (title case), region (upper case, three-letter ISO 3166 codes as two-letter), variants (upper case), private-use subtags after `x`, extensions and `@keywords`/`.codeset` dropped, grandfathered tags whole, `null` above 156 bytes, `""` as the default locale | oracle `parse` (every ICU locale and 300 edge cases), `languages3` (185), `regions3` (264) |
| `locale_compose()`: the order PHP writes subtags in, list and numbered keys, `grandfathered`, `false` for an empty array or a non-string subtag, the `ValueError` without `language` | oracle `compose` (28, and the composition of every parsed case) |
| `new Collator()`: the locale's CLDR collation (`@collation=` keywords as `-u-co-`), `""` as the default locale, `IntlException("Constructor failed")` for a locale ICU cannot read | oracle `asort` (86 locales) |
| `Collator::compare()` and `asort()` with `SORT_REGULAR` (two numeric strings compare as numbers), ordered by `zend_sort()` (`zend_hash_sort()`'s hybrid insertion sort and quicksort, not stable), so values the collator calls equal come back where PHP leaves them | oracle `asort`: region names in English and in each locale, hard cases (case, accents, punctuation, scripts, digits; numeric strings as their own list), and shuffled lists of equal values (12, 60 and 1,100 entries: insertion sort, 3-pivot and 5-pivot quicksort) in 4 locales: all 343 lists in exactly PHP's order |
| `IntlTimeZone::createTimeZone()->getID()`: ICU's zone IDs as written, custom `GMT` offsets (any case; `+h`, `+hh`, `+hmm`, `+hhmm`, `+hmmss`, `+hhmmss`, `+h:mm`, `+hh:mm[:ss]`, up to 23:59:59) as `GMT+hh:mm[:ss]` (zero: `GMT`), anything else `Etc/Unknown`; `IntlTimeZone::createEnumeration()`: the ICU 78.3 ID list (`data/icu_timezone_ids.txt`) | oracle `time_zone_ids` (638), `create_time_zone` (2,966 texts, 12 refused) |
| `Locale::canonicalize()`: language/script/region/variant as `locale_parse()` cases them, `__VARIANT` without a region, `.codeset` dropped, `@keywords` with lower-case keys, sorted, the first duplicate kept; `root`: `""`; `null` above 156 bytes or for a language longer than 11 bytes | oracle `canonicalize` (10,184 texts, 1,737 refused) |

Vectors: `scripts/record.sh intl` runs `oracle/recorders/php_intl.php` in
the `php-icu78` service (`oracle/icu78.Dockerfile`) and writes
`tests/data/intl.json`; `tests/locale.rs` and `tests/collator.rs` replay it.
`scripts/record.sh intl-timezone-locale` runs
`oracle/recorders/php_intl_timezone_locale.php` the same way, writes
`tests/data/timezone_locale.json` and `data/icu_timezone_ids.txt`;
`tests/timezone_locale.rs` replays it.

## Differences

- `Collator::asort()` refuses (`Unsupported`) a list that mixes numeric
  and other strings: ext/intl decides which strings are numeric with its
  own rules (not `is_numeric()`'s), which are not ported.
- `new Collator()` refuses a `_POSIX` locale (`en_US_POSIX`, ICU's default
  without `LANG`) with `CollatorError::PosixUnsupported`: ICU4X has no
  POSIX collation.
- The `intl.default_locale` php.ini setting is not read.
- `Locale::canonicalize()` refuses (`UnsupportedLocale`) what ICU reads
  as a BCP 47 tag with extensions: one-character subtags before the end
  (`en-u-US`, `en_1_US`, `en-x-...`), empty fields inside the locale
  (`en__US`, `en--US`), and grandfathered tags. The test pins
  the number of refused cases.
- `IntlTimeZone::createTimeZone()` refuses (`UnsupportedTimeZoneId`)
  `GMT` offsets written with non-ASCII digits.
