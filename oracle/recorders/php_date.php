<?php
// What PHP's date extension answers, for
// crates/php2rs-compatibility-tools/tests/date/data/php_date.json (scripts/record.sh date):
//
// - timezones: new DateTimeZone($name): getName() and timezone_type, or
//   the exception;
// - parse: date_parse() fields of each date text (fraction in
//   microseconds), and new DateTimeImmutable($text, $zone) in four zones:
//   the result when it does not depend on the current time (a full date,
//   or a time without relative hours), else only its zone;
// - modify: $base->modify($text) for each text on dates around DST
//   changes, in identifier, offset and abbreviation zones;
// - format: format() of every format character on dates from year -9999
//   to 100000;
// - from_format: createFromFormat() results and getLastErrors();
// - timestamps: createFromTimestamp() of integers and floats (a fixed
//   seed), or the DateRangeError;
// - setters: setTime(), setDate(), setISODate(), setTimestamp(),
//   setMicrosecond() and setTimezone().
//
// Dates are written 'Y-m-d H:i:s.u P e T I'; exceptions as
// {"class", "message"}. NAN and INF travel as strings.
//
// Moved from symfony-rs's oracle/recorders/clock.php (the parts that do
// not need symfony/clock).

const F = 'Y-m-d H:i:s.u P e T I';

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

function num(float|int $x): float|int|string
{
    if (is_float($x) && (is_nan($x) || is_infinite($x))) {
        return (string) $x;
    }

    return $x;
}

$out = ['default_timezone' => date_default_timezone_get()];

// Time zones.
$zones = ['UTC', 'utc', 'Utc', 'GMT', 'gmt', 'Z', 'z', 'UCT', 'CET', 'EST', 'CEST', 'Europe/Paris', 'europe/paris',
    'EUROPE/PARIS', 'Asia/Tokyo', 'America/New_York', 'America/Sao_Paulo', 'Japan', 'Zulu', 'Etc/UTC', 'Etc/GMT+5',
    'US/Eastern', 'Foo', 'Foo/Bar', '', ' UTC', 'UTC ', 'Europe/Paris ', 'utc+1', 'Etc/Unknown',
    '+02:00', '+0200', '+02', '+2', '-05:30', '-0530', '+02:00:30', '+00:00', '-00:00', '+0', '+14:00', '-12:00',
    '+24:00', '+25:00', '+26:00', '+99:00', '+99:59', '+99:99', '+100', '+12:60', '+1:30', '+123'];
foreach ($zones as $z) {
    $out['timezones'][] = ['name' => $z, 'result' => attempt(static function () use ($z) {
        $t = new DateTimeZone($z);
        $a = (array) new DateTimeImmutable('2020-01-01', $t);

        return ['name' => $t->getName(), 'type' => $a['timezone_type']];
    })];
}

// Date texts.
$texts = ['now', '', ' ', 'today', 'midnight', 'noon', 'tomorrow', 'yesterday', 'tomorrow noon', 'yesterday noon',
    'noon today', 'midnight noon', 'today +1 hour', 'midnight +1 hour', 'now +1 day', 'now now',
    '+1 day', '-1 day', '+1 days', '+2 days', '1 day', '10 days', '1 day ago', '+1 day ago', '-1 day ago', '+1 day ago ago',
    '+10 sec ago 2 min', '+1 day 2 hours', '+1 hour', '+2 hours', '+3 hours', '+24 hours', '+36 hours', '-1 hour', '+1 hours',
    '+30 minutes', '+90 min', '+1 min', '+2 mins', '+60 min', '+1 minute', '+1 sec', '+1 secs', '+1 second',
    '+3600 sec', '+1 seconds', '+999999999 sec', '+1 usec', '+5 microseconds', '+1 microsecond', '+1 msec', '+1 ms',
    '+1 millisecond', '+250 milliseconds', '+1 µs', '+1 week', '+2 weeks', '+1 fortnight', '+1 month', '-1 month',
    '+1 months', '+13 months', '+1 year', '+1 years', '-100 years', '+ 1 day', '+1day', '+1  day', "+1\tday",
    '+0 day', '+0 sec', '-0 day', '+007 days',
    '+1 hour 2016-09-08', '2016-09-08 +1 hour', '2016-09-08 -1 hour', '2016-09-08 +36 hours', '2016-09 +1 hour',
    '2016-09-08', '2016-9-8', '2016-09', '2016-1', '2024-04', '2024-04-09', '2024-04-09 03:00', '2024-04-09 00:00:00.123456',
    '2016-02-30', '2016-02-29', '2015-02-29', '2016-00-10', '2016-09-00', '2016-00-00', '2016-01-31 +1 month', '2016-01-31 -1 month',
    '+1 month 2016-01-31', '2016-12-31 23:59:59.999999 +1 usec', '2016-09-08T1030', '2016-09-08t1030',
    '2016-09-08 t1030', '2016-09-08 T1030', '2016-09-08 t1030 +1 day', '2016-09-08T10:30:00Z', '2016-09-08T10:30:00.5Z',
    '2016-09-08T10:30', '2016-09-08t10', '2016-09-08T103000',
    '2016-09-08 10:30:00.1234567', '2016-09-08 10:00:00.', '2016-09-08 10:00 Europe/Paris', '2016-09-08 10:00Europe/Paris',
    '2016-09-08 15:00 +02:00', '2016-09-08 15:00 +0200', '2016-09-08 15:00+02', '2016-09-08 15:00 -05:30', '2016-09-08 15:00-0530',
    '2010-01-28 15:00:00', '2010-01-28 15:00:00 UTC', '2010-01-28 15:00:00.123456', '2022-01-28 15:00:00 Europe/Paris',
    '2010-01-28 15:00:00 Z', '2010-01-28 15:00:00 GMT', '2010-01-28 15:00:00 Japan',
    '2016-10-30 02:30', '2016-10-30 02:30 Europe/Paris', '2016-10-30 02:30:00+02:00', '2016-10-30 02:30:00+01:00',
    '2016-03-27 02:30', '2016-03-27 02:30 Europe/Paris', '2016-11-06 01:30', '2016-11-06 01:30 America/New_York',
    '2016-03-13 02:30 America/New_York', '2016-04-03 02:30 Australia/Sydney', '2018-11-04', '2018-11-04 America/Sao_Paulo',
    '3000-01-01', '1800-01-01', '1800-01-01 Europe/Paris', '3000-07-01 Europe/Paris', '9999-12-31', '0000-01-01', '0001-01-01',
    '2112-09-17 23:53:03.001', '2112-09-17 23:53:00.999Z', '2016-10-30', '2000-01-01 12:00:00 UTC', '2016-10-30 00:30:00 UTC',
    '10:00', '1:02', '10:00:00', '10:00:00.5', '10:00Z', '10:00 Z', '10:00:00.5Z', '10:00 UTC', '10:00 +02:00', '10:00+02:00',
    '10:00 Europe/Paris', '24:00', '00:00:60', '23:59:60', '0:00', 't1030', 'T10:30', 't10', 't103000', 'T10:30:00.25',
    '02:30', '02:45', '15:00 +1 hour', 'midnight 10:00', '10:00 midnight', '10:00 noon', 'today 2016-09-08',
    '2016-09-08 today', '2016-09-08 noon', '2016-09-08 midnight', 'tomorrow 10:00',
    '@0', '@1234567', '@-1', '@-1.5', '@123.5', '@1.123456', '@1359188516.123456', ' @5 ', '@-100.25',
    'UTC', 'utc', 'Utc', 'GMT', 'gmt', 'Z', 'z', 'Europe/Paris', 'Europe/PARIS', 'Asia/Tokyo', 'America/Argentina/Buenos_Aires',
    'America/Port-au-Prince', 'Japan', 'japan', 'JAPAN', 'Cuba', 'Zulu', 'zulu', 'Israel', 'Eire', 'GB',
    'UTC Foo', 'UTC UTC', 'UTC Europe/Paris', 'Europe/Paris Foo', 'Europe/Paris UTC', 'Z Foo', '10:00 +02:00 Foo',
    '+1 day Europe/Paris', '+1 day UTC', 'now UTC', 'now Europe/Paris', 'Europe/Paris +1 day', 'Asia/Tokyo 10:00',
    'invalid date', 'Bad Date', 'Halloween', 'nowhere', 'todayx', 'utcx', 'Europe/Parisx', 'secondary', 'Singapore',
    'Hongkong', 'Iceland', 'Foo/Bar', 'europe/paris', 'EUROPE/PARIS', 'Foo UTC', 'foo', 'Foo 10:00', '10:00 Bar1',
    '2016-09-08 2016-09-09', '10:00 11:00', 'noon 10:00', 't1030 10:00', '2016-09-08T10:00 11:00',
    'mondays', 'monday', '+1 hourss', '1.5 days', '16-09-08', '10:00:00 PM', 'next monday', 'first day of next month',
    '+1 weekday', '+1 sat', 'Etc/GMT+5', 'EST5EDT', '+-1 day', '--1 day', '+ +1 day', '2016-09-08 25:00', '2016-13-01',
    'EST', 'cet', '2016-09-08 10', '@1.123456789', '@ 123', '+1 day @0', 'Europe/Paris @0', 'Israelx', 'midnightfoo',
    '+1 day,+1 hour', 't1030:00', '+99999999999999999999 sec', '2016', '20160908', '1 2', 'sec', 'day', '+1', '+02:00',
    '+1 day +02:00', '10:00 +2', '10:00 +99:99', '10:00 -', 'US/Eastern', '2016-09-08 10:00 US/Eastern', '10.30', '10:5',
    '2016-09-08 10:00:00,5', '2016/09/08', '08.09.2016', '9/8/2016', '2016-09-08 10:00:00 +02:00 Europe/Paris',
    // Slash dates (YYYY/MM/DD) and textual months (Month D, YYYY), as
    // symfony/validator's tests write them.
    '2000/01/01', '2000/01/01 UTC', '2000/1/1', '2010/01/01', '2000/02/30', '2000/00/00', '2000/01/00', '2000/01/01 10:00:00',
    '2000/01/01 10:00 Europe/Paris', '2000/13/01', '2000/99/01', '2000/01/32', '2000/1/32', '2000/01/99', '2000/01/011',
    '2000/001/01', '2000/01', '2000/01/01T10:00', '2000/01/01/', '2000/01/01 2000/01/02',
    'March 10, 2014', 'March 9, 2015', 'March 20, 2013', 'Mar 10, 2014', 'March 10 2014', 'march 10, 2014', 'MARCH 10, 2014',
    'March 10,2014', 'March 10 , 2014', 'March  10, 2014', 'March 31, 2014', 'February 30, 2014', 'March 0, 2014', 'March 00, 2014',
    'March 01, 2014', 'Sept 10, 2014', 'Sep 10, 2014', 'May 1, 2020', 'December 31, 1999', 'January 1, 2000', 'Jan 1, 2000',
    'March 10, 2014 10:00', 'March 10, 2014 UTC', 'March 10, 2014 Europe/Paris', 'March 10, 2014 +1 day', '10:00 March 10, 2014',
    'March 40, 2014', 'March 32, 2014', 'March 50, 2014', 'March 99, 2014', 'March 100, 2014', 'March 10, 14', 'March 10',
    'March 2014', '10 March 2014', 'March 10th, 2014', 'March 10, 2014 March 11, 2014', 'Marchx 10, 2014', 'March10, 2014',
    'March.10, 2014', 'March-10-2014', 'March 10, 20145',
    // A word that a unit only starts: PHP reads the unit, then the rest
    // as a new token (symfony/rate-limiter's "1 minut").
    '+1 minut', '1 minut', '+1 minut ago', '+1 minut UTC', '+5 minutx', '+1 monthz', '+1 mond', '+1 dayz', '+1 daysz',
    '+1 secx', '+1 secondsfoo', '+1 hourx', '+1 hoursy', '+1 weekdays', '+1 weekx', '+2 yearsx', '+1 msecu', '+1 mss',
    '+1 fortnightx', '+1 dayutc', '+1 dayUTC', '+1 dayEurope/Paris', '+1 minuteabcdefgh', '+1 sats', '+1 secsat',
    'ut', 'UT', '10:00 ut', '+1 min ut', '+1 minUT', '+1 dayut', '+1 minutc', '+1 minx',
    // Textual dates without a year, `first`/`last day of` and
    // `next`/`last`/`previous`/`this` with a unit, as symfony/http-kernel's
    // DateTimeValueResolverTest writes them.
    'Sep 8', 'Sep 8 +1 hour', 'midnight Sep 8', 'midnight Sep 8 +1 hour', 'Sep 8 10:00', 'Sep 8, 10:00', 'Feb 29',
    'February 30', 'December 31', 'Jan 1 UTC', 'Jan 1 Europe/Paris', 'Sep 8 2016-09-08', '2016-09-08 Sep 8', 'Sep 8 Oct 9',
    'Sep 31', 'Sep 0', 'Sep 8,', 'Sep 8x', 'noon Sep 8', 'Sep 8 noon', 'Sep 8 tomorrow',
    'first day of next month', 'last day of next month', 'first day of this month', 'last day of previous month',
    'first day of last month', 'first day of', 'last day of', 'first day of next year', 'first day of +1 month',
    'first day of next month noon', 'first day of next month midnight', 'midnight first day of next month',
    '2016-01-31 first day of next month', 'last day of 2016-02-10', 'first day of next', 'first day next month',
    'first dayof next month', 'first day of next month +1 day', 'last day of +1 month', 'first day of last day of',
    'first day of Sep 8', 'FIRST DAY OF NEXT MONTH', 'next month', 'last month', 'previous month', 'this month',
    'next year', 'last year', 'next week', 'last week', 'next day', 'next hour', 'next min', 'next sec', 'next fortnight',
    'next months', 'next  month', 'next', 'this', 'next month ago', 'next month +1 day', 'Next Month', 'next usec',
    // Pointed dates (D-M-YYYY, D.M.YYYY), as symfony/form's TimeTypeTest
    // writes them.
    '01-01-2021', '01-01-2021 12:34:56', '1-1-2021', '31-12-2021', '01.01.2021', '1.1.2021', "01\t01.2021", '01-01.2021',
    '01.01-2021', "01\t01\t2021", '32-01-2021', '00-01-2021', '01-13-2021', '01-00-2021', '00-00-2021', '30-02-2021',
    '29-02-2024', '01-01-20211', '01-01-21', '01-01-2021T10:00', '01-01-2021 UTC', '01-01-2021 Europe/Paris',
    '01-01-2021 01-01-2021', '10:00 01-01-2021', '01-01-2021 +1 day', '001-01-2021', '01-001-2021', '01-1-0000',
    '09-12-2021 10:00:00.5', '01-01-2021,', '01-01-2021x', '3-31-2021', '1-01-2021 noon'];

$paramZones = ['UTC', 'Europe/Paris', 'America/New_York', '+05:30'];
foreach ($texts as $text) {
    $p = date_parse($text);
    $row = ['text' => $text, 'date_parse' => [
        'year' => $p['year'], 'month' => $p['month'], 'day' => $p['day'],
        'hour' => $p['hour'], 'minute' => $p['minute'], 'second' => $p['second'],
        'fraction' => false === $p['fraction'] ? false : (int) round($p['fraction'] * 1e6),
        'error_count' => $p['error_count'],
    ]];
    $timeOnly = false !== $p['hour'] && (!isset($p['relative']) || (0 === $p['relative']['hour'] && 0 === $p['relative']['minute'] && 0 === $p['relative']['second'] && 0 === $p['relative']['day']));
    $fullDate = false !== $p['year'] && false !== $p['month'] && false !== $p['day'];
    foreach ($paramZones as $z) {
        $row['ctor'][$z] = attempt(static function () use ($text, $z, $fullDate, $timeOnly) {
            $d = new DateTimeImmutable($text, new DateTimeZone($z));
            $a = (array) $d;
            $r = ['zone' => $d->getTimezone()->getName(), 'type' => $a['timezone_type']];
            if ($fullDate) {
                $r['date'] = $d->format(F);
            } elseif ($timeOnly) {
                $r['time'] = $d->format('H:i:s.u');
            }

            return $r;
        });
    }
    $out['parse'][] = $row;
}

// modify() on fixed dates.
$bases = [
    ['2010-01-28 15:00:00.123456', 'UTC'],
    ['2016-10-29 02:30:00', 'Europe/Paris'],
    ['2016-10-30 00:30:00 UTC', 'Europe/Paris'],
    ['2016-10-30 01:30:00 UTC', 'Europe/Paris'],
    ['2016-10-31 02:30:00', 'Europe/Paris'],
    ['2016-03-26 02:30:00.5', 'Europe/Paris'],
    ['2016-03-27 01:30:00.123456', 'Europe/Paris'],
    ['2016-11-06 05:30:00 UTC', 'America/New_York'],
    ['2016-11-06 06:30:00 UTC', 'America/New_York'],
    ['2016-03-12 02:30', 'America/New_York'],
    ['2016-04-02 15:30:00 UTC', 'Australia/Sydney'],
    ['2016-04-02 16:30:00 UTC', 'Australia/Sydney'],
    ['2024-01-10 22:20:02.654321', 'Asia/Tokyo'],
    ['2024-02-29 12:00', '+05:30'],
    ['2112-09-17 23:53:00.999Z', null],
    ['1969-12-31 23:59:59.5', 'UTC'],
    ['3000-01-01 05:06:07.123456', 'UTC'],
    ['1800-01-01 05:06:07.123456', 'Europe/Paris'],
    ['2018-11-03 12:00', 'America/Sao_Paulo'],
    ['2026-10-25 00:59:59.9 UTC', 'Europe/Madrid'],
];
$baseDates = [];
foreach ($bases as [$text, $zone]) {
    $d = new DateTimeImmutable($text, new DateTimeZone($zone ?? 'UTC'));
    if (null !== $zone && str_ends_with($text, 'UTC')) {
        $d = $d->setTimezone(new DateTimeZone($zone));
    }
    $baseDates[] = $d;
    $out['bases'][] = ['text' => $text, 'zone' => $zone, 'date' => $d->format(F)];
}
foreach ($baseDates as $i => $d) {
    foreach ($texts as $text) {
        $out['modify'][] = ['base' => $i, 'text' => $text, 'result' => attempt(static fn () => $d->modify($text)->format(F))];
    }
}

// format().
$formatChars = str_split('dDjlNSwzWFmMntLoXxYyaABgGhHisuveIOPpTZcrU');
$formatString = implode('|', $formatChars).'|\\Y\\m|\\\\|%|é';
$instants = [[0, 0, 'UTC'], [-1, 999999, 'UTC'], [1359188516, 123456, 'UTC'], [1477787400, 0, 'Europe/Paris'],
    [1477791000, 0, 'Europe/Paris'], [1458960000, 500000, 'Europe/Paris'], [-5364662400, 0, 'Europe/Paris'],
    [-62135596800, 0, 'UTC'], [-62135596801, 0, 'UTC'], [-62167219200, 0, 'UTC'], [-62198755200, 1, 'UTC'],
    [-377705116800, 0, 'UTC'], [253402300799, 999999, 'UTC'], [253402300800, 0, 'UTC'], [3093527980800, 0, 'UTC'],
    [32503680000, 0, 'Europe/Paris'], [32519318400, 0, 'Europe/Paris'], [1704925202, 654321, 'Asia/Tokyo'],
    [1609632000, 0, 'UTC'], [1609718400, 0, 'UTC'], [1230681600, 0, 'UTC'], [1262217600, 0, 'UTC'], [1293840000, 0, 'UTC'],
    [1704067199, 0, 'America/Argentina/Buenos_Aires'], [1709208000, 0, '+05:30'], [1709208000, 0, '-00:30'],
    [1709208000, 0, '+02:00:30'], [1709208000, 0, 'Z'], [1709208000, 0, 'GMT'], [1709208000, 0, 'utc'],
    [1709208000, 0, 'europe/paris'], [1478413800, 0, 'America/New_York'], [1478410200, 0, 'America/New_York'],
    [43200, 0, 'UTC'], [3600, 0, 'UTC'], [82800, 0, 'UTC'], [-3600, 0, 'UTC'], [-1, 0, 'Asia/Tokyo'],
    [-9223372036854775807 - 1, 0, 'UTC'], [9223372036854775807, 999999, 'UTC'], [253402300800, 0, 'Europe/Paris'],
    [-377705116801, 0, 'Europe/Paris'], [10000000000000, 0, 'America/New_York'], [-10000000000000, 0, 'America/New_York']];
foreach ($instants as [$ts, $us, $zone]) {
    $d = (new DateTimeImmutable('@'.$ts))->setTimezone(new DateTimeZone($zone))->setMicrosecond($us);
    $out['format'][] = ['timestamp' => $ts, 'microsecond' => $us, 'zone' => $zone, 'format' => $formatString, 'result' => $d->format($formatString)];
}

// createFromFormat().
$fromFormat = [['Y-m-d H:i:s', '2010-01-28 15:00:00'], ['Y-m-d H:i:s', 'Bad Date'], ['Y-m-d H:i:s', '2010-01-28 15:00'],
    ['Y-m-d H:i:s', '2010-01-28 15:00:0'], ['Y-m-d H:i:s', '2010-01-28T15:00:00'], ['Y-m-d H:i:s', '2010-01-28  15:00:00'],
    ['Y-m-d H:i:s', '2010-01-28 1:00:00'], ['Y-m-d H:i:s', '2010-01-28 15:0x:00'], ['Y-m-d H:i:s', '2010-1-2 3:04:05'],
    ['Y-m-d H:i:s', 'x010-01-28 15:00:00'], ['Y-m-d H:i:s', '201-01-28 15:00:00'], ['Y-m-d H:i:s', '20100-01-28 15:00:00'],
    ['Y-m-d H:i:s', ''], ['Y-m-d H:i:s', '2010'], ['Y-m-d H:i:s', '2010-'], ['Y-m-d H:i:s', '2010-x1-28 15:00:00'],
    ['Y-m-d H:i:s', '2010-01-x8 15:00:00'], ['Y-m-d H:i:s', '2010-01-28 x5:00:00'], ['Y-m-d H:i:s', '2010-01-28 15:x0:00'],
    ['Y-m-d H:i:s', '2010-01-28 15:00:x0'], ['Y-m-d H:i:s', '2010-01-28 15:00:00.5'], ['Y-m-d H:i:s', '2010-01-28 24:00:00'],
    ['Y-m-d H:i:s', '2010-01-28 23:60:61'], ['Y-m-d H:i:s', '2010:01:28 15:00:00'], ['Y-m-d H:i:s', '2010-01-28 15-00-00'],
    ['Y-m-d H:i:s', '2010-01-28 15.00.00'], ['Y-m-d H:i:s', '-010-01-28 15:00:00'], ['Y-m-d H:i:s', '+2010-01-28 15:00:00'],
    ['Y-m-d H:i:s', '0000-00-00 00:00:00'], ['Y-m-d H:i:s', '2010-02-29 15:00:00'], ['Y-m-d H:i:s', '2010-01-28 15:00:00 '],
    ['Y-m-d H:i:s', 'B'], ['Y-m-d H:i:s', 'Bad'], ['Y-m-d H:i:s', 'x010'], ['Y-m-d H:i:s', 'Bad Date 15:00:00 xx'],
    ['Y-m-d H:i:s', 'xxxx-01-28 15:00:00'], ['Y-m-d H:i:s', 'x0'], ['Y-m-d H:i:s', 'Bad-Date'], ['Y-m-d H:i:s', '2010-01-28 15:00:00x'],
    ['Y-m-d H:i:s', '2016-10-30 02:30:00'], ['Y-m-d H:i:s', '2016-03-27 02:30:00'],
    ['Y-m-d H:i:s.u', '2010-01-28 15:00:00.1234567'], ['Y-m-d H:i:s.u', '2010-01-28 15:00:00.'], ['Y-m-d H:i:s.u', '2010-01-28 15:00:00.x'],
    ['Y-m-d H:i:s.u', '2010-01-28 15:00:00.5'], ['Y-m-d H:i:s.u', '2010-01-28 15:00:00.123456'], ['Y-m-d H:i:s.v', '2010-01-28 15:00:00.5'],
    ['Y-m-d H:i:s.v', '2010-01-28 15:00:00.1234'], ['Y-m-d H:i:s.v', '2010-01-28 15:00:00.123'],
    ['U.u', '1.5'], ['U.u', '1.'], ['U.u', '1'], ['U.u', '.5'], ['U.u', '+1.5'], ['U.u', '-0.5'], ['U.u', '-1.500000'],
    ['U.u', '1.1234567'], ['U.u', '12345678901234567890.5'], ['U.u', 'x'], ['U.u', ''], ['U.u', '1.x'], ['U.u', '1,5'],
    ['U.u', '1.000001'], ['U.u', '-62135596801.000000'], ['U.u', '4295923200.500000'], ['U', '1 '], ['U', '-5'], ['U', '0'], ['U', 'x'],
    ['U', '9223372036854775807'], ['U', '9223372036854775808'], ['U', '-9223372036854775808'],
    ['!Y-m-d', '2010-01-28'], ['Y-m-d|', '2010-01-28'], ['!H:i', '10:30'], ['!H:i:s', '25:00:00'], ['!Y', '2010'],
    ['!d/m/Y', '28/01/2010'], ['!Y-n-j G:i', '2010-1-2 3:04'], ['!Y-m-d', '2010-13-01'], ['!Y-m-d', '2010-01-32'],
    ['Y', 'B'], ['Y', 'x'], ['m', 'x'], ['d', 'x'], ['H', 'x'], ['i', 'x'], ['s', 'x'], ['u', 'x'], ['v', 'x'], ['U', 'B'],
    ['Y-m', 'Bx'], ['Y-m', 'B-'], ['Y', 'Bx'], ['!Y', '12345'], ['!Y', '123'], ['-Y', 'x'], ['-Y', '2010'], ['!(Y)', '(2010)'],
    ['!Y;m', '2010,01'], ['!Y,m', '2010,01'],
    ['Y-m-d\TH:i:s', '2010-01-28T15:00:00'], ['Y-m-d\TH:i:s', '2010-01-28 15:00:00'], ['Y-m-d\TH:i:s', '2010-01-28'],
    ['!\Y-Y', 'Y-2010'], ['!\Y-Y', 'X-2010'], ['!Y\\\\', '2010\\'], ['!Y\\\\', '2010'], ['!Y\\\\', '2010x'],
    ['!Y\\', '2010'], ['!Y\\', '2010x'], ['!\\\\Y', '\\2010'], ['!\x\-Y', 'x-2010'], ['!\ Y', '  2010'],
    ['!\1Y', '12010'], ['!Y\T', '2010']];
// Zones (`e`, `P`, `p`, `T`, `O`): offsets, `Z`, and words the port
// refuses (abbreviations, identifiers, military letters).
foreach (['+02:00', '-0530', '+2', '+100:00', '+99:59', '+02:00:30', ' +02:00', '(+02:00)', '+02:00)', '(+02:00',
    '+020', '+02:0', '+0200x', '+', '+1234567', '+123456', '+999999', '+:30', '-0', '+24:00', '-12:00', 'Z', 'z',
    '+0a', '', 'GMT+2', 'GMT-0130', 'x', 'EST', 'Europe/Paris', 'UTC'] as $zoneText) {
    $fromFormat[] = ['Y-m-d\TH:i:sP', '2024-01-02T03:04:05'.$zoneText];
}
array_push($fromFormat, ['Y-m-d\TH:i:sO', '2024-01-02T03:04:05+0200'], ['Y-m-d\TH:i:sp', '2024-01-02T03:04:05Z'],
    ['Y-m-d\TH:i:sp', '2024-01-02T03:04:05+00:00'], ['Y-m-d\TH:i:se', '2024-01-02T03:04:05-03:00'],
    ['Y-m-d\TH:i:sT', '2024-01-02T03:04:05+0100'], ['!P', '+02:00'], ['!Y-m-d P', '2024-01-02 +02:00'],
    ['!Y-m-d H:i P', '2024-07-01 12:00 -04:00'], ['!Y-m-d H:i:s P', '2024-01-02 24:00:00 +01:00'],
    ['!P Y', '+02:00 2020'], ['!P P', '+02:00 -03:00'], ['!Y-m-d\TH:i:sP', '2024-01-02T03:04:05+02:00']);
// Partial times, textual months (`F`, `M`), `+` and zone words (`e`, `T`).
array_push($fromFormat, ['Y/m/d H:i', '2010/01/01 01:02'], ['Y-m-d H', '2010-01-01 05'], ['Y-m-d i', '2010-01-01 05'],
    ['Y-m-d H:s', '2010-01-01 05:07'], ['!F d, Y', 'December 31, 1999'], ['!F d, Y', 'dec 31, 1999'],
    ['!M d, Y', 'December 31, 1999'], ['!M d, Y', 'Dec 31, 1999'], ['!F', 'Decembe'], ['!F', 'xyz'], ['!F', '12'],
    ['!F d', 'Mayday 1'], ['!F', 'Sept'], ['!F', 'sept'], ['!F', 'III'], ['!F', 'i'], ['!F', 'XII'], ['!F Y', 'may 2010'],
    ['!F', 'Mai'], ['!F', ''], ['!M-Y', 'feb-2011'],
    ['!Y-m-d+', '1995-05-10 00:00:00'], ['!Y-m-d+', '1995-05-10'], ['!Y-m-d+ H', '1995-05-10 00:00:00'], ['!Y+', '1995x'],
    ['!+', 'abc'], ['Y-m-d H:i:s+', '2010-13-01 00:00:00 x'], ['!Y-m-d+', '1995-05'], ['!+Y', '1995 x'],
    ['!Y-m-d H:i:s e', '1995-03-24 00:00:00 UTC'], ['!Y-m-d e', '2010-01-01 TCU'], ['!Y-m-d e', '2010-01-01 Europe/Paris'],
    ['!Y-m-d e', '2010-01-01 europe/paris'], ['!Y-m-d e', '2010-01-01 GMT'], ['!Y-m-d e', '2010-01-01 utc'],
    ['!Y-m-d e', '2010-01-01 Utc'], ['!Y-m-d e', '2010-01-01 Foo/Bar'], ['!Y-m-d e', '2010-01-01 America/Argentina/Buenos_Aires'],
    ['!Y-m-d e', '2010-01-01 Etc/GMT+5'], ['!Y-m-d e', '2010-01-01 xx1'], ['!Y-m-d e', '2010-01-01 EST'],
    ['!Y-m-d e', '2010-01-01 X'], ['!Y-m-d T', '2010-01-01 UTC'], ['!Y-m-d e x', '2010-01-01 UTC x'],
    ['!Y-m-d H:i e', '2016-07-01 12:00 Europe/Paris'],
    ['Y-m-d H:i:s', '2010-01-01 00:60:00'], ['Y-m-d H:i:s', '2010-01-01 00:00:60'], ['Y-m-d H:i:s', '2010-04-32 00:00:00'],
    ['!d-m-Y', '10-05-1995'], ['!H:i', '00:00:00'], ['!Y-m-d', '2010-01-01 00:00']);
// Two-digit years (`y`).
array_push($fromFormat, ['m-d-y H:i:s', '09-08-16 12:34:56'], ['!y', '16'], ['!y', '69'], ['!y', '70'], ['!y', '99'],
    ['!y', '00'], ['!y', '5'], ['!y', '123'], ['!y', 'x'], ['!y', ''], ['!y-m-d', '16-09-08'], ['!y-m-d', '2016-09-08'],
    ['!d/m/y', '28/01/10'], ['!y m', '7 1']);
// Day of the year (`z`), 12-hour clocks (`g`, `h`) and meridians (`a`,
// `A`), as symfony/form's DateTimeToStringTransformerTest reads them.
array_push($fromFormat, ['!Y-z', '2010-33'], ['!Y-z', '2010-0'], ['!Y-z', '2010-364'], ['!Y-z', '2010-365'],
    ['!Y-z', '2012-365'], ['!Y-z', '2010-400'], ['!Y-z', '2010-x'], ['!Y-z', '2010-1234'], ['!z-Y', '33-2010'],
    ['Y-z|', '2010-33'], ['!Y-z H:i', '2010-59 10:30'], ['!Y-z-m', '2010-33-05'],
    ['!g:i:s a', '4:05:06 pm'], ['!h:i:s a', '04:05:06 pm'], ['!h:i a', '12:00 am'], ['!h:i a', '12:00 pm'],
    ['!h:i A', '12:30 AM'], ['!g A', '1 PM'], ['!g a', '13 pm'], ['!h', '00'], ['!h', '12'], ['!g', '13'], ['!g', 'x'],
    ['!g:i a', '1:00 p.m.'], ['!g:i a', '1:00 a.m.'], ['!g:i a', '1:00 xm'], ['!g:i a', '1:00'], ['!a', 'am'],
    ['!g:i a', '1:00 PM'], ['!g:i a', '1:00 pM'], ['!g:ia', '1:00pm'], ['!Y-m-d g a', '2010-01-01 3 am'],
    ['g:i:s a|', '4:05:06 pm'], ['h:i:s a|', '04:05:06 pm'], ['!G:i:s', '16:05:06'], ['!h:i a', '00:15 am'],
    ['!g a', '0 pm'], ['!g:i a', '11:59 pm'], ['!g:i A', '1:00 Pm']);
// Literal characters (digits and other bytes that are no format
// character), as symfony/form's DateTimeToStringTransformer adds them.
array_push($fromFormat, ['!H:i:00', '16:05:00'], ['!H:i:00', '16:05:01'], ['!H:i:00', '16:05:0'], ['!H:i:00', '16:05'],
    ['!Y_m', '2010_02'], ['!Y_m', '2010-02'], ['!Y0m', '2010002'], ['!Y@m', '2010@02'], ['!Y=m', '2010x02'],
    ['Y-m-d H:i:00|', '2010-02-03 16:05:00'], ['!Y-m-d H:00', '2010-02-03 16:00'], ['!Y=m=d', '2010=x=03'],
    ['!Y%', '2010'], ['!Y%', '2010%x']);
foreach ($fromFormat as [$format, $string]) {
    foreach (['UTC', 'Europe/Paris'] as $z) {
        $d = DateTimeImmutable::createFromFormat($format, $string, new DateTimeZone($z));
        $errors = DateTimeImmutable::getLastErrors();
        $out['from_format'][] = ['format' => $format, 'string' => $string, 'zone' => $z,
            'result' => false === $d ? false : $d->format(F),
            'last_errors' => $errors,
        ];
    }
}

// createFromTimestamp().
mt_srand(20261125);
$timestamps = [1359188516, 1359188516.123456, 1359188516.0, 0, 0.0, -100, -100.123456, -100.0, -0.0, 0.5, -0.5,
    0.0000005, 0.0000004, -0.0000004, 1e15, 1.5e15 + 0.25, 9.2e18, -9.2e18, 9223372036854775807, -9223372036854775807 - 1,
    9223372036854775807.0, -9223372036854775808.0, 1e20, -1e20, NAN, INF, -INF, 1.5e19, 9.3e18, -9.3e18, 1.234567890123e25,
    1e300, -1e-300, 123.9999995, 123.9999994, -123.9999995];
for ($i = 0; $i < 300; ++$i) {
    $timestamps[] = (mt_rand(-2000000000, 2000000000) + mt_rand(0, 999999) / 1000000) * (mt_rand(0, 1) ? 1 : -1);
    $timestamps[] = mt_rand(-4000000000, 4000000000) / mt_rand(1, 1000);
}
foreach ($timestamps as $t) {
    $out['timestamps'][] = ['value' => num($t), 'int' => is_int($t), 'result' => attempt(static fn () => DateTimeImmutable::createFromTimestamp($t)->format(F))];
}

// Setters.
$setterBases = [[1477787400, 0, 'Europe/Paris'], [1477791000, 250000, 'Europe/Paris'], [1478413800, 0, 'America/New_York'],
    [1478410200, 0, 'America/New_York'], [1264690800, 123456, 'UTC'], [1709208000, 5, '+05:30'], [1458963000, 0, 'Europe/Paris'],
    [1459036800, 0, 'Europe/Paris']];
$ops = [['setTime', [10, 0]], ['setTime', [2, 30]], ['setTime', [1, 30]], ['setTime', [2, 30, 15, 500]], ['setTime', [24, 0]],
    ['setTime', [-1, 0]], ['setTime', [25, 61, 61, 1000001]], ['setTime', [0, 0, 0, -1]], ['setDate', [2016, 10, 30]],
    ['setDate', [2016, 11, 6]], ['setDate', [2016, 3, 27]], ['setDate', [2016, 2, 30]], ['setDate', [2016, 0, 0]],
    ['setDate', [2016, 13, 1]], ['setDate', [-5, 1, 1]], ['setDate', [10000, 1, 1]], ['setISODate', [2016, 1]],
    ['setISODate', [2016, 1, 7]], ['setISODate', [2020, 53, 7]], ['setISODate', [2021, 53, 1]], ['setISODate', [2016, 0, 0]],
    ['setISODate', [2016, 60, 10]], ['setISODate', [2016, 43, 7]], ['setTimestamp', [0]], ['setTimestamp', [-1]],
    ['setTimestamp', [1477789200]], ['setMicrosecond', [0]], ['setMicrosecond', [999999]], ['setMicrosecond', [1000000]],
    ['setMicrosecond', [-1]], ['setTimezone', ['Asia/Tokyo']], ['setTimezone', ['+01:00']], ['setTimezone', ['Z']]];
foreach ($setterBases as $i => [$ts, $us, $zone]) {
    $base = (new DateTimeImmutable('@'.$ts))->setTimezone(new DateTimeZone($zone))->setMicrosecond($us);
    $out['setter_bases'][] = ['timestamp' => $ts, 'microsecond' => $us, 'zone' => $zone, 'date' => $base->format(F)];
    foreach ($ops as [$method, $args]) {
        $call = static fn ($d) => $d->$method(...('setTimezone' === $method ? [new DateTimeZone($args[0])] : $args))->format(F);
        $out['setters'][] = ['base' => $i, 'method' => $method, 'args' => $args,
            'native' => attempt(static fn () => $call($base)),
        ];
    }
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_THROW_ON_ERROR), "\n";
