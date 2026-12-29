<?php
// IntlDateFormatter's RELATIVE_* date types on ICU 78.3
// (crates/php2rs-compatibility-tools/tests/intl_format/data/date_relative.json,
// scripts/record.sh intl-format-date-relative, the php-icu78 service).
// The texts depend on the day they are formatted on, so every instant is
// a number of days from today and a time of day.
//
// `locales`: [locale, getPattern() of the 4 relative date types x (NONE
// and the 4 time types), the text of RELATIVE_SHORT for the days -5 to 5
// (null: the text of SHORT, in the locale's calendar), the text of tomorrow 15:04:05 UTC for each
// date type with a time type (null: no word for tomorrow)].
// `zones`: [locale, zone, days, time, text].
// `absolute`: [locale, date type, time type, calendar, text of the instant
// 1265169906].
// `numbers`: [numbering system, tomorrow 03:04 with it].
// `constructor`: [date type, time type, pattern, getPattern() or the
// exception's message, a text, getLocale(), isLenient()].
// `setters`: [method, arguments, return value, getPattern(),
// isLenient(), getErrorCode(), a text].

ini_set('display_errors', 'stderr');
Locale::setDefault('en_US');
date_default_timezone_set('UTC');

function at(int $days, string $time, string $zone): DateTimeImmutable
{
    return (new DateTimeImmutable('today', new DateTimeZone($zone)))->modify(sprintf('%+d days', $days))->modify($time);
}

$relative = [128, 129, 130, 131];
$out = ['icu' => INTL_ICU_VERSION, 'locales' => [], 'zones' => [], 'absolute' => [], 'numbers' => [], 'constructor' => [], 'setters' => []];
foreach (ResourceBundle::getLocales('') as $locale) {
    $patterns = $texts = [];
    $short = new IntlDateFormatter($locale, 3, -1, 'UTC', IntlDateFormatter::TRADITIONAL);
    $formatter = new IntlDateFormatter($locale, 131, -1, 'UTC');
    $days = array_map(function ($day) use ($short, $formatter) {
        $text = $formatter->format(at($day, '12:00', 'UTC'));

        return $text === $short->format(at($day, '12:00', 'UTC')) ? null : $text;
    }, range(-5, 5));
    foreach ($relative as $index => $type) {
        foreach ([-1, 0, 1, 2, 3] as $time) {
            $patterns[] = (new IntlDateFormatter($locale, $type, $time, 'UTC'))->getPattern();
        }
        $texts[] = $days[6] === null ? null : (new IntlDateFormatter($locale, $type, $index, 'UTC'))->format(at(1, '15:04:05', 'UTC'));
    }
    $out['locales'][] = [$locale, $patterns, $days, $texts];
}
foreach (['en', 'de_AT', 'ja@numbers=fullwide', 'fa'] as $locale) {
    foreach (['UTC', 'Pacific/Kiritimati', 'Pacific/Pago_Pago', 'America/New_York'] as $zone) {
        $formatter = new IntlDateFormatter($locale, 130, 3, $zone);
        foreach ([[-1, '00:00'], [-1, '23:59:59'], [0, '00:00'], [0, '23:59:59'], [1, '00:00'], [1, '23:59']] as [$days, $time]) {
            $out['zones'][] = [$locale, $zone, $days, $time, $formatter->format(at($days, $time, $zone))];
        }
    }
}
foreach (['en', 'de_AT', 'zh_TW', 'ka', 'pt_PT', 'fa', 'th'] as $locale) {
    foreach ([null, 0, 'zh_TW@calendar=roc'] as $calendar) {
        foreach ($relative as $index => $type) {
            foreach ([-1, $index] as $time) {
                $object = is_string($calendar) ? IntlCalendar::createInstance('UTC', $calendar) : $calendar;
                $f = new IntlDateFormatter($locale, $type, $time, 'UTC', $object);
                $out['absolute'][] = [$locale, $type, $time, $calendar, $f->format(1265169906)];
            }
        }
    }
}
$systems = array_map(fn ($line) => explode("\t", $line)[0], file(__DIR__.'/../../crates/php2rs-compatibility-tools/data/intl_format/numbering_systems.tsv', FILE_IGNORE_NEW_LINES));
foreach ([...$systems, 'jpan', 'hebr', 'roman', 'native', 'traditional', 'finance'] as $system) {
    $out['numbers'][] = [$system, (new IntlDateFormatter("ja@numbers=$system", 130, 3, 'UTC'))->format(at(1, '03:04', 'UTC'))];
}
foreach ([-1, 0, 128, 131, 132, 127, -2] as $date) {
    foreach ([-1, 3, 128, 131, 132, -2] as $time) {
        foreach ([null, 'HH'] as $pattern) {
            try {
                $f = new IntlDateFormatter('en', $date, $time, 'UTC', null, $pattern);
                $text = $time === -2 || $date >= 128 || $pattern ? $f->format(at(0, '15:04:05', 'UTC')) : null;
                $case = [$f->getPattern(), $text, $f->getLocale(), $f->isLenient()];
            } catch (Throwable $e) {
                $case = [$e->getMessage()];
            }
            $out['constructor'][] = [$date, $time, $pattern, ...$case];
        }
    }
}
$f = new IntlDateFormatter('en', 131, 3, 'UTC');
foreach ([
    ['setPattern', ['yyyy']], ['setLenient', [true]], ['setTimeZone', ['Asia/Tokyo']], ['setCalendar', [0]],
    ['setTimeZone', ['UTC']], ['setLenient', [false]], ['setPattern', ["'"]],
] as [$method, $args]) {
    $r = $f->$method(...$args);
    $out['setters'][] = [$method, $args, $r, $f->getPattern(), $f->isLenient(), $f->getErrorCode(), $f->format(at(0, '03:04', 'UTC'))];
}

echo json_encode($out, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
