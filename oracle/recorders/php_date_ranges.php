<?php
// What new DateTimeImmutable($text) says of date texts with numbers in
// and out of range, for
// crates/php2rs-compatibility-tools/tests/date/data/date_ranges.json
// (scripts/record.sh date-ranges):
//
// - grids: a text for each pair of numbers from 0 to 99 in a sprintf()
//   pattern; the answers are grouped: "ok" or "position (byte): message"
//   => the list of [first, last] ranges of 100 * a + b;
// - texts: one answer each: the date, or PHP's message; and the fields of
//   date_parse() for a text without errors.

const F = 'Y-m-d H:i:s.u P e T I';

date_default_timezone_set('UTC');

$answer = static function (string $text): string {
    try {
        new DateTimeImmutable($text);

        return 'ok';
    } catch (DateMalformedStringException $e) {
        return substr($e->getMessage(), strlen("Failed to parse time string ($text) at position "));
    }
};

$grids = [];
foreach (['2024-%02d-%02d', '2024-%02d-%02d 10:00:00', '2024-%02d-%02dT10:00:00Z', '2024/%02d/%02d', '%02d/%02d/2024', '%02d-%02d-2024', '%02d.%02d.2024',
    '%02d:%02d', '%02d:%02d:30', '2024-01-02 %02d:%02d', '2024-01-02 %02d:%02d:30', '2024-01-02T%02d:%02d', '2024-01-02T%02d:%02d:30Z', 'T%02d:%02d', '12:%02d:%02d', '2024-01-02T10:%02d:%02d',
    '%d:%d', '%d/%d/2024', '2024-%d-%d', '%d.%d.2024', '%d-%d-2024'] as $pattern) {
    $groups = [];
    for ($n = 0; $n < 10000; ++$n) {
        $key = $answer(sprintf($pattern, intdiv($n, 100), $n % 100));
        // the byte differs from text to text: keep position and message
        $key = preg_replace('/ \(.\): /s', ': ', $key);
        $last = array_key_last($groups[$key] ?? []);
        if (null !== $last && $groups[$key][$last][1] === $n - 1) {
            $groups[$key][$last][1] = $n;
        } else {
            $groups[$key][] = [$n, $n];
        }
    }
    $grids[] = ['pattern' => $pattern, 'answers' => $groups];
}

$days = ['Mon', 'Tue', 'Wednesday', 'thursday', 'FRI', 'Sat', 'Sunday'];
$texts = [];
foreach ($days as $day) {
    foreach (['%s, 15 Aug 2005 15:52:01 +0000', '%s, 15-Aug-2005 15:52:01 UTC', '%s, 15-Aug-05 15:52:01 GMT', '%s 15 Aug 2005', '%s Aug 15 2005', '%s, 15 Aug 2005 15:52:01.5 +02:00',
        '%s 2005-08-15', '2005-08-15 %s', '2005-08-15 10:00 %s', '%s 10:00 2005-08-15', '2005-08-15 next %s', '2005-08-15 last %s', '2005-08-15 this %s', '2005-08-15 %s +1 week', '2005-08-15 %s -1 day', '2005-08-15 10:00 next %s',
        '2005-08-15 +1 day %s', '2005-08-15 tomorrow %s', '2005-08-15 noon %s', '2005-08-15 %s noon', '2005-08-15 first %s of', '2005-08-15 last %s of', '2005-08-15 10:00 second %s of', '2005-08-15 10:00 first %s of next month', 'first %s of August 15 2005',
        '2005-08-15 %s next week', '2005-08-15 next week %s', '2005-08-15 10:00 %s UTC', '2005-08-15 10:00 Europe/Paris %s', '%s, 32 Aug 2005', '%s, 15 Foo 2005', '%s, 15 Aug 2005 25:00:00 +0000', '%s, 2005-13-01'] as $pattern) {
        $texts[] = sprintf($pattern, $day);
    }
}
foreach (['Jan', 'Feb', 'march', 'APR', 'May', 'June', 'Jul', 'August', 'Sep', 'Sept', 'Oct', 'November', 'Dec', 'Foo', 'Janx'] as $month) {
    foreach (['15 %s 2005', '15-%s-2005', '5 %s 2005', '05-%s-05', '15-%s-69', '15-%s-70', '15%s2005', '15. %s 2005', '15.%s.2005', '31 %s 2005', '32 %s 2005', '0 %s 2005', '15 %s 2005 10:00', '15 %s 1960', '15 %s 0001', '10:00 15 %s 2005', '2005-08-15 1 %s 2006', '15 %s 2005 UTC', '15 %s 2005 +1 day', '115 %s 2005', '%s 2005', '%s-2005', '%s 2005 10:00', '10:00 %s 0000', 'first monday of %s 2024', 'last day of %s 2024', '2005-08-15 %s 2024'] as $pattern) {
        $texts[] = sprintf($pattern, $month);
    }
}
foreach (range('a', 'z') as $letter) {
    foreach ([$letter, strtoupper($letter)] as $l) {
        array_push($texts, "2024-01-01 $l", "2024-01-01 10:00 $l", "2024-01-01T10:00:00$l", "2024-01-01 10:00:00 UTC $l", "2024-01-01 $l 10:00", "2024-01-01 $l +1 day");
    }
}
array_push($texts, '01/02/2024', '1/2/2024', '01/02/24', '01/02/69', '01/02/70', '12/31/2024 10:00', '01/02/2024 UTC', '01/02/2024 2024-01-01', '10:00 01/02/2024', '02/30/2024', '1/2/202', '1/2/20245',
    '2024-01-01 3:7', '2024-01-01 3:7:9', '2024-01-01 3:7:60', '2024-01-01 3:7:61', '2024-01-01 12:6', '2024-01-01T3:07', '2024-01-01 1:2 x', '2024-01-01 10:00 11:00', '2024-01-01 10:00 25:00', '2024-01-01T10:00 T25:00', '2024-01-01 10:00 11:61', '10:61:61',
    '2024-01-01 12:61Z', '2024-01-01 12:30:61Z', '2024-01-01 12:61:30Z', '2024-01-01T25:00:00+01:00', '2024-01-01 12:61 UTC', '2024-13', '2024-13-01 days', '2024-13 days', '2024-01-32 days', '2024-01-32 1', '2024-13-01-2024', '2024-13-1', '2024-99-99',
    '32.12.2024 10:00', '31.13.2024 10:00', '01.13.2024 10:00', '01.60.2024 10:00', '10:00 32.12.2024', '10:00 01.60.2024', '2024-01-01 13/13/2024', '201-20-44');

$out = ['grids' => $grids, 'texts' => []];
foreach (array_values(array_unique($texts)) as $text) {
    $row = ['text' => $text];
    try {
        $row['date'] = (new DateTimeImmutable($text))->format(F);
        $p = date_parse($text);
        // without a written date the answer depends on the current one
        if (false === $p['year']) {
            continue;
        }
        $row['date_parse'] = array_map(static fn (string $k) => $p[$k], ['year', 'month', 'day', 'hour', 'minute', 'second']);
    } catch (DateMalformedStringException $e) {
        $row['message'] = $e->getMessage();
    }
    $out['texts'][] = $row;
}

echo json_encode($out, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), "\n";
