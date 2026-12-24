<?php
// The DateInterval object diff() returns (its properties and
// __serialize(), with `days`), and a DatePeriod built on it (its
// __serialize() and getDateInterval()), for
// crates/php2rs-compatibility-tools/tests/date/data/diff_objects.json (scripts/record.sh
// date-diff-objects).

error_reporting(E_ALL);

$pairs = [
    ['2009-10-11', '2009-10-18', 'UTC'],
    ['2020-01-31 10:00:00', '2020-03-01 09:30:15.25', 'UTC'],
    ['2021-05-01', '2020-02-29 12:00', '+02:00'],
    ['1970-01-01', '1970-01-01', 'UTC'],
];
$out = [];
foreach ($pairs as [$from, $to, $zone]) {
    $tz = new DateTimeZone($zone);
    $start = new DateTimeImmutable($from, $tz);
    $interval = $start->diff(new DateTimeImmutable($to, $tz));
    $period = new DatePeriod($start, $interval, 4);
    $out[] = [
        'from' => $from,
        'to' => $to,
        'zone' => $zone,
        'properties' => (array) $interval,
        'serialize' => $interval->__serialize(),
        'period_interval' => $period->getDateInterval()->__serialize(),
        'period_property' => (array) $period->interval,
        'period_recurrences' => $period->recurrences,
    ];
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
