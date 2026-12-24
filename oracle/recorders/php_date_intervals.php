<?php
// What DateTimeImmutable::add(), sub() and diff() answer, for
// crates/php2rs-compatibility-tools/tests/date/data/intervals.json (scripts/record.sh date):
//
// - shift: $date->add($interval) and $date->sub($interval) for dates from
//   1906 to 2033 in identifier, offset and abbreviation zones, with
//   intervals of random ISO 8601 durations, some inverted and some with
//   microseconds (a fixed seed), plus dates next to DST changes;
// - diff: $a->diff($b) for random pairs of dates, in one zone or in two:
//   y, m, d, h, i, s, f (in microseconds), invert and days.
//
// Dates are written 'Y-m-d H:i:s.u P e T I'; exceptions as
// {"class", "message"}.

const F = 'Y-m-d H:i:s.u P e T I';

function attempt(callable $f): mixed
{
    try {
        return $f();
    } catch (Throwable $e) {
        return ['class' => $e::class, 'message' => $e->getMessage()];
    }
}

function date_at(int $ts, int $us, string $zone): DateTimeImmutable
{
    return (new DateTimeImmutable('@'.$ts))->setTimezone(new DateTimeZone($zone))->setMicrosecond($us);
}

mt_srand(20261211);
$out = ['shift' => [], 'diff' => []];

$zones = ['UTC', '+05:30', '-03:00', 'Z', 'Europe/Paris', 'America/New_York'];
$bases = [];
foreach ($zones as $zone) {
    for ($k = 0; $k < 60; ++$k) {
        $bases[] = [mt_rand(-2000000000, 2000000000), mt_rand(0, 1) ? 0 : mt_rand(0, 999999), $zone];
    }
}
// Next to DST changes: a day before the spring-forward gap and the
// fall-back fold in Paris and New York.
foreach ([[1459040400, 'Europe/Paris'], [1477787400, 'Europe/Paris'], [1457834400, 'America/New_York'], [1478410200, 'America/New_York']] as [$ts, $zone]) {
    $bases[] = [$ts - 86400, 0, $zone];
    $bases[] = [$ts - 3600, 0, $zone];
}

foreach ($bases as [$ts, $us, $zone]) {
    $date = date_at($ts, $us, $zone);
    for ($k = 0; $k < 6; ++$k) {
        $spec = 'P';
        foreach (['Y' => 30, 'M' => 40, 'D' => 70] as $unit => $max) {
            if (mt_rand(0, 1)) {
                $spec .= mt_rand(0, $max).$unit;
            }
        }
        $time = '';
        foreach (['H' => 50, 'M' => 200, 'S' => 100000] as $unit => $max) {
            if (mt_rand(0, 1)) {
                $time .= mt_rand(0, $max).$unit;
            }
        }
        if ('' !== $time) {
            $spec .= 'T'.$time;
        }
        if ('P' === $spec) {
            $spec = 'P1D';
        }
        $invert = 0 === mt_rand(0, 3);
        $f = 0 === mt_rand(0, 2) ? mt_rand(1, 999999) : 0;
        $interval = new DateInterval($spec);
        $interval->invert = (int) $invert;
        $interval->f = $f / 1e6;
        $out['shift'][] = ['timestamp' => $ts, 'microsecond' => $us, 'zone' => $zone, 'date' => $date->format(F),
            // the microseconds PHP keeps of the float $f (it truncates)
            'interval' => $spec, 'invert' => $invert, 'f' => (int) $interval->format('%f'),
            'add' => attempt(static fn () => $date->add($interval)->format(F)),
            'sub' => attempt(static fn () => $date->sub($interval)->format(F)),
        ];
    }
}

$pairs = [['UTC', 'UTC'], ['+05:30', '+05:30'], ['Z', 'Z'], ['Z', 'UTC'], ['+00:00', 'UTC'], ['+05:30', '-03:00'], ['-05:00', '-04:00'], ['+14:00', '-12:00'],
    ['UTC', 'Europe/Paris'], ['Europe/Paris', 'Europe/Paris'], ['America/New_York', 'America/New_York'],
    ['+05:30', 'Europe/Paris'], ['-03:00', 'America/New_York'], ['UTC', 'America/New_York'], ['Z', 'Australia/Lord_Howe'], ['+14:00', 'Europe/Zurich']];
foreach ($pairs as [$zoneA, $zoneB]) {
    for ($k = 0; $k < 150; ++$k) {
        $tsA = mt_rand(-2000000000, 2000000000);
        $tsB = $tsA + (0 === mt_rand(0, 3) ? mt_rand(-100000, 100000) : mt_rand(-200000000, 200000000));
        $usA = mt_rand(0, 1) ? 0 : mt_rand(0, 999999);
        $usB = mt_rand(0, 1) ? 0 : mt_rand(0, 999999);
        $a = date_at($tsA, $usA, $zoneA);
        $b = date_at($tsB, $usB, $zoneB);
        $out['diff'][] = ['a' => [$tsA, $usA, $zoneA], 'b' => [$tsB, $usB, $zoneB],
            'result' => attempt(static function () use ($a, $b) {
                $d = $a->diff($b);

                return [$d->y, $d->m, $d->d, $d->h, $d->i, $d->s, (int) round($d->f * 1e6), $d->invert, $d->days];
            }),
        ];
    }
}
// Two offsets around a DST change, as CalendarAlignedWindow's period
// strings give them.
$out['diff'][] = (static function () {
    $a = new DateTimeImmutable('2026-03-05T00:00:00-05:00');
    $b = new DateTimeImmutable('2026-04-05T00:00:00-04:00');
    $d = $a->diff($b);

    return ['a' => [$a->getTimestamp(), 0, '-05:00'], 'b' => [$b->getTimestamp(), 0, '-04:00'],
        'result' => [$d->y, $d->m, $d->d, $d->h, $d->i, $d->s, (int) round($d->f * 1e6), $d->invert, $d->days]];
})();
// Month ends, where the day count borrows the length of a month.
foreach ([['2023-01-31', '2023-03-01'], ['1992-12-31', '1997-03-01'], ['2024-01-31', '2024-03-01'], ['2023-03-31', '2023-02-28'],
    ['2020-02-29', '2021-02-28'], ['2021-02-28', '2020-02-29'], ['2023-05-31 23:00', '2023-07-01 01:00'], ['2023-07-01 01:00', '2023-05-31 23:00']] as [$x, $y]) {
    $a = new DateTimeImmutable($x, new DateTimeZone('UTC'));
    $b = new DateTimeImmutable($y, new DateTimeZone('UTC'));
    $d = $a->diff($b);
    $out['diff'][] = ['a' => [$a->getTimestamp(), 0, 'UTC'], 'b' => [$b->getTimestamp(), 0, 'UTC'],
        'result' => [$d->y, $d->m, $d->d, $d->h, $d->i, $d->s, (int) round($d->f * 1e6), $d->invert, $d->days]];
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
