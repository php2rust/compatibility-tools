<?php
// A local time in the gap at the start of daylight saving time: what the
// setters keep of it and what other methods make of it; and the zones whose
// rules have a negative daylight saving time. For
// crates/php2rs-compatibility-tools/tests/date/data/gap.json
// (scripts/record.sh date-gap):
// - gaps: a zone, the time and the date set, and the answer of each method
//   for each way to set them;
// - flags: format('T I') of an instant in a zone;
// - transitions: getTransitions() of those zones.
const F = 'Y-m-d H:i:s.u P T I U';

$interval = static fn (string $text) => new DateInterval($text);
$operations = [
    'none' => static fn ($d) => $d,
    'P0D' => fn ($d) => $d->add($interval('P0D')),
    'P1D' => fn ($d) => $d->add($interval('P1D')),
    'PT1H' => fn ($d) => $d->add($interval('PT1H')),
    'P1DT1H' => fn ($d) => $d->add($interval('P1DT1H')),
    'P1M' => fn ($d) => $d->add($interval('P1M')),
    '-P1D' => fn ($d) => $d->sub($interval('P1D')),
    '-PT1H' => fn ($d) => $d->sub($interval('PT1H')),
    'modify +0 sec' => static fn ($d) => $d->modify('+0 sec'),
    'modify +1 day' => static fn ($d) => $d->modify('+1 day'),
    'modify +1 hour' => static fn ($d) => $d->modify('+1 hour'),
    'modify noon' => static fn ($d) => $d->modify('noon'),
    'modify monday' => static fn ($d) => $d->modify('monday'),
    'setTime' => static fn ($d) => $d->setTime(2, 40),
    'setDate' => static fn ($d) => $d->setDate(2021, 7, 1),
    'setISODate' => static fn ($d) => $d->setISODate(2021, 13, 1),
    'setTimestamp' => static fn ($d) => $d->setTimestamp($d->getTimestamp()),
    'setMicrosecond' => static fn ($d) => $d->setMicrosecond(5),
    'setTimezone' => static fn ($d) => $d->setTimezone($d->getTimezone()),
    'setTimezone UTC' => static fn ($d) => $d->setTimezone(new DateTimeZone('UTC')),
    'unserialize' => static fn ($d) => unserialize(serialize($d)),
];
$gaps = [];
foreach ([
    ['Europe/Paris', [2, 30], [2021, 3, 28]],
    ['Europe/Paris', [2, 0], [2021, 3, 28]],
    ['Europe/Paris', [3, 0], [2021, 3, 28]],
    ['Europe/Paris', [2, 30], [2021, 10, 31]],
    ['America/New_York', [2, 59], [2021, 3, 14]],
    ['Europe/Dublin', [1, 30], [2021, 3, 28]],
    ['Australia/Lord_Howe', [2, 15], [2021, 10, 3]],
    ['America/Sao_Paulo', [0, 10], [2018, 11, 4]],
    ['Africa/Casablanca', [2, 30], [2021, 5, 16]],
    ['Pacific/Apia', [12, 0], [2011, 12, 30]],
] as [$zone, $time, $date]) {
    foreach (['2021-01-01', '2021-07-01'] as $day) {
        $start = new DateTimeImmutable($day . ' 12:00:01.25', new DateTimeZone($zone));
        [$year, $week, $weekday] = array_map('intval', explode(' ', (new DateTimeImmutable(implode('-', $date)))->format('o W N')));
        foreach ([
            'date' => $start->setTime(...$time)->setDate(...$date),
            'iso' => $start->setTime(...$time)->setISODate($year, $week, $weekday),
            'time' => $start->setDate(...$date)->setTime(...$time),
        ] as $way => $set) {
            $gaps[] = [
                'zone' => $zone, 'day' => $day, 'time' => $time, 'date' => $date, 'iso' => [$year, $week, $weekday], 'way' => $way,
                'answers' => array_map(static fn ($operation) => $operation($set)->format(F), $operations),
            ];
        }
    }
}

$zones = ['Africa/Casablanca', 'Africa/El_Aaiun', 'Africa/Windhoek', 'Europe/Dublin', 'Eire', 'Europe/Prague', 'Europe/Bratislava', 'europe/dublin'];
$flags = $transitions = [];
foreach ($zones as $name) {
    $zone = new DateTimeZone($name);
    // The older transitions of Morocco depend on the version of the database.
    $list = $zone->getTransitions(-1500000000, 2145916800);
    $transitions[$name] = array_map(static fn ($t) => [$t['ts'], $t['time'], $t['offset'], $t['isdst'], $t['abbr']], $list);
    foreach ($list as ['ts' => $ts]) {
        foreach ([$ts - 1, $ts, $ts + 1] as $instant) {
            $flags[$name][] = [$instant, (new DateTimeImmutable('@' . $instant))->setTimezone($zone)->format('T I')];
        }
    }
}
echo json_encode(['gaps' => $gaps, 'flags' => $flags, 'transitions' => $transitions], JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), "\n";
