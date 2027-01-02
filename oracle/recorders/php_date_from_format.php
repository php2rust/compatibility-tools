<?php
// createFromFormat() with random formats and texts, for
// crates/php2rs-compatibility-tools/tests/date/data/from_format.json
// (scripts/record.sh date-from-format).
//
// Each text is a date that date() writes in the format, unchanged or with
// a character added, removed or changed; the formats are the manual's
// examples, the DATE_* constants and random lists of the documented format
// characters.
//
// Usage: php php_date_from_format.php [SEED [COUNT]]. Each answer is
// [format, text, date, getLastErrors()], both base64 when not UTF-8 free:
// the date in "Y-m-d H:i:s.u e" and its timezone_type, or null. A date that
// depends on the clock (another answer with another "now") is left out: the
// fields it does not read are found by the reset characters, so each format
// that reads no reset is recorded only when it names a year, a month, a day
// and an hour, or a timestamp.

$seed = (int) ($argv[1] ?? 1);
$count = (int) ($argv[2] ?? 6000);
mt_srand($seed);
date_default_timezone_set('Europe/Paris');

$formats = [
    'Y-m-d', '!Y-m-d', 'Y-m-d|', 'Y-m-d H:i:s', '!d/m/Y', '!H\h i\m s\s', 'Y-m-!d H:i:s', '!i', 'Y-m-d H:i:s.u',
    'D, d M Y H:i:s O', 'l, d-M-y H:i:s T', DATE_ATOM, DATE_COOKIE, DATE_RFC822, DATE_RFC850, DATE_RFC1036, DATE_RFC1123,
    DATE_RFC7231, DATE_RFC2822, DATE_RFC3339, DATE_RFC3339_EXTENDED, DATE_RSS, DATE_W3C, 'U', 'U.u', 'Y-z', 'z Y', 'z-Y',
    '!z Y', 'jS F Y H:i', '!jS M y', 'Y-m-d ?? H', 'Y-m-d * H:i:s', 'Y-m-d#H:i:s', 'X-m-d H', 'x-m-d H', 'Y-m-d H+',
    'Y-m-d g:i A', 'Y-m-d A g:i', 'Y-m-d h:i:s a', 'D Y-m-d H', 'D d M|', '!D', '!l d', 'Y-m-d H:i e', 'Y-m-d H:i T',
    'Y-m-d H:i p', 'v Y-m-d H', 'Y-m-d H:i:s.v', 'YmdHis', 'Ymd|', 'ymd|', 'U e', 'e U', 'U|', '!U', 'U Y', 'Y U',
];
$letters = str_split('dDjlSzFMmnyYXxaAghGHisuveOPTpU');
$others = [' ', ' ', '-', ':', '/', '.', ',', ';', '(', ')', '!', '|', '+', '?', '*', '#', '\T', '\\\\', '\d', '_', '1', '&', "\t", 'q', 'B', 'c', 'N', 'W', 't', 'L', 'I', 'Z', 'r', 'o', 'w', 'E'];
$zones = ['UTC', 'Europe/Paris', 'America/New_York', 'Asia/Tokyo', '+05:30', '-02:00', 'EST', 'CEST', 'A', 'Z', '+01:23:45'];
$noise = str_split(" -:/.,;()!|+?*#T0123456789abdehimnprstuzAMPZ\\_@\t");
$pick = fn (array $list) => $list[mt_rand(0, count($list) - 1)];

$change = function (string $text) use ($pick, $noise): string {
    $at = mt_rand(0, strlen($text));

    return match (mt_rand(0, 6)) {
        0 => substr($text, 0, $at).$pick($noise).substr($text, $at),
        1 => substr($text, 0, $at).substr($text, $at + 1),
        2 => substr($text, 0, $at).$pick($noise).substr($text, $at + 1),
        3 => substr($text, 0, $at),
        4 => strtoupper($text),
        5 => strtolower($text),
        6 => $text.$pick($noise),
    };
};

$answer = function (string $format, string $text): array {
    $date = DateTimeImmutable::createFromFormat($format, $text);
    $errors = DateTimeImmutable::getLastErrors();

    return [$date ? [$date->format('Y-m-d H:i:s.u e'), ((array) $date)['timezone_type']] : null, $errors ?: null];
};

$fixed = function (string $format): bool {
    // an escaped character reads no field
    $format = preg_replace('/\\\\./s', '', $format);

    return preg_match('/[!|]/', $format)
        || (preg_match('/[yYxX]/', $format) && preg_match('/[mnMF]/', $format) && preg_match('/[dj]/', $format) && preg_match('/[HGhgisuv]/', $format))
        || (preg_match('/[yYxX]/', $format) && preg_match('/z/', $format) && preg_match('/[HGhgisuv]/', $format));
};

$cases = [];
$seen = [];
for ($i = 0; $i < $count; ++$i) {
    if ($i % 3) {
        $format = $pick($formats);
        if (0 === mt_rand(0, 4)) {
            $format = $change($format);
        }
    } else {
        $format = '';
        for ($j = mt_rand(1, 7); $j > 0; --$j) {
            $format .= $pick($letters);
            if (mt_rand(0, 2)) {
                $format .= $pick($others);
            }
        }
    }
    $zone = $pick($zones);
    $date = (new DateTimeImmutable('@'.mt_rand(-3000000000, 5000000000)))->setTimezone(new DateTimeZone($zone))->modify('+'.mt_rand(0, 999999).' usec');
    $text = $date->format(strtr($format, ['!' => '', '|' => '', '+' => '\x', '*' => '\a\b', '#' => '/', '?' => '\?', 'B' => '\B', 'q' => '\q']));
    for ($j = mt_rand(0, 2); $j > 0; --$j) {
        $text = $change($text);
    }
    if (str_contains($text, "\0") || isset($seen["$format\0$text"]) || !$fixed($format)) {
        continue;
    }
    $seen["$format\0$text"] = true;
    $cases[] = [$format, $text, ...$answer($format, $text)];
}
$lines = array_map(fn ($case) => json_encode($case, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), $cases);
echo "{\"zone\":\"Europe/Paris\",\"cases\":[\n".implode(",\n", $lines)."\n]}\n";
