<?php
// What new DatePeriod($start, $interval, $end or $recurrences, $options)
// gives, for crates/php2rs-compatibility-tools/tests/date/data/period.json
// (scripts/record.sh date-period):
//
// - construct: for each start, interval, end (a date) or recurrences (an
//   int) and options: the first dates foreach gives (at most 8, with
//   their keys and classes), the recurrences, include_start_date and
//   include_end_date properties, getRecurrences(), getStartDate(),
//   getEndDate() and the class of each, the interval's y... f and
//   invert, and the keys of (array) $period; or the exception
//   ({"class", "message"}).
//
// Dates are written 'Y-m-d H:i:s.u P e'.

const F = 'Y-m-d H:i:s.u P e';

function attempt(callable $f): mixed
{
    try {
        return $f();
    } catch (Throwable $e) {
        return ['class' => $e::class, 'message' => $e->getMessage()];
    }
}

function date_or_null(?DateTimeInterface $d): ?array
{
    return null === $d ? null : [$d::class, $d->format(F)];
}

$starts = [
    ['DateTimeImmutable', '2017-01-01 00:00:00', 'UTC'],
    ['DateTime', '2017-01-01 01:00:00', 'UTC'],
    ['DateTimeImmutable', '2017-01-31 00:00:00.5', 'Europe/Paris'],
    ['DateTimeImmutable', '2016-03-26 02:30:00', 'Europe/Paris'],
    ['DateTime', '2017-01-01 00:00:00', '+05:30'],
];
$intervals = [['iso', 'P1D'], ['iso', 'PT0S'], ['iso', 'P1DT1H'], ['iso', 'P1M'], ['iso', 'PT1H'], ['iso', 'P1W'],
    ['text', '1 day ago'], ['text', '500 milliseconds'], ['text', '1 day'], ['text', 'last day of next month']];
$ends = [['recurrences', 1], ['recurrences', 2], ['recurrences', 4], ['date', 'DateTimeImmutable', '2017-01-03 00:00:00'],
    ['date', 'DateTime', '2017-01-05 00:00:00'], ['date', 'DateTimeImmutable', '2017-01-02 01:00:00'], ['date', 'DateTimeImmutable', '2016-12-01 00:00:00'],
    ['recurrences', 0], ['recurrences', -1]];
$optionsList = [0, DatePeriod::EXCLUDE_START_DATE, DatePeriod::INCLUDE_END_DATE, DatePeriod::EXCLUDE_START_DATE | DatePeriod::INCLUDE_END_DATE];

$out = ['construct' => []];
foreach ($starts as [$class, $text, $zone]) {
    foreach ($intervals as [$kind, $spec]) {
        foreach ($ends as $end) {
            foreach ($optionsList as $options) {
                $result = attempt(static function () use ($class, $text, $zone, $kind, $spec, $end, $options) {
                    $start = new $class($text, new DateTimeZone($zone));
                    $interval = 'iso' === $kind ? new DateInterval($spec) : DateInterval::createFromDateString($spec);
                    $e = 'recurrences' === $end[0] ? $end[1] : new $end[1]($end[2], new DateTimeZone('UTC'));
                    $p = new DatePeriod($start, $interval, $e, $options);
                    $dates = [];
                    foreach ($p as $k => $d) {
                        $dates[] = [$k, $d::class, $d->format(F)];
                        if (8 === count($dates)) {
                            break;
                        }
                    }
                    $i = $p->getDateInterval();

                    return [
                        'dates' => $dates,
                        'recurrences' => $p->recurrences,
                        'get_recurrences' => $p->getRecurrences(),
                        'include_start_date' => $p->include_start_date,
                        'include_end_date' => $p->include_end_date,
                        'start' => date_or_null($p->getStartDate()),
                        'end' => date_or_null($p->getEndDate()),
                        'interval' => [$i->y, $i->m, $i->d, $i->h, $i->i, $i->s, (int) round($i->f * 1e6), $i->invert],
                        'keys' => array_keys((array) $p),
                    ];
                });
                $out['construct'][] = ['start' => [$class, $text, $zone], 'interval' => [$kind, $spec], 'end' => $end, 'options' => $options, 'result' => $result];
            }
        }
    }
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
