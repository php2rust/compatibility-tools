<?php
// A year after a time (`Nov 6 08:49:37 1994`, the `asctime()` form), and the
// names `tues`, `wednes`, `thur` and `thurs`, which are no day names, for
// crates/php2rs-compatibility-tools/tests/date/data/year_after_time.json
// (scripts/record.sh date-year-after-time). A case is the text and the date
// in UTC, or the message of the exception. A text without a day gives only
// the year and the time (`Y H:i:s`), as its day is today.

date_default_timezone_set('UTC');

$dates = ['Nov 6', 'Nov  6', 'Feb 29', 'Dec 31', '2020-01-02', 'Nov 6 1990', '6 November 2001', '02/03/2004', ''];
$times = ['08:49', '08:49:37', '8:49 pm', '23:59:59', '00:00'];
$years = ['1994', '2010', '2020', '2459', '0000', '0094', '94', '19940', '1994x', '1994 GMT', '1994 +02:00', '+0200 1994', 'GMT 1994', '1994 2010', '1994 +1 day', '1994 10:00', '1994-01-01', '1994,'];
$words = ['tues', 'wednes', 'thur', 'thurs', 'Tues', 'Thurs'];

$cases = [];
$add = static function (string $text, string $format) use (&$cases): void {
    try {
        $cases[] = ['text' => $text, 'format' => $format, 'date' => (new DateTimeImmutable($text))->format($format)];
    } catch (Exception $e) {
        $cases[] = ['text' => $text, 'message' => $e->getMessage()];
    }
};
foreach ($dates as $date) {
    foreach ($times as $time) {
        foreach ($years as $year) {
            $add(trim("$date $time $year"), $date === '' ? 'Y H:i:s P' : 'Y-m-d H:i:s P');
        }
    }
}
foreach (['Nov 6', 'Nov  6,', 'nov.6', 'Feb 29', 'Dec 31'] as $date) {
    foreach (['24:00', '25:00', '08:60', '8:05', '08:49:61', '08:49:37.5', '20:10 UTC', '10:00+02:00', '10:00 +1 day'] as $time) {
        $add("$date $time", str_starts_with($date, 'Feb') ? 'H:i:s P' : 'm-d H:i:s.v P');
    }
}
foreach (['Sun', 'Mon', 'Sunday,'] as $day) {
    foreach (['Nov  6 08:49:37 1994', 'Nov 6 08:49:37 GMT 1994'] as $text) {
        $add("$day $text", 'Y-m-d H:i:s P');
    }
}
foreach ($words as $word) {
    foreach (['%s', '%s 10:00', '%s, 06 Nov 1994 08:49:37 GMT', '%s, 00:00:00 GMT', 'next %s', '2 %s', 'first %s of january 2027', '10:00 %s'] as $pattern) {
        $text = sprintf($pattern, $word);
        // Not `2 tues`, `2 tue` in the zone S: its answer is of today.
        if (date_parse($text)['error_count'] > 0 || date_parse($text)['year'] !== false) {
            $add($text, 'Y-m-d H:i:s P');
        }
    }
}
echo "[\n", implode(",\n", array_map(static fn (array $case): string => json_encode($case, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), $cases)), "\n]\n";
