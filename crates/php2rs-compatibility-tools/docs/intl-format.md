# php2rs_compatibility_tools::intl_format

PHP 8.4's `IntlDateFormatter`, `NumberFormatter`, `IntlCalendar` and `MessageFormatter` as
they format and parse on ICU 78.3: for twig/intl-extra's `format_date`,
`format_time`, `format_datetime`, `format_number`, `format_*_number` and
`format_currency` (and the prototype formatters intl-extra reads its
defaults from), and for symfony/form's number and date types. Written
from answers recorded from PHP (`oracle/icu78.Dockerfile`, the compose
service `php-icu78`); no PHP source code is used. BSD-3-Clause
([LICENSE](../LICENSE-intl-format)), as it was in php2rust/twigphp--Twig-rs's
`ext/intl`, where it was written first, except the date parser
(`src/date_parse.rs`, `src/parse_calendar.rs`, `src/zone_parse.rs`), which
is ported from ICU 78's C++ sources under the Unicode License V3
([LICENSE-ICU](../src/intl_format/LICENSE-ICU)) by the owner's decision (AGENTS.md).

How it works:

- the style patterns (`FULL` ... `SHORT`, date type x time type) are ICU's,
  recorded per locale (`data/date_patterns.tsv`);
- the names in a pattern (months, weekdays, eras, AM/PM, noon, time
  zones) are ICU4X 2.3's, which ships CLDR 48.2, the CLDR of ICU 78.3;
  numbers use ICU4X's digits for the locale;
- the names ICU4X has none for are ICU's, recorded per locale
  (`data/date_names.tsv`: flexible day periods, quarters), and so are the
  pieces of the localized GMT format (`data/date_gmt.tsv`);
- the week rules (`w`, `W`, `Y`, `e`, `c`) are ICU4X's first day of the
  week with CLDR's minimum days (`src/week.rs`);
- the local time of an instant comes from jiff's copy of the IANA time
  zone database, the copy php2rs_compatibility_tools::date reads.

`scripts/record.sh intl-format-date` records `tests/intl_format/data/date.json`;
`scripts/record.sh intl-format-date-parse` records
`tests/intl_format/data/date_parse.json` (its two-digit years depend on the day it was
recorded: the test sets that day's start, 1946-12-15T11:01Z) and
`intl-format-date-setters` `tests/intl_format/data/date_setters.json` and
`intl-format-date-julian` `tests/intl_format/data/date_julian.json`,
`intl-format-date-proleptic` `tests/intl_format/data/date_proleptic.json` and
`intl-format-date-roc` `tests/intl_format/data/date_roc.json` (its two-digit years
too: the test sets 1946-12-15);
`scripts/intl_format_date_patterns.py` writes the three tables from it.
`scripts/record.sh intl-format-getters` records `tests/intl_format/data/getters.json` (the
getters and setters, `IntlCalendar`); `scripts/intl_format_date_actual.py`
writes `data/date_actual.tsv` from it, `scripts/intl_format_approximately.py`
`data/number_approximately.tsv`.
`scripts/record.sh intl-format-numbering` records `tests/intl_format/data/numbering.json`
(`@numbers=`); `scripts/intl_format_numbering.py` writes `data/numbering_*.tsv` from it.

## IntlDateFormatter

| Contract | Evidence |
|---|---|
| `new IntlDateFormatter($locale, $dateType, $timeType, $timezone, $calendar, $pattern)`: the locale ICU picks for a locale string (aliases, likely scripts, truncation, `@numbers=`), `Locale::getDefault()` and `date_default_timezone_get()` for `null`, the style pattern for an empty pattern, `ValueError` for a locale ICU has no data for, `IntlException` with PHP's messages for a bad date or time type, calendar, time zone or locale length | `probes` (28 locale strings), `errors` (10 calls) |
| `getPattern()`, `getLocale()` (the locale ICU found the patterns in, `data/date_actual.tsv`; `root` for `NONE`/`NONE`), `getDateType()`, `getTimeType()`, `getCalendar()` (`false` for a calendar object), `getTimeZoneId()` | `styles`, `probes`; getters.json `calendars` (906 locales and 19 probes) |
| `@calendar=gregorian` where the locale's calendar is the Gregorian one: the same patterns | getters.json `gregorian_keyword`: 15,600 equal |
| An `IntlCalendar` as `$calendar` (`new_with_calendar()`) and `setCalendar()` (a type, or an object, whose zone it takes); `getCalendarObject()`; the week fields (`w`, `W`, `Y`, `e`, `c`) with the calendar's first day of the week and minimal days | getters.json `formatters` (61), `weeks`: 49 week settings x 64 days, all 3,136 equal |
| The 25 style patterns of each of ICU's 906 locales | `styles`: 15,800 equal, the refused locales below aside |
| `format()` with an int, a float (`NAN` is `""`) or a `DateTimeInterface` (its instant, in the formatter's zone) | `inputs` (6) |
| Every field ICU knows in every width: eras, years (`y`, `Y`, `u`, `r`), quarters, months, weeks, days, weekdays (`E`, `e`, `c`), AM/PM (`a`), noon (`b`), flexible day periods (`B`), hours (`h`, `H`, `k`, `K`), minutes, seconds, fractions, milliseconds in the day (`A`), Julian days (`g`); `j`, `J`, `C` write nothing; quoting | `corpus`: 110 patterns x 30 locales x 7 instants (1653 to 9999), all 22,680 equal; `periods`: 8 patterns x 10 locales x 11 times around noon and midnight, all equal |
| Time zones: `z`...`zzzz` (with ICU's fallback to the GMT format where a locale has no name, and before 1970), `Z`...`ZZZZZ`, `O`, `OOOO`, `V`, `VV`, `VVV`, `X`...`XXXXX`, `x`...`xxxxx`; IANA zones, their aliases, `GMT+hh:mm` zones | `zones`: 27 fields x 10 locales x 19 zones, winter and summer: all 9,120 of the supported fields equal |
| The `RELATIVE_*` date types: the word for a day near today, joined with the time as the locale joins them; the date for the other days; `setPattern()` and `$pattern` change nothing; a relative time type is ICU's default pattern | date_relative.json `locales`: 632 equal (patterns, the words of the days -5 to 5, a text per date type), 274 refused (the locales below); `zones`: 96, `absolute`: 120 equal and 48 refused, `setters`: 7, all equal |
| Every pair of date and time types, with and without a pattern: the pattern, `getLocale()`, `isLenient()`, the exceptions | date_relative.json `constructor`: 84, all equal |
| `@numbers=` with each numbering system with ten digits | date_relative.json `numbers`: 78 equal, 6 refused |
| `TRADITIONAL` for a locale whose calendar is the Gregorian one | `traditional`: 624 equal |
| `setPattern()`, `setTimeZone()` (an identifier, or `null` for `date_default_timezone_get()`), `setLenient()`, `isLenient()` | date_setters.json: 8 formatters x 17 steps, all equal |
| `format()` before 1582-10-15 with ICU's default calendar, the Julian one before that day: every field, but the ones counted from the start of the year (`D`, `w`, `Y`) in 1582 | date_julian.json: 4 locales x 4 zones x 20 patterns x 23 instants (-1000 to 1789), all equal, or refused (1582) |
| `format()` before 1582-10-15 with an `IntlGregorianCalendar` after `setGregorianChange(-PHP_FLOAT_MAX)` (proleptic Gregorian); `Z` with offset seconds (local mean time); UTC names before 1970 | date_proleptic.json: 4 locales x 4 zones x 18 patterns x 13 instants (1 to 1600), all equal |
| The `roc` calendar as an `IntlCalendar` object (`IntlCalendar::createInstance($zone, '...@calendar=roc')`): `format()` and `parse()` with its years (from 1912, ICU's `TaiwanCalendar`), two-digit years in its default century | date_roc.json: 3 locales x 2 calendar locales x 3 zones, 15 format patterns x 17 instants (4,260 equal, 330 refused) and 8 parse patterns x 18 texts (2,592 equal) |
| `parse($string, &$offset)`, lenient (PHP's default) and after `setLenient(false)` (ICU 78's `SimpleDateFormat::parse()`, ported): every field this port writes but `U`, `r`, `g`, `A`, `b`, `B`, `v` and `V`...`VVVV` other than `VV`; the result in seconds (truncated), `false` with `U_PARSE_ERROR` and the byte offset where it failed; abutting numeric fields, two-digit years in the 100 years from 80 years before now, ICU's era and white space rules; the calendar checked as ICU's non-lenient calendar, or fields out of range moving the others; Gregorian change at ICU's default or `-PHP_FLOAT_MAX` (`IntlCalendar::setGregorianChange()`); zones: the localized GMT format and its zero format, ISO 8601 offsets, zone identifiers, and the names of the formatter's zone and UTC | date_parse.json: 1,888 formatters (19 locales, all style pairs, 68 patterns, 5 zones, 2 calendars), 346,707 texts: 342,733 equal, 3,974 refused (names of other zones, and names with a date before 1970); date_parse_lenient.json: 1,000 formatters with 25 random texts each, 24,811 equal and 189 refused (other seeds of the recorder, 400,000 lenient and 100,000 strict texts: no difference) |
| `parse()` with a `RELATIVE_*` date type: a word alone is that day at the current time, a word with a time is that day's date; a word must be written as the locale writes it | date_relative_parse.json: 910 formatters (each 5th locale), 41,395 texts: 31,195 equal, 10,200 refused (the locales below); all locales (205,320 texts): no difference |

## IntlCalendar

| Contract | Evidence |
|---|---|
| `IntlCalendar::createInstance($timezone, $locale)`: `getType()` (the `@calendar=` keyword's, else the locale's region's calendar), `getLocale(Locale::VALID_LOCALE)`, `getFirstDayOfWeek()`, `getMinimalDaysInFirstWeek()` (the region's, or the likely region's), `getTimeZone()->getID()`; `setFirstDayOfWeek()`, `setMinimalDaysInFirstWeek()` and their `ValueError`s | getters.json `calendars`: 906 locales and 19 probes, all equal but the refused; `calendar_setters` |
| `getTime()` (the time it was made, in milliseconds), `isLenient()` (`true`), `getRepeatedWallTimeOption()` and `getSkippedWallTimeOption()` (`WALLTIME_LAST`), `getTimeZone()`; `IntlDateFormatter::getTimeZone()` | time_zone.json `calendars`: 24 zones, all equal; `calendar_time_is_now` |
| `inDaylightTime()` at an instant (`in_daylight_time()`): `false` for a zone that observes no daylight saving time in the current year, as ICU's Gregorian calendar; the IANA rules read in ICU's "rearguard" form (a negative daylight saving time, Europe/Dublin, is the standard time) | time_zone.json `in_daylight_time`: 24 zones x 7 instants (1970 to 2025), all 168 equal |

## IntlTimeZone

| Contract | Evidence |
|---|---|
| `TimeZoneRules`: `getRawOffset()` and `getDSTSavings()` (milliseconds, the current rules; an hour for a custom `GMT+hh:mm` zone, 0 for ICU's zones without daylight saving time), `useDaylightTime()` (in the current year), `getDisplayName(false, IntlTimeZone::DISPLAY_LONG, $locale)` (the date formatter's `zzzz` at an instant of standard time) | time_zone.json `zones`: 24 zones (custom, rearguard-only, half-hour savings) x 4 locales, all 96 equal but the 8 refused names below; recorded 2026-12-17 |

### Differences

- `getDisplayName()` of Africa/Casablanca and Africa/El_Aaiun:
  `Error::Unsupported` (ICU writes the GMT format, ICU4X a metazone name);
  the daylight and short names and the other `IntlTimeZone` methods: not
  written.

The valid locale is the one ICU's week data is looked up with: the
locale with its likely region where it names none, found as ICU finds a
bundle (`date_patterns::locate()`); 12 locales ICU ships have their
parent's (`VALID_PARENTS` in `src/calendar.rs`, from the recording).

### Differences

- `getLocale(Locale::ACTUAL_LOCALE)` (the locale ICU found the month
  names in), the calendar fields and arithmetic (`get()`, `add()`,
  `set()`, ...) and the other methods: not written (`Error::Unsupported`
  or absent);
- a locale whose language ICU has no data for (ICU falls back to its
  default locale), an unknown `@calendar=` value or zone: refused.

### Differences

These are refused (`Error::Unsupported`), never formatted differently:

- 113 locales (and the locales under them) whose names, day periods or
  digits in ICU4X 2.3's data are not ICU 78.3's, such as `ff`, `gsw`,
  `haw`, `ckb`, `mt`, `yi` (`ICU4X_GAPS` in `src/date_patterns.rs`):
  ICU4X falls back to the root locale's (`PM`, `New York (+0)` where ICU
  writes the locale's words and `GMT-05:00`);
- the `v`, `vvvv` and `VVVV` fields (generic zone names): where ICU names
  the country (`United Kingdom Time`, `Ukraine Time`) ICU4X names a
  short country name or the city (`UK Time`, `Kyiv Time`);
- with a `RELATIVE_*` date type, a day without a word where the locale's
  calendar is not the Gregorian one (`fa`, `th`: ICU writes it in that
  calendar, whatever `$calendar` is), `parse()` in such a locale and with
  a `roc` calendar;
- `@numbers=` with a numbering system without digits (`roman`, `jpan`);
- `TRADITIONAL` where the locale's calendar is not the Gregorian one
  (Buddhist for `th`, Persian for `fa` and `ps`, and others);
- locale keywords other than `numbers` and `calendar=gregorian`
  (`@hours=`, other calendars, ...), `@calendar=gregorian` where the
  locale's calendar is another one (its Gregorian patterns are not
  recorded), the POSIX locales (`C`, `POSIX`), grandfathered tags and
  `iw` (whose ICU patterns are not `he`'s);
- dates after the year 9999;
- `IntlCalendar` objects of another calendar than the Gregorian and the
  `roc` one (Hebrew, Buddhist, Japanese, ...); with the `roc` calendar,
  the era names (`G`), and `parse()` of `G` and `Y`;
- the day of year and week fields (`D`, `w`, `Y`) in 1582 with a calendar
  that is not proleptic (ICU's year 1582 is ten days shorter);
- `parse()` from an offset inside a character;
- in `parse()`: the names of other zones than the formatter's and UTC,
  the name of the formatter's zone with a date before 1970 (ICU takes the
  older offsets of the zone that stands for the name, such as
  `Europe/Paris` for `CET`),
  and the fields `U`, `r`, `g`, `A`, `b`, `B`, `v`, `V`, `VVV`, `VVVV`;
- `IntlCalendar::setGregorianChange()` with another date than ICU's
  default and `-PHP_FLOAT_MAX`;
- the other methods: not written yet (intl-extra and symfony/form do not
  call them).

## NumberFormatter

How it works:

- the style patterns (`DECIMAL`, `PERCENT`, `CURRENCY`), the symbols and
  the currency of each locale's region are ICU's, recorded per locale
  (`data/number_formats.tsv`), and so are the currency symbols
  (`data/number_currencies.tsv`), the currencies with their own
  separators in a locale (`data/number_currency_formats.tsv`: the
  escudo's `$`) and the fraction digits of each currency
  (`data/currency_digits.tsv`);
- a pattern sets what ICU's `DecimalFormat` sets from it (digits,
  grouping, affixes, `%`), and `setAttribute()` changes what ICU's
  setters change (`src/number_pattern.rs`, `src/number_formatter.rs`);
- numbers are exact decimals (`fixed_decimal`): a float is its shortest
  round-trip decimal, as ICU takes it, and is rounded with ICU's rounding
  modes (`ROUND_HALFEVEN` by default) and increments;
- the space between a currency symbol and a digit is ICU's currency
  spacing, with ICU4X's Unicode general categories (`icu_properties`).

`parse()` (`src/number_parse.rs`) is ICU's number parser as the
recorded answers show it: in strict mode (the default) the minus sign of
the negative prefix, the bidi marks, digits of any script, the decimal
separator and the grouping separator of the locale or one of their kind
(`,` and its look-alikes, `.` and its look-alikes, spaces and
apostrophes), group sizes checked (a group of the wrong size fails the
parse), `NaN`, `∞` and an exponent; in lenient mode (`LENIENT_PARSE`)
any plus or minus sign before the number, spaces, and groups of any size
but one digit.

`scripts/record.sh intl-format-number` records `tests/intl_format/data/number.json`;
`scripts/intl_format_number_data.py` writes the four tables from it.
`scripts/record.sh intl-format-parse` records `tests/intl_format/data/parse.json`,
`scripts/record.sh intl-format-number-patterns` `tests/intl_format/data/number_patterns.json`.

| Contract | Evidence |
|---|---|
| `new NumberFormatter($locale, $style)` for `DECIMAL`, `PERCENT`, `CURRENCY`, `SCIENTIFIC`: the ICU locale (`getLocale()`), `ValueError` for a locale ICU has no data for, `IntlException` (`Constructor failed`) for a style ICU does not know | `locales`: the 3 patterns of each of ICU's 906 locales, all 2,718 equal; `probes`, `errors` |
| The locale keyword `numbers` with a numbering system with ten digits (`ar@numbers=arab`): the locale's patterns, symbols and approximately sign for the system, its digits; `IntlException` (`Constructor failed`) for a name ICU does not know; `parse()` | numbering.json: 906 locales x 78 systems x 3 styles x 5 numbers (as one md5 per locale), 11 locales in full, `parse()` of their 4,290 `DECIMAL` texts (55 refused), all equal |
| `format($num)` with an int or a float: grouping (primary and secondary), the minus sign, `-0`, `INF`, `NAN`, floats up to `1.8e308` and down to `5e-324`, each locale's digits and symbols | `corpus`: 38 numbers x 3 styles x 30 locales |
| `formatCurrency($amount, $currency)`: each locale's symbols, ICU's currency spacing, the currency's fraction digits and separators, codes taken as ICU takes them (the first three letters, uppercased, `""` is `XXX`; `false` otherwise) | `corpus`: 38 amounts x 9 currencies x 30 locales (with the styles, all 13,680 equal); `locales` (spacing in every locale), `specific`, `codes`: all equal |
| `setPattern()` and `from_pattern()` (`PATTERN_DECIMAL`, and the patterns of `MessageFormatter`): digits, significant digits (`@`), rounding increments (`0.05`), exponents (`##0.00E+0`), padding (`*x`), a currency sign as decimal separator, the negative subpattern; ICU's errors; what the setters set before that stays; `getPattern()` after any setter | number_patterns.json `patterns`: 676 (2 refused), `steps`: 500 formatters with setters in any order, `constructor`, `messages`; four more random recordings with 24,000 formatters each way, all equal |
| The `SCIENTIFIC` style: exponent, its sign and symbol, engineering notation, attributes | number_patterns.json `scientific`: the 906 locales, all equal; `steps` |
| `format($num, $type)` with `TYPE_DEFAULT`, `TYPE_INT32` (wraps), `TYPE_INT64`, `TYPE_DOUBLE`; `ValueError` for `TYPE_CURRENCY` | `types` |
| `setAttribute()` with each attribute intl-extra sets: grouping, the integer, fraction and significant digits, the multiplier, the rounding mode and increment, the format width and padding position, the decimal separator always shown; its `true` or `false` | `attributes`: 19 attributes x 3 to 7 values x 3 styles x 5 locales x 8 numbers, all 8,280 equal |
| `getAttribute()` of every attribute (0 to 20) after `setAttribute()`: the digits ICU formats with, the multiplier, the increment it rounds to (0 when it ignores one), PHP's `false` for ICU's -1 | getters.json `number`: 8 locales x 3 styles x 86 sequences, every getter and 10 formats, all 121,968 equal |
| `getTextAttribute()` and `setTextAttribute()`: the prefixes and suffixes (as the pattern writes them, or the text set, written as it is but for `~`, the locale's approximately sign, which ICU does not quote), the padding character, the currency code (`XXX` but for the currency style; `""` is `XXX`, three characters uppercased, `false` otherwise; a currency code set makes the formatter write the monetary separators, as ICU's `useCurrency`); `false` for the rule sets | getters.json `text`: 4 locales x 3 styles x 8 attributes x 14 values and 5 sets of affixes, all 83,016 equal; getters.json `approximately`: `~` in a prefix in the 906 locales ICU ships, all equal; intl-extra's prototype recordings (a currency code set by a prototype) |
| `parse($string, $type, &$offset)` for `DECIMAL`: the number with `TYPE_DOUBLE` (`-0.0`, `NAN`, `INF`, correctly rounded), `TYPE_INT64` and `TYPE_INT32` (truncated; `false` and `U_INVALID_FORMAT_ERROR` out of range, `NaN` as C casts it), `false` and `U_PARSE_ERROR` for no number; the offset in bytes where it stopped (where it failed, for a failure); `ValueError` for another type; with grouping on or off, the fraction digits, `PARSE_INT_ONLY` and `LENIENT_PARSE`; `getErrorCode()`, `getErrorMessage()` | parse.json `numbers`: 50 locales, 12,716 texts in all, x 6 settings (with grouping: 4 types), all 114,444 equal |
| `parse()` from an offset: from a byte, `U_INVALID_CHAR_FOUND` inside a character, `0.0` outside the text | parse.json `starts`: 196 offsets, all equal |
| The characters `parse()` takes as a grouping separator, a decimal separator, a minus sign, a sign or an ignorable character, strict and lenient | parse.json `sets`: 7 locales x 2 modes x 5 sets, every code point of the BMP, all equal |
| `getSymbol()` and `setSymbol()` of the 18 `*_SYMBOL`s: what each changes in `format()` and `formatCurrency()` (a zero digit that is a digit brings the nine after it, other text replaces the zero only; the currency symbols only for the formatter's own currency; `formatCurrency()` writes the monetary separators whatever the style) | getters.json `symbols`: 3 locales x 3 styles x 18 symbols x 10 values, all 95,580 equal |

### Differences

These are refused (`Error::Unsupported`), never formatted differently:

- the rule-based styles (`SPELLOUT`,
  `ORDINAL`, `DURATION`), and the other styles ICU knows
  (`PATTERN_DECIMAL`, `CURRENCY_ACCOUNTING`, ...);
- locale keywords other than `numbers` (`@currency=`, ...): ICU changes the
  symbols and patterns for them; the numbering systems without ten digits
  (`roman`, `hans`, ...) and the names that stand for a system of the locale
  (`native`, `traditional`, `finance`, `default`); `parse()` with `hanidec`;
  `IntlDateFormatter::parse()` with `@numbers=`; the POSIX locales (`C`, `POSIX`) and
  grandfathered tags;
- the rounding mode `ROUND_UNNECESSARY`, padding positions ICU does not
  know, and a pattern with a padding of several characters;
- floats out of the `int` range as `TYPE_INT32` or `TYPE_INT64`;
- `parseCurrency()`: not written yet (ICU also reads the names of the
  currencies, in every locale);
- `parse()` with another style than `DECIMAL`, or after prefixes,
  suffixes, the multiplier, the padding or the zero digit were changed;
- `getSymbol()` and `setSymbol()` of ICU's digit symbols (after
  `MONETARY_GROUPING_SEPARATOR_SYMBOL`).

## MessageFormatter

`new MessageFormatter($locale, $pattern)`, `format()`, `getPattern()`,
`getErrorCode()` and `getErrorMessage()`. The pattern parser
(`src/message_pattern.rs`) follows ICU's `MessageFormat` syntax with the
default apostrophe mode (`DOUBLE_OPTIONAL`); the sub-formats are this
crate's `NumberFormatter` and `IntlDateFormatter`; plural forms are
ICU4X's plural rules (CLDR 48), with the rules of the languages ICU4X has
none for in `src/plural_rules.rs`. `scripts/record.sh intl-format-message`
records `tests/intl_format/data/message_formatter.json` from the cases
`scripts/intl_message_formatter_cases.py` writes.

| Contract | Evidence |
| --- | --- |
| The constructor's `IntlException`: `pattern syntax error (parse error at offset N, after "...", before or at "..."): U_PATTERN_SYNTAX_ERROR` (UTF-16 offsets, 15 units of context) and `msgfmt_create: message formatter creation failed: U_...` for unmatched braces, a missing `other`, an unknown type, an empty pattern and a numbered argument with two types; `intl_get_error_code()` | message_formatter.json: 133 failing patterns, all equal |
| Literal text with ICU's apostrophe rules (`''`, quoting before `{`, `}`, `#` in a plural and `\|` in a choice, an unclosed quote to the end), a top-level `}` as text, `#` in plural sub-messages, nested arguments | message_formatter.json: 27 text patterns, all equal |
| Arguments by number and by name (array keys), white space in `{ 0 , number }`, `{name}` written back for a missing value, PHP's conversions: no type is a string (`(string)`, floats with 14 digits, an object without `__toString()` throws `Error`), `number` a float, `integer` a 32-bit int (with PHP's range errors), `date`/`time` seconds or a `DateTimeInterface` (else `The argument for key '...' cannot be used as a date or time`), a key the pattern does not name keeps its type; `Inconsistent types declared for an argument` | message_formatter.json: 37 values x 7 patterns, 78 argument patterns, all equal |
| `{n,number}`, `integer`, `percent`, `currency` and number patterns; `{n,date}`, `{n,time}` with the four styles and date patterns, in the formatter's locale | message_formatter.json: 10 locales x 9 number styles x 14 numbers, 5 locales x 14 date styles x 8 instants: all equal but the refused |
| `plural` (with `offset:`, `=n`, the keyword of the number as the default decimal format shows it), `selectordinal`, `select`, `choice` (`#`, `<`, `≤`); `U_INTERNAL_PROGRAM_ERROR` for a plural of NaN | message_formatter.json: 13 plural patterns x 22 counts x 8 locales, the plural and ordinal keywords of 22 numbers in 374 locales (every ICU language, and every ICU locale name with a script), 45 select and 45 choice cases, all equal |

Total: 5,457 cases, 4,624 equal, 833 refused, none different.

### Differences

These are refused (`MessageError::Unsupported`), never formatted
differently: number and date skeletons (`::`), the `spellout`,
`ordinal` and `duration` types, the number patterns, locales and dates
`NumberFormatter` and `IntlDateFormatter` refuse; `parse()`, `setPattern()`
and `getLocale()` are not written. PHP's warnings (`Array to string
conversion`, an object converted to a number) are not reproduced.

Dependencies: `icu_calendar`, `icu_datetime`, `icu_decimal`,
`icu_locale`, `icu_locale_core`, `icu_plurals`, `icu_properties`, `icu_time` (all `~2.3`, kept below 2.4,
which moves to CLDR 49), `fixed_decimal`, `writeable`, `jiff`, and
php2rust/compatibility-tools' php2rs_compatibility_tools::intl (`Locale::getDefault()`,
`locale_parse()`) and php2rs_compatibility_tools::date (`DateTimeImmutable`, the default
time zone) and php2rs_compatibility_tools::value (the PHP values `MessageFormatter::format()`
takes).
