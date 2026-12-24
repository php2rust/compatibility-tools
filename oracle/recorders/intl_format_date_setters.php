<?php
// IntlDateFormatter's setters as symfony/form's DateType calls them, on
// ICU 78.3 (crates/php2rs-compatibility-tools/tests/intl_format/data/date_setters.json,
// scripts/record.sh intl-format-date-setters, the php-icu78 service):
// setPattern(), setTimeZone(), setLenient()/isLenient() and parse()
// without an offset, each followed by what the formatter then writes and
// reports.
//
// Each step is [method, arguments, return value, getPattern(),
// getTimeZoneId(), isLenient(), format(1265169906), getErrorCode()].

ini_set('display_errors', 'stderr');
ini_set('serialize_precision', '-1');
Locale::setDefault('en_US');
date_default_timezone_set('Europe/Paris');

function value($v)
{
    return is_float($v) ? ['f', var_export($v, true)] : $v;
}

$steps = [
    ['setPattern', ['dd.MM.yyyy']],
    ['setPattern', ['yyyy']],
    ['setPattern', ["d 'de' MMMM 'de' y"]],
    ['setTimeZone', ['UTC']],
    ['setTimeZone', ['America/New_York']],
    ['setTimeZone', [null]],
    ['setTimeZone', ['Asia/Tokyo']],
    ['setLenient', [true]],
    ['setLenient', [false]],
    ['parse', ['03.02.2010']],
    ['parse', ['2010']],
    ['parse', ['foo']],
    ['setPattern', ['MMM d, y']],
    ['parse', ['Feb 3, 2010']],
    ['setTimeZone', ['UTC']],
    ['parse', ['Feb 3, 2010']],
    ['parse', ['Feb 3']],
];

$cases = [];
foreach (['en_US', 'de_DE', 'fr', 'ja'] as $locale) {
    foreach ([IntlDateFormatter::MEDIUM, IntlDateFormatter::LONG] as $type) {
        $f = new IntlDateFormatter($locale, $type, IntlDateFormatter::NONE, 'America/Sao_Paulo', IntlDateFormatter::GREGORIAN);
        $out = [];
        foreach ($steps as [$method, $args]) {
            $r = $f->$method(...$args);
            $out[] = [$method, $args, value($r), $f->getPattern(), $f->getTimeZoneId(), $f->isLenient(), $f->format(1265169906), $f->getErrorCode()];
        }
        $cases[] = ['locale' => $locale, 'date' => $type, 'steps' => $out];
    }
}

echo json_encode(['icu' => INTL_ICU_VERSION, 'cases' => $cases], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
