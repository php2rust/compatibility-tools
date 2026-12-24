<?php
// IntlDateFormatter::format() before 1582-10-15 with an
// IntlGregorianCalendar whose Gregorian change is -PHP_FLOAT_MAX (the
// proleptic Gregorian calendar, as symfony/form's
// DateTimeToLocalizedStringTransformer makes it), on ICU 78.3
// (crates/php2rs-compatibility-tools/tests/intl_format/data/date_proleptic.json,
// scripts/record.sh intl-format-date-proleptic, the php-icu78 service).
//
// Each case is a locale, a zone and a pattern, with what format() writes
// for each instant of "instants" (false where it fails).

ini_set('display_errors', 'stderr');
ini_set('serialize_precision', '-1');
Locale::setDefault('en_US');
date_default_timezone_set('UTC');

$instants = [];
foreach (['1582-10-14 23:59:59', '1582-01-01 00:00:00', '1500-02-28 12:00:00', '1500-03-01 12:00:00', '1000-06-15 13:14:15', '0100-12-31 23:00:00', '0001-01-01 00:00:00', '0000-12-31 12:00:00', '0000-01-01 00:00:00', '-0001-07-04 06:30:00', '-1000-01-01 00:00:00', '1789-07-14 10:00:00', '1600-01-01 00:00:00'] as $text) {
    $instants[] = (new DateTimeImmutable($text, new DateTimeZone('UTC')))->getTimestamp();
}

$patterns = ['yyyy-MM-dd', 'y-MM-dd HH:mm:ss', 'd.M.yy', 'EEEE, d MMMM y G', 'GGGG y', 'MMM d, y', 'w Y', "Y-'W'ww e", 'D', 'F E', 'Q', 'u', 'HH:mm z', 'HH:mm zzzz', 'HH:mm Z', 'HH:mm ZZZZZ', 'HH:mm O', 'HH:mm VV'];

$cases = [];
foreach (['en_US', 'de_AT', 'fr', 'ja'] as $locale) {
    foreach (['UTC', 'Europe/Berlin', 'America/New_York', 'Asia/Tokyo'] as $zone) {
        foreach ($patterns as $pattern) {
            $calendar = new IntlGregorianCalendar(new DateTimeZone($zone), $locale);
            $calendar->setGregorianChange(-PHP_FLOAT_MAX);
            $f = new IntlDateFormatter($locale, IntlDateFormatter::FULL, IntlDateFormatter::FULL, new DateTimeZone($zone), $calendar, $pattern);
            $out = [];
            foreach ($instants as $ts) {
                $out[] = $f->format($ts);
            }
            $cases[] = ['locale' => $locale, 'zone' => $zone, 'pattern' => $pattern, 'out' => $out];
        }
    }
}

echo json_encode(['icu' => INTL_ICU_VERSION, 'instants' => $instants, 'cases' => $cases], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
