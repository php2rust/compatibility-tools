<?php
// IntlDateFormatter::parse() with the RELATIVE_* date types on ICU 78.3
// (crates/php2rs-compatibility-tools/tests/intl_format/data/date_relative_parse.json,
// scripts/record.sh intl-format-date-relative-parse, the php-icu78 service).
//
// For each locale: the formatter [date type, time type, zone, setLenient()
// or null] and answers [text, offset, result, offset after, getErrorCode()].
// A result is false, ["now", days] (the current time, days from today),
// ["day", days, second of the day] (from today's midnight in the zone), or
// a timestamp (the texts' own dates are of 2010). One locale of 5, or all
// of them with the argument `all`.

ini_set('display_errors', 'stderr');
date_default_timezone_set('UTC');

const AT = 1265169906;
$cases = [];
foreach (ResourceBundle::getLocales('') as $n => $locale) {
    if ($n % 5 && 'all' !== ($argv[1] ?? null)) {
        continue;
    }
    $short = new IntlDateFormatter($locale, 3, -1, 'UTC');
    $relative = new IntlDateFormatter($locale, 131, -1, 'UTC');
    $words = [];
    foreach (range(-3, 3) as $day) {
        $text = $relative->format(time() + $day * 86400);
        if ($text !== (new IntlDateFormatter($locale, 3, -1, 'UTC', IntlDateFormatter::TRADITIONAL))->format(time() + $day * 86400)) {
            $words[$day] = $text;
        }
    }
    foreach ([-1, 0, 1, 2, 3] as $i => $time) {
        $type = 128 + ($n + $i) % 4;
        $zone = ['UTC', 'Asia/Tokyo', 'Pacific/Pago_Pago'][($n + $i) % 3];
        $lenient = [null, null, true, false][($n + 2 * $i) % 4];
        $formatter = new IntlDateFormatter($locale, $type, $time, $zone);
        null === $lenient || $formatter->setLenient($lenient);
        // The time and what joins it, from the text of the absolute type.
        $absolute = new IntlDateFormatter($locale, $type - 128, $time, $zone);
        $plain = $formatter->format(AT);
        $date = (new IntlDateFormatter($locale, $type - 128, -1, $zone))->format(AT);
        $clock = -1 === $time ? '' : (new IntlDateFormatter($locale, -1, $time, $zone))->format(AT);
        $texts = [[$plain, 0], ['x '.$plain, 0], ['x '.$plain, 2], [$clock, 0], [' '.$plain, 0], [$plain.' x', 0], [$absolute->format(AT), 0]];
        foreach ($words as $day => $word) {
            $text = -1 === $time ? $word : str_replace($date, $word, $plain);
            $all = [[$text, 0], [$word.' '.$clock, 0], [$clock.' '.$word, 0]];
            if (in_array($day, [-1, 1, 2], true)) {
                array_push($all, [' '.$text, 0], ['x '.$text, 0], ['x '.$text, 2], [$text.' x', 0], [mb_strtoupper($text), 0], [$text, strlen(mb_substr($text, 0, 1))], [$word, 0], [$word.', ', 0], [$word.$clock, 0], [$plain.' '.$word, 0], [$text.' '.($words[0] ?? ''), 0]);
            }
            array_push($texts, ...$all);
        }
        $answers = [];
        foreach ($texts as [$text, $offset]) {
            do {
                $now = time();
                $end = $offset;
                $result = $formatter->parse($text, $end);
            } while (time() !== $now);
            $midnight = (new DateTimeImmutable('today', new DateTimeZone($zone)))->getTimestamp();
            if (is_int($result) && abs($result - $midnight) < 10 * 86400) {
                $result -= $midnight;
                $result = -1 === $time
                    ? ['now', (int) floor($result / 86400)]
                    : ['day', (int) floor($result / 86400), ($result % 86400 + 86400) % 86400];
            }
            $answers[] = [$text, $offset, $result, $end, $formatter->getErrorCode()];
        }
        $cases[] = ['locale' => $locale, 'formatter' => [$type, $time, $zone, $lenient], 'answers' => $answers];
    }
}
echo json_encode(['icu' => INTL_ICU_VERSION, 'cases' => $cases], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
