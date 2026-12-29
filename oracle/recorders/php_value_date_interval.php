<?php
// Vectors of new DateInterval($duration) (scripts/record.sh
// value-date-interval): written to
// crates/php2rs-compatibility-tools/tests/value/data/date_interval.json.
//
// Each case is [duration in hexadecimal, outcome]. The outcome is
// "y m d h i s", "malformed" for "Unknown or bad format (...)", "empty" for
// "Failed to parse interval (...)", or "dates" when the interval is the
// difference of two dates.
//
// Arguments: a seed and a number of random texts (for a longer comparison;
// the recorded file has 20,000).

mt_srand((int) ($argv[1] ?? 1));
$parts = ['R5', 'R', 'R12', '/', 'P', 'P1D', 'PT2H', 'P1Y', 'P2M', 'P3W', 'P0001-02-03T04:05:06', 'P0010-12-31T24:59:59', 'P0001-13-03T04:05:06', '20200102T030405Z', '2021-01-02T03:04:05Z', '2020-01-32T03:04:05Z', ' ', '.', ',', "\n", "\t", "\0", "\r", "\v", "\f", ';', 'x', 'T', '1', '23', '12M', '4D', '5W', '6H', '7S', '8Y', 'Z', '-', ':', 'p1d', "\u{e9}", '123456789012', '1234567890123'];

function outcome(string $duration): string
{
    try {
        $i = new DateInterval($duration);
    } catch (Throwable $e) {
        return match (substr($e->getMessage(), 0, 6)) {
            'Unknow' => 'malformed',
            'Failed' => 'empty',
        };
    }

    return $i->days === false ? "$i->y $i->m $i->d $i->h $i->i $i->s" : 'dates';
}

$texts = [''];
foreach ($parts as $a) {
    $texts[] = $a;
    foreach ($parts as $b) {
        $texts[] = $a . $b;
    }
}
for ($n = 0; $n < (int) ($argv[2] ?? 20000); $n++) {
    $text = '';
    for ($i = mt_rand(1, 6); $i > 0; $i--) {
        $text .= $parts[array_rand($parts)];
    }
    $texts[] = $text;
}
// A duration: mostly right ones.
for ($n = 0; $n < (int) ($argv[2] ?? 20000) / 4; $n++) {
    $text = 'P';
    foreach (['Y', 'M', 'W', 'D', 'T', 'H', 'M', 'S'] as $sign) {
        if ($sign === 'T' ? mt_rand(0, 1) : mt_rand(0, 2) === 0) {
            $text .= ($sign === 'T' ? '' : mt_rand(0, 400)) . $sign;
        }
    }
    $texts[] = $text;
}
$cases = [];
foreach (array_unique($texts) as $text) {
    $cases[] = [bin2hex($text), outcome($text)];
}
echo json_encode(['cases' => $cases], JSON_THROW_ON_ERROR), "\n";
