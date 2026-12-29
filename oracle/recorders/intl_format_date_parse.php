<?php
// IntlDateFormatter::parse() on ICU 78.3, not lenient (crates/
// php2rs_compatibility_tools::intl-format/tests/data/date_parse.json, scripts/record.sh
// intl-format-date-parse, the php-icu78 service).
//
// Each formatter is made from a locale, a date type and a time type or a
// pattern, a time zone and a calendar ("gregorian": the GREGORIAN constant;
// "proleptic": an IntlGregorianCalendar whose Gregorian change is
// -PHP_FLOAT_MAX, as symfony/form's DateTimeToLocalizedStringTransformer
// makes it), then setLenient(false), or lenient with the argument `lenient`.
// Its texts are the fixed texts below
// and, per instant, what the formatter writes, with spaces, case, digits
// and ends changed.
//
// Each answer is [text, result, position, error code]: result is what
// parse($text, $position) returns (an int, ["f", repr] for a float, or
// false); position is the offset after the call; the error code is
// getErrorCode(), the same as intl_get_error_code(). "errors" maps each
// code met to getErrorMessage().

ini_set('display_errors', 'stderr');
ini_set('serialize_precision', '-1');
define('LENIENT', 'lenient' === ($argv[1] ?? null));
Locale::setDefault('en_US');
date_default_timezone_set('UTC');

$styles = ['FULL' => IntlDateFormatter::FULL, 'LONG' => IntlDateFormatter::LONG, 'MEDIUM' => IntlDateFormatter::MEDIUM, 'SHORT' => IntlDateFormatter::SHORT, 'NONE' => IntlDateFormatter::NONE];

$patterns = [
    'yyyy-MM-dd HH:mm:ss', 'yyyy-MM-dd HH:mm:00', 'yyyy-MM-dd HH:mm', 'yyyy-MM-dd HH', 'yyyy-MM-dd', 'yyyy-MM', 'yyyy', 'yy', 'y',
    'dd-MM-yyyy', 'dd/MM/yyyy', 'dd.MM.yyyy', 'd.M.yy', 'HH:mm:ss', 'HH:mm:00', 'HH:mm', 'HH', 'H:m:s', 'MM*yyyy*dd HH|mm|ss', 'MM*yyyy*dd', 'MMyyyydd',
    "'day': dd 'month': MM 'year': yyyy", "y-MM-dd y'w'w", 'y-MM-dd', 'dd.MMMM.yy', 'dd.MMM.yy', 'MMM', 'MMMM', 'MMMMM', 'LLL', 'LLLL', 'MM', 'M', 'dd', 'd',
    'EEEE, d MMMM y', 'EEE, d MMM y', 'E dd.MM.yyyy', 'h:mm a', 'hh:mm:ss a', 'K:mm a', 'k:mm', 'HH:mm:ss.SSS', "yyyy-MM-dd'T'HH:mm:ss",
    'HH:mm:ss z', 'HH:mm:ss zzzz', 'HH:mm:ss Z', 'HH:mm:ss ZZZZ', 'HH:mm:ss ZZZZZ', 'HH:mm:ss O', 'HH:mm:ss OOOO', 'HH:mm:ss VV', 'HH:mm:ss xxx', 'HH:mm:ss XXX',
    'G y', 'D yyyy', 'w yyyy', "Y-'W'ww", 'Q yyyy', 'QQQ yyyy', 'u', "yyyy'年'M'月'd'日'", 'a', 'mm:ss', 'ss', 'S',
];

$instants = [
    1265169906,  // 2010-02-03 04:05:06
    0,           // 1970-01-01
    265161600,   // 1978-05-28
    1484006400,  // 2017-01-10
    -12244089600, // 1582-01-01
    -5694969600, // 1789-07-14
    1711886400,  // 2024-03-31 12:00
    946684799,   // 1999-12-31 23:59:59
    951782400,   // 2000-02-29
    1700000000,  // 2023-11-14 22:13:20
    -62135596800, // 0001-01-01
    253402300799, // 9999-12-31 23:59:59
];

$fixed = [
    '', ' ', '0', '1', '12345', '20107', 'foo', 'x2010', '2010x', '2010-02-03', '2010-02-03 ', ' 2010-02-03', '2010-2-3', '2010-02', '2010', '10', '03.02.10', '03.02.2010',
    '3.2.2010', '03.02.10, 04:05', '03.02.2010, 04:05', '03.02.2010, 04:05:06', '03.02.2010, 04:05:06 UTC', '03.02.2010, 04:05:06 GMT+00:00', '03.02.2010, 04:05:06 GMT',
    '3. Februar 2010', '3. Februar 2010 um 04:05', 'Mittwoch, 3. Februar 2010', 'Mittwoch, 3. Februar 2010 um 04:05', '31.04.10 04:05', '31.04.2010', '29.02.2010', '29.02.2012',
    'Feb 3, 2010, 04:05 AM', "Feb 3, 2010, 04:05\u{202f}AM", 'Feb 3, 2010, 4:05 AM', 'Feb 3, 2010', 'February 3, 2010', 'Wednesday, February 3, 2010', '2/3/10', '2/3/10, 4:05 AM',
    '04:05', '04:05:06', '04:05:06 UTC', '4:05', '24:00', '25:00', '04:60', '04:05:60', '1789-07-14', '1582-01-01', '1582-10-10', '0001-01-01', '0000-01-01', '-0001-01-01',
    '20107-03-21', '20107-03-21 12:34:56', '9999-12-31', '10000-01-01', '2024-03-31 2024w14', '2024-03-31 2024w13', '02*2010*03 04|05|06', '02*2010*03', '28/05/1978',
    'day: 28 month: 05 year: 1978', '28.May.78', '28.Mai.78', '28.Mai 1978', '06*2010*02', '06*2010*31', '02*2010*30', '022010 03', '02201003', 'Jan', 'January', 'Januar', 'janv.',
    'AM', 'PM', 'am', 'pm', '12:00 AM', '12:00 PM', '0:00 AM', '13:00 PM', '2010-02-03T04:05:06', '2010-02-03T04:05:06Z', '04:05:06 +0100', '04:05:06 +01:00', '04:05:06 Europe/Berlin',
    '١٢:٣٠', '۱۴۰۲', '٢٠١٠-٠٢-٠٣', '２０１０-０２-０３', "03.02.2010,\u{a0}04:05", '03.02.2010  04:05', "03.02.2010\t04:05", '03.02.2010,04:05', '03-02-2010',
];

function result($r)
{
    return is_float($r) ? ['f', var_export($r, true)] : $r;
}

function variants(string $text): array
{
    $out = [$text];
    $out[] = str_replace(["\u{202f}", "\u{a0}", "\u{2009}"], ' ', $text);
    $out[] = mb_strtoupper($text);
    $out[] = mb_strtolower($text);
    $out[] = mb_substr($text, 0, -1);
    $out[] = $text.'x';
    $out[] = $text.' x';
    $out[] = ' '.$text;
    $out[] = $text.' ';
    $out[] = preg_replace('/(?<!\d)0(\d)/u', '$1', $text);
    $out[] = preg_replace('/\d/u', '9', $text, 1);
    $out[] = preg_replace('/ +/u', '  ', $text);
    $out[] = preg_replace('/(\d{2})(\d{2})(?!\d)/u', '$2', $text, 1);
    return $out;
}

function formatter(string $locale, $date, $time, ?string $pattern, string $zone, string $calendar): ?IntlDateFormatter
{
    try {
        if ('proleptic' === $calendar) {
            $cal = new IntlGregorianCalendar(new DateTimeZone($zone), $locale);
            $cal->setGregorianChange(-PHP_FLOAT_MAX);
        } else {
            $cal = IntlDateFormatter::GREGORIAN;
        }
        $f = new IntlDateFormatter($locale, $date, $time, new DateTimeZone($zone), $cal, $pattern ?? '');
    } catch (Throwable $e) {
        return null;
    }
    $f->setLenient(LENIENT);

    return $f;
}

$errors = [];
$cases = [];

$run = static function (string $locale, string $dateName, string $timeName, ?string $pattern, string $zone, string $calendar, array $instants, array $extra) use ($styles, &$errors, &$cases) {
    $f = formatter($locale, $styles[$dateName], $styles[$timeName], $pattern, $zone, $calendar);
    if (null === $f) {
        return;
    }
    $texts = [];
    foreach ($instants as $ts) {
        $written = $f->format($ts);
        if (false === $written) {
            continue;
        }
        foreach (variants($written) as $t) {
            $texts[$t] = true;
        }
    }
    foreach ($extra as $t) {
        $texts[$t] = true;
    }
    $answers = [];
    foreach (array_keys($texts) as $t) {
        $t = (string) $t;
        $pos = 0;
        $r = $f->parse($t, $pos);
        $code = $f->getErrorCode();
        $errors[$code] = $f->getErrorMessage();
        $answers[] = [$t, result($r), $pos, $code];
    }
    $cases[] = [
        'locale' => $locale,
        'date' => $dateName,
        'time' => $timeName,
        'pattern' => $pattern,
        'zone' => $zone,
        'calendar' => $calendar,
        'actual_pattern' => $f->getPattern(),
        'answers' => $answers,
    ];
};

$locales = ['en', 'en_US', 'en_GB', 'de', 'de_AT', 'de_DE', 'de_CH', 'fr', 'es_ES', 'it', 'nl', 'pt_BR', 'ru', 'pl', 'ja', 'zh', 'ar', 'he', 'fa_IR'];
foreach ($locales as $locale) {
    foreach ($styles as $dateName => $_) {
        foreach ($styles as $timeName => $_) {
            $run($locale, $dateName, $timeName, null, 'UTC', 'proleptic', $instants, $fixed);
        }
    }
    foreach ($patterns as $pattern) {
        $run($locale, 'MEDIUM', 'SHORT', $pattern, 'UTC', 'proleptic', $instants, $fixed);
    }
}

// Other zones and the plain Gregorian calendar (Julian before October 1582).
foreach (['en_US', 'de_AT', 'de_DE'] as $locale) {
    foreach (['America/New_York', 'Europe/Berlin', 'Asia/Hong_Kong', 'Australia/Lord_Howe'] as $zone) {
        foreach (['FULL', 'LONG', 'MEDIUM', 'SHORT'] as $timeName) {
            $run($locale, 'MEDIUM', $timeName, null, $zone, 'proleptic', $instants, $fixed);
        }
        foreach (['yyyy-MM-dd', 'yyyy-MM-dd HH:mm:ss', 'HH:mm:ss zzzz', 'HH:mm:ss VV', 'HH:mm', 'MM*yyyy*dd HH|mm|ss'] as $pattern) {
            $run($locale, 'MEDIUM', 'SHORT', $pattern, $zone, 'proleptic', $instants, $fixed);
        }
    }
    foreach (['FULL', 'LONG', 'MEDIUM', 'SHORT'] as $dateName) {
        $run($locale, $dateName, 'NONE', null, 'UTC', 'gregorian', $instants, $fixed);
        $run($locale, $dateName, 'NONE', null, 'America/New_York', 'gregorian', $instants, $fixed);
    }
    foreach (['yyyy-MM-dd', 'dd.MMM.yy', 'y', 'MMM', 'dd'] as $pattern) {
        $run($locale, 'MEDIUM', 'NONE', $pattern, 'UTC', 'gregorian', $instants, $fixed);
    }
}

ksort($errors);
echo json_encode(['icu' => INTL_ICU_VERSION, 'century' => (new DateTimeImmutable('-80 years'))->getTimestamp(), 'errors' => $errors, 'cases' => $cases], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
