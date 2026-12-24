<?php
// IntlDateFormatter on ICU 78.3 (the php-icu78 service), for
// crates/php2rs-compatibility-tools/tests/intl_format/data/date.json (scripts/record.sh intl-format-date):
//
// - styles: per locale ICU ships (ResourceBundle::getLocales('')), the
//   pattern of every date type x time type (NONE, FULL, LONG, MEDIUM,
//   SHORT; GREGORIAN), and what it formats 1700000000 to in
//   America/New_York;
// - traditional: the same locale's FULL date with the TRADITIONAL calendar;
// - corpus: hand-written patterns (every field letter and width, quoting)
//   per locale at three instants in America/New_York;
// - zones: the time zone fields per locale in a dozen zones, winter and
//   summer;
// - probes: locale strings ICU has no bundle for, aliases and keywords;
// - inputs: what format() accepts (int, float, DateTime objects, others);
// - errors: constructor failures (IntlException messages);
// - gmt: per locale, ICU's zoneStrings gmtFormat and hourFormat (from the
//   locale's zone bundle or its parents), which the localized GMT formats
//   (O, OOOO, ZZZZ, and z/zzzz without a name) are built from, and `z` for
//   Europe/London in winter (the GMT metazone's short name, or the GMT
//   format where the locale has none).
//
// - names: per locale, the flexible day periods (B, BBBB, BBBBB) of each
//   hour (at half past) and of noon, and the quarters (QQQ ... qqqqq),
//   which ICU4X has no names for;
// - periods: the day periods in patterns with and without minutes and
//   seconds, on and around noon and midnight.
//
// Formats are written as strings; false (format() failing) as false.

ini_set('display_errors', 'stderr');
ini_set('intl.use_exceptions', '0');
Locale::setDefault('en_US');
date_default_timezone_set('UTC');

// 2023-11-14 00:00 UTC: the day the day periods are recorded on.
const PERIOD_DAY = 1699920000;

const TYPES = [IntlDateFormatter::NONE, IntlDateFormatter::FULL, IntlDateFormatter::LONG, IntlDateFormatter::MEDIUM, IntlDateFormatter::SHORT];

function fmt(string $locale, int $date, int $time, $zone, ?string $pattern = null, int $calendar = IntlDateFormatter::GREGORIAN): IntlDateFormatter
{
    return new IntlDateFormatter($locale, $date, $time, $zone, $calendar, $pattern);
}

// A zoneStrings entry from the locale's zone bundle or the nearest parent
// that has it (%%Parent, else the truncation, else root).
function zoneString(string $locale, string $key): ?string
{
    for ($l = $locale; ; ) {
        $rb = ResourceBundle::create($l, 'ICUDATA-zone', false);
        if ($rb) {
            $z = $rb['zoneStrings'];
            if ($z && null !== $z[$key]) {
                return $z[$key];
            }
        }
        if ('root' === $l) {
            return null;
        }
        $parent = $rb ? $rb['%%Parent'] : null;
        $l = $parent ?: (false !== ($i = strrpos($l, '_')) ? substr($l, 0, $i) : 'root');
    }
}

$out = ['icu' => INTL_ICU_VERSION, 'gmt' => [], 'styles' => [], 'traditional' => [], 'corpus' => [], 'zones' => [], 'probes' => [], 'inputs' => [], 'errors' => [], 'names' => [], 'periods' => []];

$locales = ResourceBundle::getLocales('');
foreach ($locales as $l) {
    $out['gmt'][] = ['locale' => $l, 'gmt' => zoneString($l, 'gmtFormat'), 'hour' => zoneString($l, 'hourFormat'), 'name' => fmt($l, IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'Europe/London', 'z')->format(1700000000)];
    $patterns = [];
    $formatted = [];
    foreach (TYPES as $d) {
        foreach (TYPES as $t) {
            $f = fmt($l, $d, $t, 'America/New_York');
            $patterns[] = $f->getPattern();
            $formatted[] = $f->format(1700000000);
        }
    }
    $out['styles'][] = ['locale' => $l, 'patterns' => $patterns, 'out' => $formatted];
    $names = [];
    foreach (['B', 'BBBB', 'BBBBB'] as $p) {
        $f = fmt($l, IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'UTC', $p);
        for ($h = 0; $h < 24; ++$h) {
            $names[] = $f->format(PERIOD_DAY + $h * 3600 + 1800);
        }
        $names[] = $f->format(PERIOD_DAY + 12 * 3600);
    }
    foreach (['QQQ', 'QQQQ', 'QQQQQ', 'qqq', 'qqqq', 'qqqqq'] as $p) {
        $f = fmt($l, IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'UTC', $p);
        for ($q = 1; $q <= 4; ++$q) {
            $names[] = $f->format(gmmktime(0, 0, 0, 3 * $q - 1, 15, 2023));
        }
    }
    $out['names'][] = ['locale' => $l, 'names' => $names];
    $f = fmt($l, IntlDateFormatter::FULL, IntlDateFormatter::NONE, 'UTC', null, IntlDateFormatter::TRADITIONAL);
    $out['traditional'][] = ['locale' => $l, 'pattern' => $f->getPattern(), 'out' => $f->format(1700000000)];
}

$sample = ['en', 'en_GB', 'en_IN', 'fr', 'fr_CA', 'de', 'ja', 'zh', 'zh_Hant', 'ar', 'ar_EG', 'he', 'ru', 'hi', 'fa', 'th', 'ko', 'es_419', 'pt_BR', 'tr', 'pl', 'sr_Latn', 'bn', 'my', 'am', 'sw', 'el', 'uk', 'vi', 'fi'];
$fields = [
    'G', 'GGGG', 'GGGGG', 'y', 'yy', 'yyy', 'yyyy', 'yyyyy', 'Y', 'YY', 'YYYY', 'u', 'uuuu', 'r',
    'Q', 'QQ', 'QQQ', 'QQQQ', 'QQQQQ', 'q', 'qq', 'qqq', 'qqqq', 'qqqqq',
    'M', 'MM', 'MMM', 'MMMM', 'MMMMM', 'L', 'LL', 'LLL', 'LLLL', 'LLLLL',
    'w', 'ww', 'W', 'd', 'dd', 'D', 'DD', 'DDD', 'F', 'g',
    'E', 'EE', 'EEE', 'EEEE', 'EEEEE', 'EEEEEE', 'e', 'ee', 'eee', 'eeee', 'eeeee', 'eeeeee', 'c', 'cc', 'ccc', 'cccc', 'ccccc', 'cccccc',
    'a', 'aa', 'aaa', 'aaaa', 'aaaaa', 'b', 'bbbb', 'bbbbb', 'B', 'BBBB', 'BBBBB',
    'h', 'hh', 'H', 'HH', 'k', 'kk', 'K', 'KK', 'j', 'jj', 'J', 'C',
    'm', 'mm', 's', 'ss', 'S', 'SS', 'SSS', 'SSSSSS', 'A',
    "'at' h 'o''clock'", "''", "'", "yyyy-MM-dd'T'HH:mm:ss.SSSXXX", "EEEE, MMMM d, y 'at' h:mm a", 'dd/MM/yyyy HH:mm', 'd MMM y, HH:mm:ss', 'MMMM y', 'yyyy.MM.dd G \'at\' HH:mm:ss', 'abc', 'x y z', '[y]', 'ÿ yyyy', '',
];
$instants = [0, 1700000000, 1720000000.789, -10000000000, 951782400, 4102444800, 253402300799];
foreach ($fields as $p) {
    foreach ($sample as $l) {
        $f = fmt($l, IntlDateFormatter::FULL, IntlDateFormatter::FULL, 'America/New_York', $p);
        $row = [];
        foreach ($instants as $ts) {
            $row[] = $f->format($ts);
        }
        $out['corpus'][] = ['pattern' => $p, 'locale' => $l, 'out' => $row];
    }
}

$zoneFields = ['z', 'zz', 'zzz', 'zzzz', 'Z', 'ZZ', 'ZZZ', 'ZZZZ', 'ZZZZZ', 'O', 'OOOO', 'v', 'vvvv', 'V', 'VV', 'VVV', 'VVVV', 'X', 'XX', 'XXX', 'XXXX', 'XXXXX', 'x', 'xx', 'xxx', 'xxxx', 'xxxxx'];
$zones = ['UTC', 'Europe/Berlin', 'America/New_York', 'Asia/Kolkata', 'Australia/Lord_Howe', 'America/St_Johns', 'Asia/Kathmandu', 'Pacific/Chatham', 'America/Sao_Paulo', 'Europe/London', 'Asia/Tokyo', 'Etc/GMT+5', 'GMT+05:30', 'Europe/Kyiv', 'Africa/Casablanca', 'America/Indiana/Knox', 'Asia/Calcutta', 'US/Eastern', 'Europe/Kiev'];
foreach ($zoneFields as $p) {
    foreach (['en', 'fr', 'de', 'ja', 'ar', 'ru', 'hi', 'zh_Hant', 'es', 'pt'] as $l) {
        foreach ($zones as $z) {
            $f = fmt($l, IntlDateFormatter::FULL, IntlDateFormatter::FULL, $z, $p);
            $out['zones'][] = ['pattern' => $p, 'locale' => $l, 'zone' => $z, 'out' => [$f->format(1700000000), $f->format(1720000000)]];
        }
    }
}

$periodPatterns = ['B', 'h B', 'h:mm B', 'h:mm:ss BBBB', 'BBBBB H:mm', 'b', 'h:mm b', 'bbbb'];
$periodTimes = [0, 30, 1800, 6 * 3600, 12 * 3600, 12 * 3600 + 30, 12 * 3600 + 60, 12 * 3600 + 1800, 18 * 3600, 21 * 3600 + 1800, 23 * 3600 + 3599];
foreach ($periodPatterns as $p) {
    foreach (['en', 'zh_Hant', 'fr', 'de', 'ja', 'ar', 'he', 'es', 'ru', 'ko'] as $l) {
        $f = fmt($l, IntlDateFormatter::NONE, IntlDateFormatter::NONE, 'UTC', $p);
        $out['periods'][] = ['pattern' => $p, 'locale' => $l, 'out' => array_map(fn ($t) => $f->format(PERIOD_DAY + $t), $periodTimes)];
    }
}

$probes = ['fr_XX', 'xx', 'xx_YY', 'fr-FR', 'de-AT', 'en_US_POSIX', 'de_DE@calendar=buddhist', 'ar@numbers=latn', 'en@numbers=arab', 'ja_JP@calendar=japanese', 'th_TH', 'zh_TW', 'zh_HK', 'zh_CN', 'sr_ME', 'no', 'nb', 'iw', 'in', 'en_US.UTF-8', 'EN_us', 'root', 'und', '', 'C', 'en_GB@hours=h12', 'en_US@hours=h23', 'de@timezone=Asia/Tokyo'];
foreach ($probes as $l) {
    $row = ['locale' => $l, 'patterns' => [], 'out' => []];
    foreach ([[IntlDateFormatter::FULL, IntlDateFormatter::FULL], [IntlDateFormatter::SHORT, IntlDateFormatter::SHORT], [IntlDateFormatter::NONE, IntlDateFormatter::NONE]] as [$d, $t]) {
        try {
            $f = fmt($l, $d, $t, 'UTC');
            $row['patterns'][] = $f->getPattern();
            $row['out'][] = $f->format(1700000000);
        } catch (Throwable $e) {
            $row['patterns'][] = null;
            $row['out'][] = ['throws' => [$e::class, $e->getMessage()]];
        }
    }
    $out['probes'][] = $row;
}

$f = fmt('en', IntlDateFormatter::FULL, IntlDateFormatter::FULL, 'Europe/Berlin', "yyyy-MM-dd HH:mm:ss.SSS zzzz");
$inputs = [
    ['int', 1700000000],
    ['float', 1700000000.789],
    ['negative float', -1.5],
    ['DateTime UTC', new DateTime('@1700000000')],
    ['DateTimeImmutable Tokyo', new DateTimeImmutable('2024-07-03 09:46:40.123456', new DateTimeZone('Asia/Tokyo'))],
    ['string', '1700000000'],
    ['bool', true],
    ['null', null],
    ['array', ['tm_year' => 123, 'tm_mon' => 10, 'tm_mday' => 14, 'tm_hour' => 22, 'tm_min' => 13, 'tm_sec' => 20]],
    ['huge', 1e20],
    ['NAN', NAN],
];
foreach ($inputs as [$name, $value]) {
    try {
        $r = $f->format($value);
        $out['inputs'][] = ['input' => $name, 'out' => $r, 'error' => $f->getErrorMessage()];
    } catch (Throwable $e) {
        $out['inputs'][] = ['input' => $name, 'throws' => [$e::class, $e->getMessage()]];
    }
}

$errors = [
    ['en', 99, 0, 'UTC', IntlDateFormatter::GREGORIAN, null],
    ['en', 0, -2, 'UTC', IntlDateFormatter::GREGORIAN, null],
    ['en', 0, 0, 'Nope/Zone', IntlDateFormatter::GREGORIAN, null],
    ['en', 0, 0, 'UTC', 7, null],
    ['en', 0, 0, 'UTC', IntlDateFormatter::GREGORIAN, "'unterminated"],
    ['en', 0, 0, 'UTC', IntlDateFormatter::GREGORIAN, 'yyyy {'],
    [str_repeat('a', 200), 0, 0, 'UTC', IntlDateFormatter::GREGORIAN, null],
];
foreach ($errors as $args) {
    try {
        $x = new IntlDateFormatter(...$args);
        $out['errors'][] = ['args' => $args, 'pattern' => $x->getPattern(), 'out' => $x->format(1700000000)];
    } catch (Throwable $e) {
        $out['errors'][] = ['args' => $args, 'throws' => [$e::class, $e->getMessage()]];
    }
}

echo json_encode($out, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
