<?php
// Zone abbreviations and DateTimeZone::getTransitions(), for
// crates/php2rs-compatibility-tools/tests/date/data/zones.json (scripts/record.sh
// date-zones), which also writes the crate's data/abbreviations.tsv:
//
// - abbreviations: for every key of DateTimeZone::listAbbreviations(),
//   new DateTimeZone($key) and new DateTimeZone(strtoupper($key)) (name,
//   timezone_type, and a date in it: getOffset(), format('I T e P'));
// - parse: new DateTimeImmutable('2026-05-14 09:00 '.$abbr) for the
//   abbreviations of two letters or more, upper and lower case, with
//   UTC as the default zone, and some offsets after a time (with
//   seconds too);
// - from_format: createFromFormat('Y-m-d H:i T', ...) with the same
//   abbreviations;
// - transitions: getTransitions($begin, $end) for some zones and ranges.
//
// Exceptions are written as {"class", "message"}; false as false.

ini_set('display_errors', 'stderr');
date_default_timezone_set('UTC');

function thrown(Throwable $e): array
{
    return ['class' => $e::class, 'message' => $e->getMessage()];
}

function attempt(callable $f): mixed
{
    try {
        return $f();
    } catch (Throwable $e) {
        return thrown($e);
    }
}

function describe(DateTimeImmutable $d): array
{
    $zone = $d->getTimezone();

    return [
        'timestamp' => $d->getTimestamp(),
        'offset' => $d->getOffset(),
        'format' => $d->format('Y-m-d H:i:s I T e P'),
        'name' => $zone->getName(),
        'type' => ((array) $zone)['timezone_type'],
    ];
}

$keys = array_keys(DateTimeZone::listAbbreviations());

$abbreviations = [];
foreach ($keys as $key) {
    foreach (array_unique([$key, strtoupper($key)]) as $text) {
        $abbreviations[] = [
            'key' => $key,
            'text' => $text,
            'zone' => attempt(function () use ($text) {
                $zone = new DateTimeZone($text);

                return [
                    'name' => $zone->getName(),
                    'type' => ((array) $zone)['timezone_type'],
                    'winter' => describe(new DateTimeImmutable('2026-01-14 09:00', $zone)),
                    'summer' => describe(new DateTimeImmutable('2026-07-14 09:00', $zone)),
                ];
            }),
        ];
    }
}

$parse = [];
// Offsets after a time, with and without seconds.
foreach (['+01:23:45', '-04:30:15', '+00:00:01', '+13:59:59', '+01:23:60', '+01:23:4', '+012345', '+01:2345', '+1:23:45', '+05:30', '-0400'] as $offset) {
    $text = '2026-05-14T09:00:00'.$offset;
    $parse[] = ['text' => $text, 'result' => attempt(fn () => describe(new DateTimeImmutable($text)))];
}
$fromFormat = [];
foreach ($keys as $key) {
    if (strlen($key) < 2) {
        continue;
    }
    foreach ([strtoupper($key), $key] as $abbr) {
        $text = '2026-05-14 09:00 '.$abbr;
        $parse[] = ['text' => $text, 'result' => attempt(fn () => describe(new DateTimeImmutable($text)))];
        $parse[] = ['text' => '2026-05-14T09:00:00 '.$abbr, 'result' => attempt(fn () => describe(new DateTimeImmutable('2026-05-14T09:00:00 '.$abbr)))];
        $fromFormat[] = [
            'format' => 'Y-m-d H:i T',
            'text' => $text,
            'result' => attempt(function () use ($text) {
                $d = DateTimeImmutable::createFromFormat('Y-m-d H:i T', $text);

                return false === $d ? false : describe($d);
            }),
        ];
    }
}

$zones = [
    'Europe/Paris', 'Asia/Kolkata', 'America/New_York', 'UTC', 'Europe/London',
    'Australia/Lord_Howe', 'America/Sao_Paulo', 'Asia/Tehran', 'Pacific/Apia',
    'Africa/Casablanca', 'Europe/Dublin', 'Australia/Sydney', 'America/Santiago', 'Etc/GMT+5',
    'europe/paris', 'Asia/Tokyo',
];
$ranges = [
    [1778749200 - 63072000, 1778749200 + 63072000],
    [1700000000, 1800000000],
    [1711846800, 1729990800],
    [1711846799, 1729990801],
    [0, 100000000],
    [2208988800, 2272060800],
    [1800000000, 1700000000],
    [1711846800, 1711846800],
    [-2208988800, -2100000000],
];
$transitions = [];
foreach ($zones as $zone) {
    foreach ($ranges as [$begin, $end]) {
        $transitions[] = [
            'zone' => $zone,
            'begin' => $begin,
            'end' => $end,
            'result' => attempt(fn () => (new DateTimeZone($zone))->getTransitions($begin, $end)),
        ];
    }
}
foreach (['+02:00', '-04:30', 'EST', 'EDT', 'Z', 'GMT'] as $zone) {
    $transitions[] = [
        'zone' => $zone,
        'begin' => 1700000000,
        'end' => 1800000000,
        'result' => attempt(fn () => (new DateTimeZone($zone))->getTransitions(1700000000, 1800000000)),
    ];
}

echo json_encode([
    'version' => timezone_version_get(),
    'abbreviations' => $abbreviations,
    'parse' => $parse,
    'from_format' => $fromFormat,
    'transitions' => $transitions,
], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
