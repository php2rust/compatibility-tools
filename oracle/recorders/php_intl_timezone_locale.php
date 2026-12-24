<?php
// What PHP's intl extension (on ICU 78.3, the php-icu78 service) answers,
// for crates/php2rs-compatibility-tools/tests/intl/data/timezone_locale.json
// (scripts/record.sh intl-timezone-locale), which also writes the crate's
// data/icu_timezone_ids.txt from it:
//
// - time_zone_ids: IntlTimeZone::createEnumeration(), ICU's zone IDs;
// - create_time_zone: IntlTimeZone::createTimeZone($id)->getID() for each
//   ID, its lower- and upper-case forms, custom "GMT+hh:mm" IDs (every
//   digit count, colon forms, out-of-range fields, other prefixes) and
//   the identifiers symfony/validator's tests use;
// - canonicalize: Locale::canonicalize() of every locale ICU ships
//   (ResourceBundle::getLocales('')) in several spellings (`-`, case,
//   `.codeset`, `@keywords`), of generated subtag combinations and of
//   hand-picked edge cases ("" is left out: it gives the default locale).
//
// false and null are written as themselves.

$ids = iterator_to_array(IntlTimeZone::createEnumeration(), false);

$zones = [];
foreach ($ids as $id) {
    $zones[] = $id;
    $zones[] = strtolower($id);
    $zones[] = strtoupper($id);
}
foreach (['GMT', 'gmt', 'Gmt', 'UTC', 'UT', 'Etc/GMT'] as $prefix) {
    foreach (['+', '-', '', '±'] as $sign) {
        foreach (['0', '5', '05', '005', '0530', '530', '05300', '053015', '0530150', '9', '12', '23', '24', '99', '2359', '2360', '235959', '235960', '240000', '0000', '000000', '000001',
            '5:00', '5:0', '5:000', '05:30', '05:30:15', '5:30:5', '23:59', '23:60', '00:00', '00:00:00', '00:00:59', '00:00:60', '12:3', '12:345', '1:', ':30', '1::30', '05:30:', 'a', '1a', ' 1', '1 ', '١', '٠٥:٣٠'] as $offset) {
            $zones[] = $prefix.$sign.$offset;
        }
    }
}
foreach (['', 'GMT', 'gmt', 'GMT0', 'GMT+', 'GMT-', 'Etc/Unknown', 'Z', 'foobar', 'Buenos_Aires/America', 'Mayotte/Indian', 'Europe/Paris ', ' Europe/Paris', "Europe/Paris\0", 'Europe//Paris', 'Europe/Kiev', 'Europe/Kyiv', 'America/Argentina/Buenos_Aires', 'America/Buenos_Aires', 'Etc/UTC', 'Etc/GMT', 'UTC', 'Australia/ACT', 'Canada/Eastern', 'Asia/Ho_Chi_Minh', 'Antarctica/McMurdo', 'Pacific/Kiritimati', 'Arctic/Longyearbyen'] as $id) {
    $zones[] = $id;
}
$created = [];
foreach (array_values(array_unique($zones)) as $id) {
    $created[] = [$id, IntlTimeZone::createTimeZone($id)->getID()];
}

$locales = [];
foreach (ResourceBundle::getLocales('') as $locale) {
    $locales[] = $locale;
    $locales[] = str_replace('_', '-', $locale);
    $locales[] = strtoupper($locale);
    $locales[] = strtolower(str_replace('_', '-', $locale));
    $locales[] = $locale.'.utf8';
    $locales[] = $locale.'.UTF-8@calendar=gregorian';
    $locales[] = $locale.'@Collation=phonebook;CALENDAR=Japanese';
}
$languages = ['en', 'EN', 'fil', 'eng', 'tgl', 'und', 'root', 'x', 'a', 'abcdefgh', 'abcdefghi', 'abcdefghij', 'abcdefghijk', 'abcdefghijkl', '123', 'en us', 'é', ''];
$second = ['', 'Latn', 'LATN', 'latn', 'US', 'us', 'USA', 'usa', 'ABC', 'ab1', '1a', '419', '12', '1', 'u', 'x', 'posix', 'rozaj', 'abcdefgh', 'a1b2', ''];
$third = ['', 'US', 'POSIX', 'x', 'foo_bar', '1996', ''];
foreach ($languages as $language) {
    foreach ($second as $b) {
        foreach ($third as $c) {
            foreach (['_', '-'] as $sep) {
                $locale = $language;
                if ('' !== $b || '' !== $c) {
                    $locale .= $sep.$b;
                }
                if ('' !== $c) {
                    $locale .= $sep.$c;
                }
                $locales[] = $locale;
            }
        }
    }
}
foreach (['en_', 'en-', '-en', '_US', '__US', 'en__US', 'en___US', 'en____', 'en_US_', 'en_US__', 'en_US__X', 'en_US_X_', 'en-US-', 'en_Latn_', 'en_Latn__POSIX',
    'en.utf8', 'en_US.', 'en_US..x', 'en.UTF-8@x=y', 'en_US@', 'en_US@a', 'en_US@a=', 'en_US@=b', 'en_US@a=b;', 'en_US@a=b;a=c', 'en_US@ a = b', 'en@c=d;a=b', 'en_US@A=b;B=c', 'en_US@a=B', 'fr_FR.utf8@euro',
    'C', 'POSIX', 'c', 'i-klingon', 'x-foo', 'en-x', 'en-u', 'en-x-', 'en-GB-x-foo', 'en_GB_x_foo', 'en-u-nu-thai', 'en-us-u-ca-gregory', 'sl-rozaj-biske', 'de-DE-1996', 'en,US',
    str_repeat('a', 156), str_repeat('a', 157), 'en_'.str_repeat('B', 100), 'en_'.str_repeat('B', 152), 'en_'.str_repeat('B', 153), 'en_'.str_repeat('B', 160),
    'fil_PH', 'tl_PH', 'zh_Hans', 'pt_PT', 'baz', 'foobar', 'es-AR', 'fr_FR.utf8', 'en-US', 'en_US', 'pt', 'en', 'zh_Hans_CN', 'sr_Latn_RS'] as $locale) {
    $locales[] = $locale;
}
$canonicalized = [];
foreach (array_values(array_unique($locales)) as $locale) {
    if ('' === $locale) {
        continue;
    }
    $canonicalized[] = [$locale, Locale::canonicalize($locale)];
}

echo json_encode([
    'icu' => INTL_ICU_VERSION,
    'tz_data' => IntlTimeZone::getTZDataVersion(),
    'time_zone_ids' => $ids,
    'create_time_zone' => $created,
    'canonicalize' => $canonicalized,
], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
