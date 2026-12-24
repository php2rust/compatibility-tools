<?php
// What DateInterval::createFromDateString() and DatePeriod answer, for
// crates/php2rs-compatibility-tools/tests/date/data/relative.json (scripts/record.sh
// date-relative):
//
// - parse: for each text, the interval's y, m, d, h, i, s, f (in
//   microseconds), invert, from_string and date_string, or the exception
//   createFromDateString() throws ({"class", "message"});
// - period: for each text that parses and each start date, the first
//   dates of new DatePeriod($start, $interval, $end) (at most 8; the end is
//   far in the future), written 'Y-m-d H:i:s.u P e';
// - add: $date->add($interval) for the same texts and start dates;
// - iso_period: the same DatePeriod dates for ISO 8601 durations.

const F = 'Y-m-d H:i:s.u P e';

function attempt(callable $f): mixed
{
    try {
        return $f();
    } catch (Throwable $e) {
        return ['class' => $e::class, 'message' => $e->getMessage()];
    }
}

$texts = [
    // Units, with and without spaces, signs and "ago".
    '1 day', '1day', '24 hours', '24hours', '1440 minutes', '1440minutes',
    '86400 seconds', '86400seconds', '20 seconds', '2 hours', '0 seconds',
    '4 minutes 20 seconds', '1 day ago', '+1 week', '-2 days', '2 weeks',
    '1 fortnight', '3 months', '1 year', '1 month 2 days', '90 min',
    '30 sec', '1 hour 30 minutes', '+1 day +2 hours', '2 days ago 3 hours',
    '1 usec', '500 msec', '3 days ago',
    // Day names: alone, after next/last/previous/this, lists.
    'monday', 'Monday', 'mon', 'Tue', 'sunday', 'saturday', 'next tuesday',
    'last friday', 'previous wednesday', 'this sunday', 'this monday',
    'next sunday', 'Monday, Thursday, Saturday', 'monday next week',
    // Weeks and months by name.
    'next week', 'last month', 'next month', 'next year', 'this week',
    // first/last day of, Nth weekday of.
    'last day of next month', 'first day of next month',
    'last day of this month', 'first day of last month',
    'first monday of next month', 'last friday of next month',
    'second tuesday of next month', 'third sunday of next month',
    'last day of', 'first day of',
    // Errors.
    'wrong', '3600.5', '2000.5', '1234.56', '3600.50', '360.5', '36.5',
    '-3600', '-360', '-99999', '+3600', '1 dya', '10 xyz', '1', '1 wrong',
    'foo bar', '1 day wrong', '-2400', '2023-01-01', '10:00',
];

// ISO 8601 durations, for DatePeriod only (new DateInterval()).
$isos = ['P1D', 'P1M', 'P1DT1H', 'PT36H', 'P1Y', 'P1W', 'P1MT30M'];

$starts = [
    ['2023-03-19 13:45:00', 'UTC'],
    ['2024-11-25 15:53:20', 'UTC'],
    ['2024-11-26 15:53:20', 'UTC'],
    ['2026-03-28 09:00:00', 'Europe/Paris'],
    ['2023-01-31 10:30:00.250000', 'Europe/Paris'],
    ['2022-02-22 13:34:00', '+01:00'],
];

$out = ['parse' => [], 'period' => [], 'add' => [], 'iso_period' => []];

foreach ($texts as $text) {
    $interval = attempt(static fn () => DateInterval::createFromDateString($text));
    if (!$interval instanceof DateInterval) {
        $out['parse'][] = ['text' => $text, 'error' => $interval];
        continue;
    }
    $a = (array) $interval;
    $out['parse'][] = [
        'text' => $text,
        'y' => $interval->y, 'm' => $interval->m, 'd' => $interval->d,
        'h' => $interval->h, 'i' => $interval->i, 's' => $interval->s,
        'f' => (int) round($interval->f * 1000000),
        'invert' => $interval->invert,
        'from_string' => $a['from_string'],
        'date_string' => $a['date_string'],
    ];
    foreach ($starts as [$start, $zone]) {
        $date = new DateTimeImmutable($start, new DateTimeZone($zone));
        $dates = attempt(static function () use ($date, $interval) {
            $dates = [];
            foreach (new DatePeriod($date, $interval, new DateTimeImmutable('3000-01-01')) as $d) {
                $dates[] = $d->format(F);
                if (8 <= count($dates)) {
                    break;
                }
            }

            return $dates;
        });
        $out['period'][] = ['text' => $text, 'start' => $date->format(F), 'dates' => $dates];
        $added = attempt(static fn () => $date->add($interval)->format(F));
        $out['add'][] = ['text' => $text, 'start' => $date->format(F), 'date' => $added];
    }
}

foreach ($isos as $iso) {
    foreach ($starts as [$start, $zone]) {
        $date = new DateTimeImmutable($start, new DateTimeZone($zone));
        $dates = [];
        foreach (new DatePeriod($date, new DateInterval($iso), new DateTimeImmutable('3000-01-01')) as $d) {
            $dates[] = $d->format(F);
            if (8 <= count($dates)) {
                break;
            }
        }
        $out['iso_period'][] = ['interval' => $iso, 'start' => $date->format(F), 'dates' => $dates];
    }
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
