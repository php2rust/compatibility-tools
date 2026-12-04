# php2rust-intl

A part of PHP's intl extension: the default locale, `locale_parse()`,
`locale_compose()` and `Collator`. Written from the PHP manual and from
answers recorded from PHP 8.4.27 built on ICU 78.3 (the ICU symfony/intl
v8.1.5's data comes from); no PHP or ICU source code is used. Collation is
ICU4X 2.3's, which ships the same CLDR (48) as ICU 78.3. MIT.

Used by symfony-rs (symfony/intl: `Locale::getFallback()`, the sorted
`getNames()` lists) and Twig-rs (ext/intl's formatters).

| Contract | Evidence |
|---|---|
| `Locale::getDefault()`: `Locale::setDefault()`'s value (per thread), else ICU's default from `LC_ALL`, `LC_MESSAGES`, `LANG` (codeset dropped, `@modifier` as a variant, `C`/`POSIX` and none at all: `en_US_POSIX`) | oracle `default` (16 environments) |
| `Locale::setDefault()`: always `true`, the string kept as written, `""` back to ICU's default | oracle `set_default` (9) |
| `locale_parse()`: language (lower case, three-letter ISO 639 codes as two-letter, `und` dropped, longer than 11 bytes: `[]`), script (title case), region (upper case, three-letter ISO 3166 codes as two-letter), variants (upper case), private-use subtags after `x`, extensions and `@keywords`/`.codeset` dropped, grandfathered tags whole, `null` above 156 bytes, `""` as the default locale | oracle `parse` (every ICU locale and 300 edge cases), `languages3` (185), `regions3` (264) |
| `locale_compose()`: the order PHP writes subtags in, list and numbered keys, `grandfathered`, `false` for an empty array or a non-string subtag, the `ValueError` without `language` | oracle `compose` (28, and the composition of every parsed case) |
| `new Collator()`: the locale's CLDR collation (`@collation=` keywords as `-u-co-`), `""` as the default locale, `IntlException("Constructor failed")` for a locale ICU cannot read | oracle `asort` (86 locales) |
| `Collator::compare()` and `asort()` with `SORT_REGULAR` (two numeric strings compare as numbers) | oracle `asort`: region names in English and in each locale, and hard cases (case, accents, punctuation, scripts, digits; numeric strings as their own list): 339 lists, the same order as PHP up to values the collator calls equal |

Vectors: `scripts/record.sh intl` runs `oracle/recorders/php_intl.php` in
the `php-icu78` service (`oracle/icu78.Dockerfile`) and writes
`tests/data/intl.json`; `tests/locale.rs` and `tests/collator.rs` replay it.

## Differences

- `Collator::asort()`: PHP's sort is not stable, so values the collator
  calls equal (duplicates, or strings that differ only in ignorable
  characters) come back in an order that only PHP's sort algorithm
  decides. Here they keep their input order. 83 of the 339 recorded lists
  have equal values in another order; the test checks that nothing else
  differs.
- `Collator::asort()` refuses (`Unsupported`) a list that mixes numeric
  and other strings: such a list has no consistent order, so PHP's answer
  depends on its sort algorithm alone.
- `new Collator()` refuses a `_POSIX` locale (`en_US_POSIX`, ICU's default
  without `LANG`) with `CollatorError::PosixUnsupported`: ICU4X has no
  POSIX collation.
- The `intl.default_locale` php.ini setting is not read.
