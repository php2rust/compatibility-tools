<?php
// What PHP reads in a date text, for
// crates/php2rs-compatibility-tools/tests/date/data/date_texts.json
// (scripts/record.sh date-texts).
//
// The texts are the examples of the manual's page "Supported Date and Time
// Formats", variations of them, and random texts of a fixed seed: words and
// numbers of the documented formats in any order, and examples with a
// character added, removed or changed.
//
// Usage: php php_date_texts.php [SEED [COUNT]]. Each answer is
// [text, date_parse, modify, new, interval, add]:
// - date_parse: the array of date_parse() without the values of an empty
//   answer (false fields, no warnings, no errors), or, when it has an
//   error, also "message", the constructor's message;
// - modify: $base->modify($text) for each date of "bases";
// - new: new DateTimeImmutable($text, Europe/Paris), when the text has a
//   year, so the answer does not depend on the clock; else null.
// - interval: the fields y, m, d, h, i, s and f (in microseconds) of
//   DateInterval::createFromDateString($text), or the message of its
//   exception;
// - add: $base->add() of that interval.
// A text with an error has only the first two.

const F = 'Y-m-d H:i:s.u e';

$bases = [
    ['2020-02-29 13:14:15.678901', 'UTC'],
    ['2021-03-28 01:30:00', 'Europe/Paris'],
    ['2023-12-31 23:59:59', 'America/New_York'],
    ['2022-07-13 00:00:00', '+02:00'],
];

$examples = [
    // time formats
    '4 am', '5PM', '4:08 am', '7:19P.M.', '4:08:37 am', '7:19:19P.M.', '4:08:39:12313am', '4:08:39.12313am', '04:08', '19.19',
    'T23:43', '0408', 't1919', 'T2343', '04.08.37', 't19:19:19', '040837', 'T191919', '040837CEST', 'T191919-0700', '04.08.37.81412',
    '19:19:19.532453', 'CEST', 'Europe/Amsterdam', '+0430', 'GMT-06:00', '12 am', '12 pm', '12:30 am', '12:30pm', '0 am', '13 pm',
    '4am CEST', '4 a.m. tomorrow', '04:08:37 +02:00', '4:08:37 Europe/Paris', '4.08', '4.08.37', '24:00', '23:59:60', '1.1',
    // dates
    '5/12', '10/27', '12/22/78', '1/17/2006', '1/17/6', '2008/6/30', '1978/12/22', '2008-6', '2008-06', '1978-12', '2008-6-30',
    '78-12-22', '8-6-21', '30-6-2008', '22.12.1978', '30.6.08', "22\t12.78", '30-June 2008', '22DEC78', '14 III 1879', 'June 2008',
    'DEC1978', 'March 1879', '2008 June', '1978-XII', '1879.MArCH', 'July 1st, 2008', 'April 17, 1790', 'May.9,78', 'July 1st,',
    'Apr 17', 'May.9', '1 July', '17 Apr', '9.May', 'May-09-78', 'Apr-17-1790', '78-Dec-22', '1814-MAY-17', '1978', '2008', '-81120',
    '+20192', 'March', 'jun', 'DEC', '15810726', '19780417', '18140517', '2008/06/30', '08-06-30', '-0002-07-26', '+1978-04-17',
    '1814-05-17', '-81120-02-26', '+20192-04-17', '2008-06-31', '2008-00-00', '0000-00-00', '7th', '22nd', '31', '1st March 2020',
    '3rd of March', '2nd', '10th', '10th March', '10.09.', '10.09', '1.2.', '5/12 10:00', 'Sat 5/12', '10th 10:00',
    // compound
    '2022-06-02T16:58:35+00:00', 'Thursday, 02-Jun-2022 16:58:35 UTC', '2022-06-02T16:58:35+0000', 'Thu, 02 Jun 22 16:58:35 +0000',
    'Thursday, 02-Jun-22 16:58:35 UTC', 'Thu, 02 Jun 2022 16:58:35 GMT', '2022-06-02T16:58:35.698+00:00', '10/Oct/2000:13:55:36 -0700',
    '2008:08:07 18:11:31', '2008W27', '2008-W28', '2008W273', '2008-W28-3', '2008W530', '2009W01', '2008-W28-0', '2008-W28-7', '2008w27',
    '2008-08-07 18:11:31', '2008.197', '2008197', '2008.366', '2007366', '2008-07-01T22:35:17.02', '2008-07-01T22:35:17.03+08:00',
    '@1215282385', '@1607974647.503686', '@-1.5', '@-0.5', '@1 +1 day', 'tomorrow @86400', '@1.1234567', '20080701T22:38:07',
    '20080701T9:38:07', '20080701t223807', '20080701T093807', '2008-7-1T9:3:37', '20080701T22', '20080701 2238', '20080701T2238',
    // relative
    'yesterday 14:00', 'midnight', 'today', 'now', 'noon', 'yesterday noon', 'tomorrow', 'tomorrow 11:00', '11:00 tomorrow',
    'back of 7pm', 'back of 15', 'front of 5am', 'front of 23', 'back of 24', 'front of 0', 'back of 7', 'front of 12am',
    'first day of January 2008', 'last day of next month', 'first sat of July 2008', 'last sat of July 2008', '+5 weeks', '12 day',
    '-7 weekdays', 'fifth day', 'second month', 'last day', 'previous year', '2 days ago', '8 days ago 14:00', '2 months 5 days ago',
    '2 months ago 5 days', 'Monday', 'Monday next week', 'sunday next week', 'next week sunday', 'tuesday last week', 'this week',
    'next week', 'last week', '+1 week', '+1 week monday', '1 wednesday july 23rd, 2008', '+1 week wednesday july 23rd, 2008',
    'first wednesday july 23rd, 2008', '+1 week first wednesday july 23rd, 2008', 'first wednesday of july 23rd, 2008',
    'first tuesday of july 2008', 'first tuesday july 2008', 'last wed of july 2008', 'last wed july 2008', '+1.5 hours', '+-2 days',
    '--2 days', '-+2 days', '+1 weekday', '+2 weekdays', '+3 weekdays', '+5 weekdays', '+6 weekdays', '+10 weekdays', '-1 weekday',
    '-2 weekdays', '-5 weekdays', '-6 weekdays', '-10 weekdays', '0 weekdays', '3 weekdays ago', 'next weekday', 'last weekday',
    'third weekday', 'first weekday of next month', 'weekday', 'weekdays', '+1 monday', '+2 monday', '-1 monday', '2 tuesdays', '+1 mon ago',
    'monday ago', 'last monday ago', '+1 forthnight', '+1 forthnights', '1 fortnight ago', 'sixth week', 'first week', 'second week ago',
    'eighth month', 'twelfth hour', 'this month', 'this day', 'this monday', 'this friday', 'next sat', 'last sat', 'previous sun',
    'saturday this week', 'sat', 'sun', 'first day', 'first day of', 'last day of', 'last day of feb', 'last day of 2024-02',
    'first monday', 'third friday of january 2024', 'last friday of', 'next monday of', 'this monday of', 'noon tomorrow', 'today noon',
    '+1 day noon', 'noon +1 day', '1 month ago first day of', '+1 weekday 10:00', 'tues', 'wednes', 'thur', 'thurs', 'tuesday', 'mondays',
    'sept', 'sep 2020', 'sept 5', 'i', 'v 2020', 'x', '5 xii', '5 xii 1999', 'I', 'IX', 'xiii', '2008-06-32', '2008-13-01', '25:00',
    '10:60', '10:00:61', '32 january', 'january 32', '13/13/2020', 'last day of last day of', 'first monday of second monday of',
    // zones and mistakes
    'GMT+2', 'UTC+3', 'GMT+02:30', 'UTC+0330', '(CET)', '10:00 (CET)', '10:00 (PDT)', '+01:23:45', 'Etc/GMT+5', 'Etc/GMT-14',
    '10:00 Etc/GMT-14', 'EST5EDT', 'America/Port-au-Prince', 'America/Argentina/Buenos_Aires', 'foo', 'Foo/Bar', '(foo)', 'utc utc utc',
    '10:00 11:00', '2020-01-01 2020-01-02', '+1', '-', '+', '.', ',', '/', ':', '1 2 3', 'a', 'z', 'T', 't', '!', '10:00!', '2020-01-01;',
    '  2020-01-01', '2020-01-01  ', "2020-01-01\n", "\n2020-01-01", "2020-01-01\n10:00", '2020-01-01,10:00', '2020-01-01.10:00',
    '', ' ', "\t", '0', '00', '000', '0000', '00000', '1', '12', '123', '1234', '12345', '123456', '1234567', '12345678', '123456789',
    '1234567890', '12345678901234', '2460', '2400', '2359', '9999', '1960', '1959', '2020 10:00', '10:00 2020', '10:00 1959', '2020 1959',
    '9999999999999999999999 days', '+9223372036854775807 days', 'back of', 'front of 25', 'back of 7:30', 'of', 'ago', 'at 10:00', 'on monday',
    "+1 \u{b5}s", "+3 \u{b5}sec", "2 \u{b5}secs", '+1 usec', '3 msecs ago', '+1 week 2 days 4 hours 2 seconds', 'Sat, 13 Mar 2010 11:30 UTC',
    '2010-W10-6 11:30', 'Mon Jan 2 15:04:05 2006', 'Mon Jan 02 15:04:05 -0700 2006', '02 Jan 06 15:04 MST', 'Jan _2 15:04:05', '3:04PM',
    '2006-01-02T15:04:05.999999999Z07:00', '2006-01-02 15:04:05 -0700 MST', '1 January 2020 5pm', 'January 1 2020 5pm', '5pm January 1 2020',
    'noon 1 jan', '2020-1-1 5 pm', 'dec 25 noon', 'dec 25 5pm', 'dec 25th 5 pm', '25 dec 5pm', '25 dec 2020 5pm',
];

$words = ['now', 'today', 'midnight', 'noon', 'tomorrow', 'yesterday', 'ago', 'back of', 'front of', 'back of 5pm', 'front of 17', 'of', 'at',
    'next', 'last', 'previous', 'this', 'first', 'second', 'third', 'sixth', 'twelfth', 'weekday', 'weekdays', 'ms', 'msec', 'usec', 'sec', 'min',
    'minutes', 'hour', 'day', 'days', 'week', 'weeks', 'fortnight', 'forthnight', 'month', 'months', 'year', 'am', 'pm', 'a.m.', 'P.M.', 'utc',
    'UTC', 'GMT', 'z', 'Z', 't', 'T', 'sept', 'sep', 'tues', 'wednes', 'thurs', 'I', 'ii', 'IV', 'v', 'VIII', 'x', 'XII', 'monday', 'tue', 'Wed',
    'thursday', 'fri', 'Saturday', 'sun', 'January', 'feb', 'MAR', 'april', 'may', 'Jun', 'august', 'oct', 'December', 'CEST', 'est', 'EDT',
    'Europe/Paris', 'America/New_York', 'America/Port-au-Prince', 'Japan', 'foo', 'Foo/Bar', 'W', 'W12', 'st', 'nd', 'rd', 'th', 'first day of',
    'last day of', 'first monday of', 'last fri of', 'next week', 'last month', 'this friday', 'third tuesday', '+02:00', '-0530', '+3', 'GMT+2',
    '-01:30:15', '10:30', '5:07:09', '23:59:59.123456', '1030', 't0930', '10.30', '2020', '1999', '1960', '20200131', '2020-02-30', '2020-06',
    '2021/3/4', '3/4', '3/4/21', '3.4.2021', '3.4.21', '3-4-2021', '21-03-04', '2020W101', '2020-W53', '2020.045', '2020366', '@86400', '@-1.25',
    '+1', '-2', '+-3', '1', '2', '7', '12', '30', '31', '32', '45', '99', '123', '1st', '22nd', '13th', '0', '00', '007', '12345', '987654'];
$seps = [' ', ' ', ' ', ' ', ' ', '', '', '-', '.', ',', ', ', "\t", '/', ':', '  ', '+', ' -'];

mt_srand((int) ($argv[1] ?? 20261229));
$count = (int) ($argv[2] ?? 6000);
$texts = array_fill_keys($examples, true);
$chars = str_split("0123456789 -+./:,abdehmnpstuwxyzTWZAP()@\t");
$pick = static fn (array $list) => $list[mt_rand(0, count($list) - 1)];
$known = count($texts);
while (count($texts) < $known + $count) {
    if (mt_rand(0, 2) < 2) {
        $text = $pick($words);
        for ($n = mt_rand(1, 4); $n > 0; --$n) {
            $text .= $pick($seps).$pick(mt_rand(0, 5) ? $words : $examples);
        }
    } else {
        $text = $pick($examples);
        for ($n = mt_rand(1, 2); $n > 0; --$n) {
            $at = mt_rand(0, strlen($text));
            $text = match (mt_rand(0, 2)) {
                0 => substr($text, 0, $at).$pick($chars).substr($text, $at),
                1 => substr($text, 0, $at).substr($text, $at + 1),
                2 => substr($text, 0, $at).$pick($chars).substr($text, $at + 1),
            };
        }
    }
    // Most random texts have an error: one in six of those stays.
    if (preg_match('//u', $text) && (!date_parse($text)['error_count'] || !mt_rand(0, 5))) {
        $texts[$text] = true;
    }
}

$bases = array_map(static fn ($b) => new DateTimeImmutable($b[0], new DateTimeZone($b[1])), $bases);
echo '{"bases":', json_encode(array_map(static fn ($b) => $b->format(F), $bases)), ",\n\"texts\":[\n";
$first = true;
foreach ($texts as $text => $_) {
    $text = (string) $text;
    $p = date_parse($text);
    $keep = [];
    foreach ($p as $key => $value) {
        if ('relative' === $key) {
            $value = array_filter($value, static fn ($v) => 0 !== $v);
            // An array without values says that there is a relative part.
            $keep[$key] = (object) $value;
        } elseif (is_array($value)) {
            $value && $keep[$key] = (object) $value;
        } elseif (false !== $value && !in_array($key, ['warning_count', 'error_count'], true) || in_array($key, ['warning_count', 'error_count'], true) && $value) {
            $keep[$key] = $value;
        }
    }
    if (isset($keep['fraction'])) {
        $keep['fraction'] = (int) round($keep['fraction'] * 1e6);
    }
    $row = [$text];
    if ($p['error_count']) {
        try {
            new DateTimeImmutable($text);
        } catch (Throwable $e) {
            $keep['message'] = $e->getMessage();
        }
        $row[] = (object) $keep;
    } else {
        $row[] = (object) $keep;
        $row[] = array_map(static fn ($b) => $b->modify($text)->format(F), $bases);
        $row[] = in_array(false, [$p['year'], $p['month'], $p['day']], true) ? null : (new DateTimeImmutable($text, new DateTimeZone('Europe/Paris')))->format(F);
        try {
            $i = DateInterval::createFromDateString($text);
            $row[] = [$i->y, $i->m, $i->d, $i->h, $i->i, $i->s, (int) round($i->f * 1e6)];
            $row[] = array_map(static fn ($b) => $b->add($i)->format(F), $bases);
        } catch (Throwable $e) {
            $row[] = $e->getMessage();
        }
    }
    echo $first ? '' : ",\n", json_encode($row, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_INVALID_UTF8_SUBSTITUTE | JSON_THROW_ON_ERROR);
    $first = false;
}
echo "\n]}\n";
