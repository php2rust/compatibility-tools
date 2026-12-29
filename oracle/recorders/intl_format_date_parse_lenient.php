<?php
// IntlDateFormatter::parse() of random texts on ICU 78.3, lenient as PHP's
// formatters are by default
// (crates/php2rs-compatibility-tools/tests/intl_format/data/date_parse_lenient.json,
// scripts/record.sh intl-format-date-parse-lenient, the php-icu78 service).
//
// Arguments: the seed (1), the number of formatters (1000), and `strict`
// for setLenient(false). The texts are formatted dates with other numbers,
// and with characters taken out and put in: numbers too large, dots,
// digits in the place of names, hours a zone skips or repeats. The cases
// are in the form of intl_format_date_parse.php; `century` is the start of
// the 100 years of the two-digit years.

ini_set('display_errors', 'stderr');
date_default_timezone_set('UTC');
Locale::setDefault('en_US');
mt_srand((int) ($argv[1] ?? 1));

const STYLES = ['NONE' => -1, 'FULL' => 0, 'LONG' => 1, 'MEDIUM' => 2, 'SHORT' => 3];
const LOCALES = ['en', 'en_GB', 'de', 'fr', 'es', 'ru', 'pl', 'ja', 'zh', 'ar', 'he', 'pt_BR', 'cs', 'fi'];
const PATTERNS = [
    null, null, null, 'yyyy-MM-dd HH:mm:ss', 'yyyyMMdd', 'yyyyMMddHHmmss', 'yyMMdd', 'HHmmss', 'd.M.yy', 'dd.MM.yyyy',
    'E d MMM y', 'EEEE, d. MMMM y', 'MMM d, y h:mm a', 'MMMM y', 'LLLL y', 'ccc d', 'e y', 'eee y', 'Q y', 'QQQ y',
    'qqqq y', 'D y', 'w Y', 'Y-w-e', 'F E M y', 'W M y', 'E W M y', 'y D', 'u-MM-dd', 'k:mm', 'K:mm a', 'a h:mm',
    'h:mm:ss a z', 'HH:mm:ss.SSS', 'HH:mm:ss,S', 'dd/MM/yyyy HH:mm', 'y MMM. d', "d. MMM 'x' y", "'Tag' d",
    'yyyy-MM-dd HH:mm zzz', 'yyyy-MM-dd HH:mm ZZZZ', 'yyyy-MM-dd HH:mm XXX', 'G y', 'y G', 'd MMMM', 'MMMMM d',
    'EEEEE d', 'd y',
];
const ZONES = ['UTC', 'UTC', 'America/New_York', 'Europe/Berlin', 'Australia/Lord_Howe', 'Asia/Tokyo'];
const PIECES = [
    '.', ',', '-', '/', ':', ' ', '  ', "\u{a0}", "\u{202f}", "\t", '0', '1', '9', '13', '32', '45', '99', '100', '2009',
    '-', '+', 'Jan', 'May', 'Mon', 'Montag', 'PM', 'am', 'x', '..', "'", 'T', 'Z', 'GMT', 'UTC', '+01:00', '٣', '３',
    "\u{200f}", "\n", '99999999', '2147483648',
];

function pick(array $values): mixed
{
    return $values[mt_rand(0, count($values) - 1)];
}

/** An instant: any, or near a change of an hour in 2009 and 2010. */
function instant(): int
{
    return pick([
        mt_rand(-3000000000, 4000000000),
        mt_rand(1200000000, 1300000000),
        1257051600 + mt_rand(-7200, 7200),
        1268550000 + mt_rand(-7200, 7200),
        1256432400 + mt_rand(-7200, 7200),
        1269738000 + mt_rand(-7200, 7200),
        mt_rand(-62135596800, -10000000000),
    ]);
}

$cases = [];
for ($n = (int) ($argv[2] ?? 1000); $n > 0; --$n) {
    [$locale, $pattern, $zone] = [pick(LOCALES), pick(PATTERNS), pick(ZONES)];
    [$date, $time] = [pick(array_keys(STYLES)), pick(array_keys(STYLES))];
    $calendar = pick(['gregorian', 'proleptic']);
    $object = IntlDateFormatter::GREGORIAN;
    if ('proleptic' === $calendar) {
        $object = new IntlGregorianCalendar(new DateTimeZone($zone), $locale);
        $object->setGregorianChange(-PHP_FLOAT_MAX);
    }
    $formatter = new IntlDateFormatter($locale, STYLES[$date], STYLES[$time], new DateTimeZone($zone), $object, $pattern ?? '');
    $formatter->setLenient('strict' !== ($argv[3] ?? null));
    $answers = [];
    for ($i = 0; $i < 25; ++$i) {
        $text = $formatter->format(instant());
        if ($i < 3) {
            $text = preg_replace_callback('/\d+/', fn ($m) => (string) pick([mt_rand(0, 70), mt_rand(0, 3000), (int) $m[0]]), $text, mt_rand(1, 3));
        } elseif (3 === $i) {
            $text = preg_replace('/\d+(?=:)/', (string) mt_rand(1, 3), $text, 1);
        }
        for ($edits = mt_rand(0, 3); $edits > 0; --$edits) {
            $at = mt_rand(0, mb_strlen($text));
            $how = mt_rand(0, 3);
            $cut = 1 === $how ? 0 : mt_rand(0, 2);
            $text = mb_substr($text, 0, $at).(0 === $how ? '' : pick(PIECES)).mb_substr($text, $at + $cut);
        }
        $offset = 0;
        $result = $formatter->parse($text, $offset);
        $answers[] = [$text, $result, $offset, $formatter->getErrorCode()];
    }
    $cases[] = ['locale' => $locale, 'date' => $date, 'time' => $time, 'pattern' => $pattern, 'zone' => $zone, 'calendar' => $calendar, 'actual_pattern' => $formatter->getPattern(), 'answers' => $answers];
}
echo json_encode(['icu' => INTL_ICU_VERSION, 'century' => (new DateTimeImmutable('-80 years'))->getTimestamp(), 'cases' => $cases], JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
