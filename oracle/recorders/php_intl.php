<?php
// What PHP's intl extension (on ICU 78.3, the php-icu78 service) answers,
// for crates/php2rs-compatibility-tools/tests/intl/data/intl.json (scripts/record.sh intl):
//
// - default: Locale::getDefault() of a fresh `php` under each environment
//   (LC_ALL, LC_MESSAGES, LANG), and after Locale::setDefault() (run
//   last, so the other sections see the default en_US_POSIX);
// - parse: locale_parse() of every locale ICU ships
//   (ResourceBundle::getLocales('')) and of hand-picked edge cases, with
//   locale_compose() of the result (or its exception);
// - languages3, regions3: the three-letter codes locale_parse() changes;
// - compose: locale_compose() of hand-built subtag arrays;
// - asort: the key order Collator::asort() leaves, per locale, for region
//   names in English and in that locale, and for hard cases (case,
//   accents, punctuation, digits) without and with only numeric strings,
//   and for shuffled lists of values the collator calls equal (ties).
//
// Exceptions are written as {"class", "message"}; false and null as
// themselves.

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

$default = [];
$environments = [
    [],
    ['LANG' => 'de_DE.UTF-8'],
    ['LANG' => 'C'],
    ['LANG' => 'POSIX'],
    ['LANG' => 'C.UTF-8'],
    ['LANG' => 'en_US'],
    ['LANG' => 'fr_CA.ISO-8859-1'],
    ['LANG' => 'sr_RS.UTF-8@latin'],
    ['LANG' => 'ca_ES@valencia'],
    ['LANG' => 'pt-BR'],
    ['LANG' => 'nonsense'],
    ['LANG' => ''],
    ['LC_MESSAGES' => 'it_IT.UTF-8', 'LANG' => 'de_DE.UTF-8'],
    ['LC_ALL' => 'ja_JP.UTF-8', 'LC_MESSAGES' => 'it_IT.UTF-8', 'LANG' => 'de_DE.UTF-8'],
    ['LC_ALL' => '', 'LANG' => 'nl_NL.UTF-8'],
    ['LC_ALL' => 'C', 'LANG' => 'nl_NL.UTF-8'],
];
foreach ($environments as $env) {
    // env -i clears everything else; ICU's libraries need LD_LIBRARY_PATH.
    $command = 'env -i LD_LIBRARY_PATH='.escapeshellarg((string) getenv('LD_LIBRARY_PATH')).' '.implode(' ', array_map(
        static fn ($k, $v) => $k.'='.escapeshellarg($v),
        array_keys($env),
        $env
    )).' '.escapeshellarg(PHP_BINARY).' -r '.escapeshellarg('echo json_encode(Locale::getDefault());');
    $default[] = ['env' => (object) $env, 'default' => json_decode((string) shell_exec($command))];
}
$inputs = ResourceBundle::getLocales('');
sort($inputs, SORT_STRING);
$inputs = array_merge($inputs, [
    '', 'root', 'meta', 'en_US_POSIX', 'en-150', 'EN_us', 'en_us', 'En-Us', 'en__POSIX', 'en_US_',
    '_US', '_', '-', '123', 'de-DE-1996', 'qaa-Qaaa-QM-x-southern', 'art_lojban', 'zh-min-nan',
    'en_Latn_US_VAR1_VAR2', 'sl_rozaj_biske', 'sl-rozaj-biske-1994', 'x-foo', 'i-klingon',
    'abcdefghij', 'abcdefgh', 'ab', 'a', 'abc', 'abcd', 'abcde', 'de_DE@collation=phonebook',
    'de@collation=phonebook', '@collation=phonebook', 'en_US@calendar=gregorian;currency=EUR',
    'en-u-ca-gregory', 'en-US-u-nu-thai', 'en-x-private', 'zh_Hans', 'zh_hans_cn', 'ZH_HANS_CN',
    'sr_Cyrl', 'sr_latn_rs', 'az_Cyrl_AZ', 'es_419', 'en_001', 'es-419', 'pt_PT', 'nb', 'no',
    'iw', 'in', 'ji', 'he_IL', 'en_GB_oxendict', 'en_US_posix', 'fr_FR.UTF-8', 'de_DE.utf8@euro',
    'en_US.UTF-8', 'en US', 'en-', 'en--US', 'en_1', 'en_12', 'en_1234', 'en_A', 'en_ABC',
    'en_Abcd', 'en_Abcde', 'en_12345', 'en_Latn', 'en_Latn_', 'en_Latn_1', 'en__US', 'en___X',
    'und', 'und_US', 'und_Latn', 'mis', 'zxx', 'tlh', 'yue_Hant_HK', 'ks_Arab_IN', 'cmn_Hans',
    'en_US_POSIX_X', 'en_US_X_Y_Z', 'en-a-bbb-x-a-ccc', 'en-a-bbb', 'en-x', 'en-x-', 'x-',
    'ar_001', 'es_ES_TRADITIONAL', 'th_TH_TH', 'ja_JP_JP', 'no_NO_NY', 'sh', 'sh_BA', 'zh_TW',
    'zh_HK', 'zh_CN', 'zh_SG', 'zh_MO', 'zh__PINYIN', 'de__PHONEBOOK', 'en_Latn_US', 'en_Qaaa_US',
    "en\u{0}US", 'énUS', 'en_ÜS', 'en_US_ü',
    'en_US_X_Y_Z_W', 'en_X_Y', 'en-x-a-b-c', 'en_US_x_foo_bar', 'en_US_POSIX_x_y', 'en-US-x-a',
    'en_US_VAR_X_Y', 'en_x_a', 'en-a-b-c', 'en-u-nu-thai-x-foo', 'eng', 'eng_USA', 'deu_DEU', 'fra',
    'en_USA', 'en_GBR', 'zh_CHN', 'en_840', 'en_US_1', 'EN', 'en_U', 'i-foo', 'I-KLINGON',
    'Zh-Min-Nan', 'art-lojban', 'en-GB-oed', 'en_GB_oed', 'x', 'x_foo', 'X-foo', 'und_x_foo',
    'root_US', 'ROOT', 'Root_Latn', 'en@', 'en.', '.en', '@', 'en_US@', 'en-Latn-US-x-foo-bar',
    'en_Latn_US_POSIX_x_foo', 'en_US_POSIX_VAR', 'en_Latn_POSIX', 'en_Latn__POSIX', 'en__US_POSIX',
    'en_US__POSIX', 'en_US_POSIX__X', 'en_A_B', 'en_AB_CD_EF', 'en_Abcd_Efgh', 'en_Abcd_12_X',
    'en_x', 'en_X', 'en-X-', 'en_US_x', 'en_US_X', 'en_US_x_', 'en_US_xx_y', 'en_US_X_Y', 'x_a_b',
    'qaa_x_y', 'en-a-x-b', 'en_US_A_B', 'en-US-a-bcd', 'en_us_a_bcd_x_e', 'iw_IL', 'in_ID', 'ji_IL',
    'jw', 'mo', 'tl', 'heb', 'ind', 'zho_TWN', 'en_US-POSIX', 'en-US_POSIX', 'en_Latn-US',
    'en_lATN', 'EN_LATN_us', 'en_us_posix', 'en_0', 'en_00', 'en_000', 'en_0000', 'en_9999',
    'a_b', 'a_b_c', 'a_b_c_d', '_a', '__a', '___a', '-a', '--a', 'a_', 'a__', 'a___', 'a____b',
    'en_____b', 'en-' . str_repeat('a', 20), str_repeat('a', 100), 'en_' . str_repeat('B', 50),
    'sgn-BE-FR', 'zh-hakka', 'zh-guoyu', 'no-bok', 'cel-gaulish', 'i-default', 'en-gb-oed',
]);
$parse = [];
foreach ($inputs as $locale) {
    $parsed = attempt(static fn () => locale_parse($locale));
    $parse[] = [
        'locale' => $locale,
        'parse' => $parsed,
        'compose' => is_array($parsed) ? attempt(static fn () => locale_compose($parsed)) : null,
    ];
}

// ICU reads three-letter ISO 639 and ISO 3166 codes as their two-letter
// codes: every three-letter code it changes.
$languages3 = [];
$regions3 = [];
foreach (range('a', 'z') as $x) {
    foreach (range('a', 'z') as $y) {
        foreach (range('a', 'z') as $z) {
            $code = $x.$y.$z;
            $language = locale_parse($code)['language'] ?? '';
            if ($language !== $code) {
                $languages3[$code] = $language;
            }
            $upper = strtoupper($code);
            $region = locale_parse('en_'.$upper)['region'] ?? '';
            if ($region !== $upper) {
                $regions3[$upper] = $region;
            }
        }
    }
}

$compose = [];
foreach ([
    [],
    ['language' => 'sr', 'script' => 'Latn'],
    ['language' => 'en', 'region' => '150', 'variant0' => 'x'],
    ['region' => 'US'],
    ['script' => 'Latn'],
    ['language' => ''],
    ['language' => 'en', 'region' => ''],
    ['language' => 'en', 'script' => '', 'region' => 'US'],
    ['language' => 'EN', 'script' => 'latn', 'region' => 'us'],
    ['language' => 'en', 'variant' => ['a', 'b']],
    ['language' => 'en', 'variant0' => 'a', 'variant1' => 'b', 'variant2' => 'c'],
    ['language' => 'en', 'variant1' => 'b'],
    ['language' => 'en', 'extlang' => ['abc', 'def']],
    ['language' => 'en', 'extlang0' => 'abc'],
    ['language' => 'en', 'private' => ['foo', 'bar']],
    ['language' => 'en', 'private0' => 'foo', 'region' => 'US'],
    ['language' => 'en', 'region' => 'US', 'script' => 'Latn'],
    ['language' => 'en', 'unknown' => 'x'],
    ['language' => 'en', 'region' => 1],
    ['language' => 1],
    ['language' => 'en', 'script' => ['Latn']],
    ['language' => 'en', 'region' => null],
    ['language' => 'toolonglanguage'],
    ['language' => 'en', 'region' => 'TOOLONG'],
    ['language' => 'en', 'grandfathered' => 'i-klingon'],
    ['grandfathered' => 'i-klingon'],
    ['language' => 'root'],
    ['language' => 'en', 'variant0' => 'POSIX', 'region' => 'US'],
] as $subtags) {
    $compose[] = ['subtags' => (object) $subtags, 'result' => attempt(static fn () => locale_compose($subtags))];
}

$hard = [
    'a', 'A', 'b', 'B', 'á', 'Á', 'à', 'â', 'ä', 'Ä', 'å', 'æ', 'Æ', 'ø', 'Ø', 'œ', 'ß', 'ss', 'SS',
    'ç', 'c', 'cz', 'ch', 'cs', 'č', 'ć', 'd', 'đ', 'ð', 'þ', 'th', 'ñ', 'n', 'ny', 'o', 'ö', 'ő',
    'u', 'ü', 'ű', 'y', 'ÿ', 'z', 'ž', 'ż', 'ź', 'ı', 'i', 'I', 'İ', 'll', 'l', 'ł', 'Ł', 'aa',
    'Aa', 'AA', 'ij', 'IJ', 'ĳ', 'e', 'é', 'è', 'ê', 'ë', 'ě', 'ē', 'ę', 'r', 'ř', 's', 'š', 'ś',
    'ș', 'ş', 't', 'ț', 'ţ', 'v', 'w', 'x', 'q', '', ' ', '  ', '-', '_', '.', ',', "'", '"',
    '!', '?', '(', ')', '[', ']', '{', '}', '@', '#', '$', '%', '&', '*', '+', '=', '<', '>', '/',
    '\\', '|', '~', '^', '`', '0', '1', '2', '9', '10', '11', '100', '1.5', '1e3', ' 1', '1 ',
    '01', '-1', '+1', '0x1A', '.5', '5.', 'a1', '1a', 'a 1', 'a-1', 'a_1', 'co-op', 'coop',
    'co op', 'Co-op', 'résumé', 'resume', 'Résumé', 'RESUME', 'cote', 'côte', 'coté', 'côté',
    'Straße', 'Strasse', 'Müller', 'Mueller', 'Muller', 'Mūller', 'Ångström', 'Angstrom',
    'Ölberg', 'Zürich', 'Åland', 'Ærø', 'Øresund', 'Œuvre', 'naïve', 'naive', 'Ελλάδα', 'Αθήνα',
    'Россия', 'Москва', 'ёлка', 'елка', 'Ёлка', 'Україна', 'ї', 'і', 'ґ', 'العربية', 'مصر',
    'עברית', 'ישראל', 'हिन्दी', 'भारत', 'ไทย', 'กรุงเทพ', '日本', '東京', 'にほん', 'ニホン', '中国',
    '北京', '中國', '한국', '서울', 'ㄱ', '가', 'Ա', 'ა', '😀', '😁', '€', '$1', '¥', '£', '½', '²',
    'Ⅳ', 'ﬁ', 'fi', 'ａ', 'Ａ', '１', '١', '٢', '१', "a\u{0301}", "e\u{0301}", 'é', "\u{200B}a",
    "a\u{00AD}b", 'ab', "a\tb", "a\nb",
];
$locales = [
    'root', 'en', 'en_US', 'en_US_POSIX', 'en_GB', 'de', 'de_DE', 'de_AT', 'de@collation=phonebook',
    'fr', 'fr_CA', 'es', 'es_ES', 'es_419', 'it', 'pt', 'pt_BR', 'nl', 'sv', 'da', 'nb', 'fi',
    'is', 'et', 'lv', 'lt', 'pl', 'cs', 'sk', 'sl', 'hr', 'bs', 'sr', 'sr_Latn', 'hu', 'ro', 'tr',
    'az', 'el', 'ru', 'uk', 'bg', 'mk', 'be', 'kk', 'hy', 'ka', 'he', 'ar', 'fa', 'ur', 'hi', 'bn',
    'ta', 'th', 'vi', 'id', 'ms', 'ja', 'ko', 'zh', 'zh_Hant', 'zh_TW', 'zh_HK', 'yue', 'cy', 'ga',
    'mt', 'sq', 'eu', 'ca', 'gl', 'af', 'sw', 'zu', 'am', 'km', 'lo', 'my', 'mn', 'si', 'ne', 'xx',
    'xx_YY', '', 'invalid locale!',
];
$regions = [];
foreach (ResourceBundle::getLocales('') as $locale) {
    $region = Locale::getRegion($locale);
    if ('' !== $region && !is_numeric($region)) {
        $regions[$region] = true;
    }
}
$regions = array_keys($regions);
sort($regions, SORT_STRING);
$asort = [];
// Each list once; the asort entries name the lists they sorted.
// SORT_REGULAR compares two numeric strings as numbers and anything else
// with the collator, so a list that mixes both has no total order and its
// result depends on PHP's sort algorithm: the port refuses such lists, and
// the hard cases are recorded as two lists.
// Ties: values the collator calls equal, in a shuffled order, so the
// order they come back in is zend_sort()'s (insertion sort up to 16
// values, then the quicksort with 3 and, from 1024 values, 5 pivots).
// The shuffle is a fixed linear congruential sequence.
$ties = static function (int $count, array $values): array {
    $list = [];
    $seed = 12345;
    for ($i = 0; $i < $count; ++$i) {
        $seed = ($seed * 1103515245 + 12345) % 2147483648;
        $list[] = $values[intdiv($seed, 65536) % count($values)];
    }

    return $list;
};
$lists = [
    'hard' => array_values(array_filter($hard, static fn (string $s) => !is_numeric($s))),
    'numeric' => array_values(array_filter($hard, is_numeric(...))),
    'ties_small' => $ties(12, ['a', 'b']),
    'ties' => $ties(60, ['a', 'b']),
    'ties_large' => $ties(1100, ['a', 'b', 'a', 'a'.mb_chr(0x200B)]),
];
foreach ($locales as $locale) {
    $collator = attempt(static fn () => new Collator($locale));
    if (is_array($collator)) {
        $asort[] = ['locale' => $locale, 'thrown' => $collator];
        continue;
    }
    $sorted = ['hard', 'numeric'];
    if (in_array($locale, ['root', 'en', 'de', 'sv'], true)) {
        array_push($sorted, 'ties_small', 'ties', 'ties_large');
    }
    foreach (array_unique(['en', $locale]) as $display) {
        $name = 'regions_'.('' === $display ? 'empty' : $display);
        if (!isset($lists[$name])) {
            $names = [];
            foreach ($regions as $region) {
                $names[$region] = Locale::getDisplayRegion('und_'.$region, $display);
            }
            $lists[$name] = $names;
        }
        $sorted[] = $name;
    }
    $orders = [];
    foreach ($sorted as $name) {
        $list = $lists[$name];
        $collator->asort($list);
        $orders[$name] = array_keys($list);
    }
    $asort[] = [
        'locale' => $locale,
        'actual' => $collator->getLocale(Locale::ACTUAL_LOCALE),
        'valid' => $collator->getLocale(Locale::VALID_LOCALE),
        'orders' => $orders,
    ];
}
$lists = array_map(static fn (array $list) => (object) $list, $lists);

// Last: setDefault() changes what the sections above see for "".
$set = [];
foreach (['de_DE', 'en-US', 'fr', 'invalid locale!', '', 'zh_Hant_TW', 'root', 'x', 'de_DE@collation=phonebook'] as $locale) {
    $set[] = [
        'locale' => $locale,
        'result' => attempt(static fn () => Locale::setDefault($locale)),
        'default' => Locale::getDefault(),
    ];
}

echo json_encode([
    'icu' => INTL_ICU_VERSION,
    'default' => $default,
    'set_default' => $set,
    'parse' => $parse,
    'languages3' => $languages3,
    'regions3' => $regions3,
    'compose' => $compose,
    'lists' => $lists,
    'asort' => $asort,
], JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_INVALID_UTF8_SUBSTITUTE | JSON_THROW_ON_ERROR), "\n";
