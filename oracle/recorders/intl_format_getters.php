<?php
// The getters and setters of ext/intl's NumberFormatter and
// IntlDateFormatter, and IntlCalendar, on ICU 78.3 (the php-icu78
// service), for crates/php2rs-compatibility-tools/tests/intl_format/data/getters.json (scripts/record.sh
// intl-getters). They are what twig/intl-extra reads from and writes to
// its prototype formatters (`new IntlExtension($dateFormatterPrototype,
// $numberFormatterPrototype)`).
//
// - number: per sample locale and style, after a sequence of
//   setAttribute() calls (none, each recorded attribute value alone, some
//   pairs), getAttribute() of 0 ... 20, getTextAttribute() of 0 ... 8,
//   getSymbol() of 0 ... 17, and what format() and formatCurrency() write;
// - text: setTextAttribute() of each text attribute with sample values
//   (alone, and the four affixes together), its result, the getters and
//   the formats;
// - symbols: setSymbol() of each symbol with sample values, its result,
//   the getters and the formats;
// - calendars: per locale ICU ships and some probes, what
//   IntlCalendar::createInstance('UTC', $locale) reports (type, valid and
//   actual locale, first day of the week, minimal days), and what an
//   IntlDateFormatter of the locale reports (getLocale() with NONE/NONE
//   and MEDIUM/MEDIUM, its calendar object's);
// - calendar_setters: setFirstDayOfWeek() and setMinimalDaysInFirstWeek()
//   with good and bad values;
// - weeks: the week fields formatted with a Gregorian calendar object of
//   each first day and minimal days, around two new years;
// - formatters: IntlDateFormatter with a calendar object, setCalendar(),
//   their getters;
// - gregorian_keyword: the locales whose style patterns differ with
//   `@calendar=gregorian`, and getLocale() with the keyword;
// - approximately: per locale ICU ships, what "~" in a positive prefix
//   set as text and in a pattern formats to (ICU's approximately sign:
//   AffixUtils::escape() does not quote it).
//
// Floats are written with their fraction (JSON_PRESERVE_ZERO_FRACTION);
// false (a call failing) as false; an exception as {"throws": [class,
// message]}.

ini_set('display_errors', 'stderr');
ini_set('intl.use_exceptions', '0');
Locale::setDefault('en_US');
date_default_timezone_set('UTC');

function attempt(callable $f): mixed
{
    try {
        return $f();
    } catch (\Throwable $e) {
        return ['throws' => [$e::class, $e->getMessage()]];
    }
}

function getters(NumberFormatter $f): array
{
    $a = [];
    for ($i = 0; $i <= 20; ++$i) {
        $a[] = $f->getAttribute($i);
    }
    $t = [];
    for ($i = 0; $i <= 8; ++$i) {
        $t[] = $f->getTextAttribute($i);
    }
    $s = [];
    for ($i = 0; $i <= 17; ++$i) {
        $s[] = $f->getSymbol($i);
    }

    return ['attributes' => $a, 'text' => $t, 'symbols' => $s];
}

const NUMBERS = [0, 12.3456, -1234.5678, 1234567.891, -0.005, 7];

function outputs(NumberFormatter $f): array
{
    $out = [];
    foreach (NUMBERS as $n) {
        $out[] = $f->format($n);
    }
    $out[] = $f->format(INF);
    $out[] = $f->format(NAN);
    $out[] = $f->formatCurrency(-1234.5, 'USD');
    $out[] = $f->formatCurrency(1234.5, 'JPY');

    return $out;
}

$out = ['icu' => INTL_ICU_VERSION, 'numbers' => NUMBERS, 'number' => [], 'text' => [], 'symbols' => [], 'calendars' => [], 'calendar_setters' => [], 'weeks' => [], 'formatters' => [], 'gregorian_keyword' => [], 'approximately' => []];

$styles = ['decimal' => NumberFormatter::DECIMAL, 'percent' => NumberFormatter::PERCENT, 'currency' => NumberFormatter::CURRENCY];
$attributes = [
    NumberFormatter::GROUPING_USED => [0, 1],
    NumberFormatter::DECIMAL_ALWAYS_SHOWN => [0, 1],
    NumberFormatter::MAX_INTEGER_DIGITS => [0, 1, 3, 10],
    NumberFormatter::MIN_INTEGER_DIGITS => [0, 1, 3, 10],
    NumberFormatter::INTEGER_DIGITS => [0, 2, 5],
    NumberFormatter::MAX_FRACTION_DIGITS => [0, 1, 2, 5, 20],
    NumberFormatter::MIN_FRACTION_DIGITS => [0, 1, 2, 5],
    NumberFormatter::FRACTION_DIGITS => [0, 1, 2, 4],
    NumberFormatter::MULTIPLIER => [1, 2, 100, -1, 0],
    NumberFormatter::GROUPING_SIZE => [0, 1, 2, 4],
    NumberFormatter::ROUNDING_MODE => [0, 1, 2, 3, 4, 5, 6],
    NumberFormatter::ROUNDING_INCREMENT => [0, 0.05, 0.5, 5, 1],
    NumberFormatter::FORMAT_WIDTH => [0, 5, 12],
    NumberFormatter::PADDING_POSITION => [0, 1, 2, 3],
    NumberFormatter::SECONDARY_GROUPING_SIZE => [0, 2, 4],
    NumberFormatter::SIGNIFICANT_DIGITS_USED => [0, 1],
    NumberFormatter::MIN_SIGNIFICANT_DIGITS => [0, 1, 3, 6],
    NumberFormatter::MAX_SIGNIFICANT_DIGITS => [0, 1, 3, 6],
    NumberFormatter::LENIENT_PARSE => [0, 1],
];
$sequences = [[]];
foreach ($attributes as $attribute => $values) {
    foreach ($values as $v) {
        $sequences[] = [[$attribute, $v]];
    }
}
$sequences[] = [[NumberFormatter::SIGNIFICANT_DIGITS_USED, 1], [NumberFormatter::MAX_SIGNIFICANT_DIGITS, 3]];
$sequences[] = [[NumberFormatter::SIGNIFICANT_DIGITS_USED, 1], [NumberFormatter::SIGNIFICANT_DIGITS_USED, 0]];
$sequences[] = [[NumberFormatter::MIN_SIGNIFICANT_DIGITS, 2], [NumberFormatter::SIGNIFICANT_DIGITS_USED, 0]];
$sequences[] = [[NumberFormatter::ROUNDING_INCREMENT, 0.05], [NumberFormatter::MAX_FRACTION_DIGITS, 1]];
$sequences[] = [[NumberFormatter::FORMAT_WIDTH, 10], [NumberFormatter::PADDING_POSITION, 2]];
$sequences[] = [[NumberFormatter::MIN_INTEGER_DIGITS, 0], [NumberFormatter::MAX_FRACTION_DIGITS, 0]];
$sequences[] = [[NumberFormatter::MAX_INTEGER_DIGITS, 2], [NumberFormatter::MIN_INTEGER_DIGITS, 5]];
$sequences[] = [[NumberFormatter::MIN_FRACTION_DIGITS, 4], [NumberFormatter::MAX_FRACTION_DIGITS, 2]];
$sequences[] = [[NumberFormatter::FORMAT_WIDTH, -1]];
$sequences[] = [[NumberFormatter::MIN_SIGNIFICANT_DIGITS, -1]];
$sequences[] = [[NumberFormatter::SECONDARY_GROUPING_SIZE, -1]];
$sequences[] = [[NumberFormatter::GROUPING_SIZE, -1]];
$sequences[] = [[NumberFormatter::MULTIPLIER, 1000]];
$sequences[] = [[NumberFormatter::MULTIPLIER, 7], [NumberFormatter::MULTIPLIER, 1]];

foreach (['en', 'fr', 'de_CH', 'hi', 'ar', 'ja', 'en_IN', 'pt_BR'] as $l) {
    foreach ($styles as $sname => $style) {
        foreach ($sequences as $sequence) {
            $f = new NumberFormatter($l, $style);
            $set = [];
            foreach ($sequence as [$attribute, $v]) {
                $set[] = $f->setAttribute($attribute, $v);
            }
            $out['number'][] = ['locale' => $l, 'style' => $sname, 'sequence' => $sequence, 'set' => $set] + getters($f) + ['out' => outputs($f)];
        }
    }
}

$textValues = ['', '++', '¤', '¤¤', '%', "'x'", 'abc', 'EUR', 'usd', 'X', '‰', '-', 'XYZ', 'eu'];
foreach (['en', 'fr', 'de_CH', 'ar'] as $l) {
    foreach ($styles as $sname => $style) {
        for ($attribute = 0; $attribute <= 7; ++$attribute) {
            foreach ($textValues as $v) {
                $f = new NumberFormatter($l, $style);
                $set = $f->setTextAttribute($attribute, $v);
                $out['text'][] = ['locale' => $l, 'style' => $sname, 'sequence' => [[$attribute, $v]], 'set' => [$set]] + getters($f) + ['out' => outputs($f)];
            }
        }
        foreach ([['', '', '-', ''], ['++', '', '-', ''], ['<', '>', '(', ')'], ['¤', '', '-¤', ''], ['', ' %', '-', ' %']] as $affixes) {
            $f = new NumberFormatter($l, $style);
            $sequence = [];
            $set = [];
            foreach ($affixes as $attribute => $v) {
                $sequence[] = [$attribute, $v];
                $set[] = $f->setTextAttribute($attribute, $v);
            }
            $out['text'][] = ['locale' => $l, 'style' => $sname, 'sequence' => $sequence, 'set' => $set] + getters($f) + ['out' => outputs($f)];
        }
    }
}

$symbolValues = [',', '.', 'x', '٠', '', 'ab', '0', '1', '€', 'EUR'];
foreach (['en', 'fr', 'ar'] as $l) {
    foreach ($styles as $sname => $style) {
        for ($symbol = 0; $symbol <= 17; ++$symbol) {
            foreach ($symbolValues as $v) {
                $f = new NumberFormatter($l, $style);
                $set = $f->setSymbol($symbol, $v);
                $out['symbols'][] = ['locale' => $l, 'style' => $sname, 'symbol' => $symbol, 'value' => $v, 'set' => $set] + getters($f) + ['out' => outputs($f)];
            }
        }
    }
}

$probes = ['en_US@calendar=gregorian', 'en_US@calendar=hebrew', 'en_US@calendar=buddhist', 'th_TH', 'th_TH@calendar=gregorian', 'ja_JP@calendar=japanese', 'fr_FR', 'xx', 'xx_YY', 'de_CH@currency=EUR', 'en_US_POSIX', 'zh_TW', 'sr_Latn_RS', 'fr_XX', 'en@numbers=arab', 'iw_IL', 'no', 'C', ''];
foreach (array_merge(ResourceBundle::getLocales(''), $probes) as $l) {
    $c = IntlCalendar::createInstance('UTC', $l);
    $row = ['locale' => $l, 'calendar' => $c ? [$c->getType(), $c->getLocale(Locale::VALID_LOCALE), $c->getLocale(Locale::ACTUAL_LOCALE), $c->getFirstDayOfWeek(), $c->getMinimalDaysInFirstWeek()] : false];
    $row['formatter'] = attempt(function () use ($l) {
        $d = new IntlDateFormatter($l, IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'UTC', IntlDateFormatter::GREGORIAN);
        $m = new IntlDateFormatter($l, IntlDateFormatter::MEDIUM, IntlDateFormatter::MEDIUM, 'UTC', IntlDateFormatter::GREGORIAN);
        $o = $d->getCalendarObject();

        return [$d->getLocale(), $d->getLocale(Locale::VALID_LOCALE), $m->getLocale(), $m->getLocale(Locale::VALID_LOCALE), $o->getType(), $o->getLocale(Locale::VALID_LOCALE), $o->getLocale(Locale::ACTUAL_LOCALE), $o->getFirstDayOfWeek(), $o->getMinimalDaysInFirstWeek(), $m->getCalendarObject()->getLocale(Locale::VALID_LOCALE)];
    });
    $out['calendars'][] = $row;
}

foreach ([0, 1, 2, 4, 7, 8, -1] as $v) {
    $c = IntlCalendar::createInstance('UTC', 'en_US');
    $a = attempt(fn () => $c->setFirstDayOfWeek($v));
    $b = attempt(fn () => $c->setMinimalDaysInFirstWeek($v));
    $out['calendar_setters'][] = ['value' => $v, 'first' => [$a, $c->getFirstDayOfWeek()], 'minimal' => [$b, $c->getMinimalDaysInFirstWeek()]];
}

$days = [];
foreach (['2020-12-24', '2019-12-25', '2015-12-24', '2026-12-24'] as $start) {
    for ($i = 0; $i < 16; ++$i) {
        $days[] = (new DateTimeImmutable($start.' 12:00:00', new DateTimeZone('UTC')))->modify("+$i day");
    }
}
$out['week_days'] = array_map(fn ($d) => $d->format('Y-m-d'), $days);
for ($first = 1; $first <= 7; ++$first) {
    for ($min = 1; $min <= 7; ++$min) {
        $c = IntlCalendar::createInstance('UTC', 'en_US@calendar=gregorian');
        $c->setFirstDayOfWeek($first);
        $c->setMinimalDaysInFirstWeek($min);
        $d = new IntlDateFormatter('fr_FR', IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'UTC', $c, "Y-ww W e c w YYYY");
        $row = [];
        foreach ($days as $day) {
            $row[] = $d->format($day);
        }
        $out['weeks'][] = ['first' => $first, 'minimal' => $min, 'out' => $row];
    }
}

$date = new DateTimeImmutable('2020-02-20 13:37:00', new DateTimeZone('UTC'));
$described = function (IntlDateFormatter $d) use ($date): array {
    $o = $d->getCalendarObject();

    return [
        'calendar' => $d->getCalendar(),
        'object' => $o ? [$o->getType(), $o->getLocale(Locale::VALID_LOCALE), $o->getFirstDayOfWeek(), $o->getMinimalDaysInFirstWeek(), $o->getTimeZone()->getID()] : $o,
        'locale' => $d->getLocale(),
        'pattern' => $d->getPattern(),
        'zone' => $d->getTimeZoneId(),
        'out' => $d->format($date),
    ];
};
foreach (['en_US@calendar=gregorian', 'en_US@calendar=hebrew', 'fr_FR', 'th_TH', 'ja_JP@calendar=japanese', 'de_DE@calendar=gregorian'] as $calLocale) {
    foreach (['UTC', 'Asia/Tokyo', null] as $zone) {
        foreach ([[IntlDateFormatter::NONE, IntlDateFormatter::NONE, null], [IntlDateFormatter::MEDIUM, IntlDateFormatter::SHORT, null], [IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'yyyy-MM-dd HH:mm Y-ww']] as [$dt, $tt, $pattern]) {
            $out['formatters'][] = ['calendar' => $calLocale, 'zone' => $zone, 'types' => [$dt, $tt], 'pattern' => $pattern, 'result' => attempt(function () use ($calLocale, $zone, $dt, $tt, $pattern, $described) {
                $c = IntlCalendar::createInstance('America/New_York', $calLocale);

                return $described(new IntlDateFormatter('en_GB', $dt, $tt, $zone, $c, $pattern));
            })];
        }
    }
}
foreach ([IntlDateFormatter::GREGORIAN, IntlDateFormatter::TRADITIONAL, 5, -1, 'en_US@calendar=gregorian', 'de_DE', 'en_US@calendar=hebrew'] as $calendar) {
    $row = attempt(function () use ($calendar, $described) {
        $d = new IntlDateFormatter('en_US', IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'Europe/Paris', IntlDateFormatter::GREGORIAN, 'yyyy-MM-dd HH:mm Y-ww');
        $arg = \is_string($calendar) ? IntlCalendar::createInstance('Asia/Tokyo', $calendar) : $calendar;
        $set = $d->setCalendar($arg);

        return ['set' => $set] + $described($d);
    });
    $out['formatters'][] = ['set_calendar' => $calendar, 'result' => $row];
}

$types = [IntlDateFormatter::NONE, IntlDateFormatter::FULL, IntlDateFormatter::LONG, IntlDateFormatter::MEDIUM, IntlDateFormatter::SHORT];
foreach (ResourceBundle::getLocales('') as $l) {
    $differs = [];
    $locale = null;
    foreach ($types as $dt) {
        foreach ($types as $tt) {
            $plain = new IntlDateFormatter($l, $dt, $tt, 'UTC', IntlDateFormatter::GREGORIAN);
            $keyword = new IntlDateFormatter($l.'@calendar=gregorian', $dt, $tt, 'UTC', IntlDateFormatter::GREGORIAN);
            if ($plain->getPattern() !== $keyword->getPattern()) {
                $differs[] = [$dt, $tt, $keyword->getPattern()];
            }
            if (IntlDateFormatter::MEDIUM === $dt && IntlDateFormatter::MEDIUM === $tt) {
                $locale = $keyword->getLocale();
            }
        }
    }
    $out['gregorian_keyword'][] = ['locale' => $l, 'keyword_locale' => $locale, 'differs' => $differs];
}

foreach (ResourceBundle::getLocales('') as $l) {
    $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
    $f->setTextAttribute(NumberFormatter::POSITIVE_PREFIX, 'a~');
    $literal = $f->format(1);
    $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
    $f->setPattern("'a'~0");
    $out['approximately'][] = ['locale' => $l, 'literal' => $literal, 'pattern' => $f->format(1)];
}

echo json_encode($out, JSON_PRESERVE_ZERO_FRACTION | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
