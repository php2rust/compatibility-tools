<?php
// IntlDateFormatter::format() and parse() with the Republic of China
// calendar (IntlCalendar::createInstance(null, 'zh_TW@calendar=roc'), as
// symfony/form's DateTypeTest makes it), on ICU 78.3
// (crates/php2rs-compatibility-tools/tests/intl_format/data/date_roc.json,
// scripts/record.sh intl-format-date-roc, the php-icu78 service).
//
// "format": a locale, a calendar locale, a zone and a pattern, with what
// format() writes for each instant of "instants" (false where it fails).
// "parse": the same, with what parse() of a non-lenient formatter gives
// for each text (the timestamp, or false) and the position it stopped at.

ini_set('display_errors', 'stderr');
ini_set('serialize_precision', '-1');
Locale::setDefault('en');
date_default_timezone_set('UTC');

$instants = [];
foreach (['2024-03-31 00:00:00', '2024-03-31 23:59:59', '1912-01-01 00:00:00', '1911-12-31 23:59:59', '1911-01-01 12:00:00',
    '1900-06-15 08:00:00', '1800-02-28 00:00:00', '1600-01-01 00:00:00', '1583-01-01 00:00:00', '1970-01-01 00:00:00',
    '2000-02-29 13:14:15', '2010-12-31 23:00:00', '2011-01-01 00:00:00', '2099-12-31 23:59:59', '9999-12-31 00:00:00',
    '2023-01-01 00:00:00', '2021-01-03 00:00:00'] as $text) {
    $instants[] = (new DateTimeImmutable($text, new DateTimeZone('UTC')))->getTimestamp();
}

$formatPatterns = ['y-MM-dd', 'yyyy-MM-dd', 'yy-MM-dd', 'y', 'yyyyy', 'u', 'MMM d, y', 'd MMMM y', 'y-MM-dd HH:mm:ss',
    'EEEE d', 'D', 'w', 'Y', "Y-'W'ww", 'G y'];
$parsePatterns = ['y-MM-dd', 'yyyy-MM-dd', 'y-M-d', 'MM-dd', 'y', 'y-MM-dd HH:mm', 'yy-MM-dd', 'u-MM-dd'];
$texts = ['113-03-31', '0113-03-31', '1-01-01', '0-01-01', '-1-01-01', '113-02-30', '113-13-01', '100-01-01',
    '89-12-31', '113-3-31', '03-31', '113', '113-03-31 10:20', '13-03-31', '2024-03-31', '7000-01-01', 'abc', '113-03'];

$format = [];
$parse = [];
foreach (['en', 'zh_TW', 'fr'] as $locale) {
    foreach (['zh_TW@calendar=roc', 'en@calendar=roc'] as $calendarLocale) {
        foreach (['UTC', 'Asia/Taipei', 'America/New_York'] as $zone) {
            $calendar = IntlCalendar::createInstance($zone, $calendarLocale);
            foreach ($formatPatterns as $pattern) {
                $f = new IntlDateFormatter($locale, IntlDateFormatter::FULL, IntlDateFormatter::FULL, $zone, clone $calendar, $pattern);
                $out = [];
                foreach ($instants as $ts) {
                    $out[] = $f->format($ts);
                }
                $format[] = ['locale' => $locale, 'calendar' => $calendarLocale, 'zone' => $zone, 'pattern' => $pattern, 'out' => $out];
            }
            foreach ($parsePatterns as $pattern) {
                $f = new IntlDateFormatter($locale, IntlDateFormatter::FULL, IntlDateFormatter::FULL, $zone, clone $calendar, $pattern);
                $f->setLenient(false);
                $out = [];
                foreach ($texts as $text) {
                    $position = 0;
                    $result = $f->parse($text, $position);
                    $out[] = [$result, $position];
                }
                $parse[] = ['locale' => $locale, 'calendar' => $calendarLocale, 'zone' => $zone, 'pattern' => $pattern, 'out' => $out];
            }
        }
    }
}

echo json_encode(['icu' => INTL_ICU_VERSION, 'instants' => $instants, 'texts' => $texts, 'format' => $format, 'parse' => $parse], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
