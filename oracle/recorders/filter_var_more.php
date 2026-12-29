<?php
// Every filter of filter_var() with its flags and options, for
// crates/php2rs-compatibility-tools/tests/value/data/filter_more.json
// (scripts/record.sh value-filter-more): fixed and random texts. Each case
// is [value, filter, options, outcome, warnings], the values in typed()
// form. Arguments: the seed and the number of random texts of each filter.

error_reporting(E_ALL & ~E_DEPRECATED);
$warnings = [];
set_error_handler(static function (int $level, string $message) use (&$warnings): bool {
    $warnings[] = $message;

    return true;
});
require __DIR__.'/lib/typed.php';

[, $seed, $count] = $argv + [1 => '1', 2 => '150'];
mt_srand((int) $seed);

function pick(array $of): mixed
{
    return $of[mt_rand(0, count($of) - 1)];
}

function text(array $parts, int $most): string
{
    $text = '';
    for ($n = mt_rand(0, $most); $n > 0; --$n) {
        $text .= pick($parts);
    }

    return $text;
}

/** One of the flags, some of them, or none. */
function flags(array $flags): int
{
    $chosen = 0;
    for ($n = mt_rand(0, 3); $n > 0; --$n) {
        $chosen |= pick($flags);
    }

    return $chosen;
}

$l63 = str_repeat('a', 63);
$sanitizing = [FILTER_FLAG_STRIP_LOW, FILTER_FLAG_STRIP_HIGH, FILTER_FLAG_STRIP_BACKTICK, FILTER_FLAG_ENCODE_LOW, FILTER_FLAG_ENCODE_HIGH, FILTER_FLAG_ENCODE_AMP, FILTER_FLAG_NO_ENCODE_QUOTES, FILTER_FLAG_EMPTY_STRING_NULL, FILTER_FLAG_ALLOW_FRACTION, FILTER_FLAG_ALLOW_THOUSAND, FILTER_FLAG_ALLOW_SCIENTIFIC];
$references = ['&foo;', '&#39;', '&#x27;', '&#X2f;', '&eacute;', '&#0;', '&apos;', '&#xZ;', '&;', '&#;', '&#x;', '&amp', '&#1114111;', '&#1114112;', '&#x0110000;', '&#00039;', '&frac12;', '&AMP;', '&#xD800;', '&', 'é', 'a'];
$bytes = ['<', '>', '<b>', '</b>', '<!-- ', '-->', '"', "'", '&', '&amp;', '`', ' ', "\n", "\0", "\x1f", "\x7f", "\x80", "\xff", 'é', '€', '©', "\u{3b1}", '𝒳', 'a', 'Z', '0', '9', '+', '-', '.', ',', 'e', 'E', '%', '~', '_', '\\', '/', '@', '[', '('];
$numbers = ['1', '1', '12', '123', '000', '0', '9', '.', '.', ',', ',', "'", ' ', '-', '+', 'e', 'e-', 'E+', '5', '308', '324', '999', '00', 'x', ';', "\t"];
$labels = ['a', 'b1', 'x-y', '-a', 'a-', 'a_b', '.', '.', '.', '..', '1', '255', 'é', 'A', ' ', "\n", $l63, str_repeat('b', 64), str_repeat('c', 62), '!', "\0"];
$locals = ['a', 'b', '.', '"', '"a"', '\\', 'ü', '用', "\u{300}", '€', '½', "\u{663}", "\u{10400}", "\u{378}", ' ', '@', '-', "\xc3", "\xff", str_repeat('ü', 30), str_repeat('a', 31), '\\ü', '"ü"'];
$groups = ['0', '0', '1', 'ffff', 'fc00', 'fd12', 'fe80', 'febf', 'fec0', '2001', 'db8', '2002', '100', '64', 'ff9b', '1ff', '200', '5', '::', '::', '1.2.3.4', '10.0.0.1'];
$octets = ['0', '1', '10', '100', '127', '128', '168', '169', '172', '192', '198', '203', '223', '224', '239', '240', '254', '255', '16', '31', '32', '64', '18', '19', '20', '51', '113', '2', '88'];
$hex = ['01', '01', 'ab', 'CD', '0123', 'cdef', '-', ':', '.', 'g', '1'];
$ip = [FILTER_FLAG_IPV4, FILTER_FLAG_IPV6, FILTER_FLAG_NO_PRIV_RANGE, FILTER_FLAG_NO_RES_RANGE, FILTER_FLAG_GLOBAL_RANGE, FILTER_FLAG_NO_PRIV_RANGE, FILTER_FLAG_NO_RES_RANGE, FILTER_FLAG_GLOBAL_RANGE];

$generators = [
    FILTER_VALIDATE_INT => static fn () => [text($numbers, 3), ['options' => ['min_range' => pick([1, '9x', 9.9, true, null, [], -5]), 'max_range' => pick([100, '1e3', INF, 12.5])], 'flags' => pick([0, '1', '2x', 3.7, null, true, []])]],
    FILTER_VALIDATE_FLOAT => static function () use ($numbers): array {
        $options = [];
        mt_rand(0, 2) || $options['decimal'] = pick([',', '.', 'x', '', 'ab', 5, null, "'"]);
        mt_rand(0, 2) || $options['thousand'] = pick([',', '.', ' ', "';", '', 7, '1', '-']);
        mt_rand(0, 4) || $options['min_range'] = pick([1, '1.5', -2.5, 'x', null, true]);
        mt_rand(0, 4) || $options['max_range'] = pick([1000, '1e3', false, 12.5]);
        mt_rand(0, 4) || $options['default'] = 2.5;
        $text = mt_rand(0, 1) ? text($numbers, 6) : pick(['', '-', '+']).mt_rand(0, 1234).pick([',', "'", '.', ' ']).pick(['000', '123', '1', '45']).pick(['', ',678', '.5', ',5', 'e3', ',678.25', '.', "'999,0"]);

        return [$text, ['options' => $options, 'flags' => pick([0, FILTER_FLAG_ALLOW_THOUSAND, FILTER_FLAG_ALLOW_THOUSAND])]];
    },
    FILTER_VALIDATE_REGEXP => static fn () => [text(['a', 'b', 'A', "\n", 'é', "\xff"], 3), ['options' => pick([['regexp' => '/^a/'], ['regexp' => '/a/i', 'default' => 5], [], ['regexp' => 5], ['regexp' => '/é/u'], ['regexp' => '~^$~'], ['regexp' => ''], ['regexp' => 'abc'], ['regexp' => '/a']])]],
    FILTER_VALIDATE_DOMAIN => static fn () => [text($labels, 7), flags([FILTER_FLAG_HOSTNAME])],
    FILTER_VALIDATE_EMAIL => static fn () => [text($locals, 5).'@'.pick(['a.de', 'a.de', 'a.de', 'ü.de', '[1.2.3.4]', 'a.é']), flags([FILTER_FLAG_EMAIL_UNICODE])],
    FILTER_VALIDATE_URL => static fn () => [pick(['http://a.de', 'http://a_b.de', 'foo://a_b', 'http://a.de/?q', 'http://a-.', 'http://a--./', 'http://-./', 'http://a-.b./']), flags([FILTER_FLAG_HOSTNAME, FILTER_FLAG_PATH_REQUIRED, FILTER_FLAG_NO_RES_RANGE])],
    FILTER_VALIDATE_IP => static function () use ($groups, $octets, $ip): array {
        if (mt_rand(0, 1)) {
            return [implode('.', [pick($octets), pick($octets), pick($octets), pick($octets)]), flags($ip)];
        }
        $address = str_replace([':::::', '::::', ':::'], '::', implode(':', array_map(static fn () => pick($groups), range(1, mt_rand(2, 8)))));

        return [$address, flags($ip)];
    },
    FILTER_VALIDATE_MAC => static function () use ($hex): array {
        $separator = pick(['-', ':', '.', 'x']);
        $text = mt_rand(0, 3) ? implode($separator, array_map(static fn () => pick(['01', 'aB', 'c', '0g', 'ff', '00', '99']), range(1, pick([6, 6, 6, 5, 7])))) : implode($separator, [pick($hex).'23', 'cDeF', '0'.pick($hex).'9']);

        return [$text, mt_rand(0, 1) ? 0 : ['options' => ['separator' => pick(['-', ':', '.', '', '--', 5, null])]]];
    },
];
foreach ([256, 521, FILTER_UNSAFE_RAW, FILTER_SANITIZE_STRING, FILTER_SANITIZE_ENCODED, FILTER_SANITIZE_SPECIAL_CHARS, FILTER_SANITIZE_FULL_SPECIAL_CHARS, FILTER_SANITIZE_EMAIL, FILTER_SANITIZE_URL, FILTER_SANITIZE_NUMBER_INT, FILTER_SANITIZE_NUMBER_FLOAT, FILTER_SANITIZE_ADD_SLASHES] as $filter) {
    $generators[$filter] = static fn () => [text(FILTER_SANITIZE_FULL_SPECIAL_CHARS === $filter && mt_rand(0, 1) ? $references : $bytes, 6), flags($sanitizing)];
}

$cases = [];
$add = static function (mixed $value, int $filter, mixed $options) use (&$cases, &$warnings): void {
    $warnings = [];
    try {
        $outcome = ['value', typed_value(filter_var($value, $filter, $options))];
    } catch (\Throwable $e) {
        $outcome = ['throws', $e::class, $e->getMessage()];
    }
    $cases[] = [typed_value($value), $filter, typed_value($options), $outcome, $warnings];
};

$all = '';
for ($i = 0; $i < 256; ++$i) {
    $all .= 'a'.chr($i);
}
$shapes = [0, FILTER_NULL_ON_FAILURE, FILTER_REQUIRE_ARRAY, FILTER_FORCE_ARRAY, ['options' => ['default' => 'D']], ['flags' => FILTER_FLAG_EMPTY_STRING_NULL, 'options' => ['default' => 3]], FILTER_REQUIRE_ARRAY | FILTER_FLAG_EMPTY_STRING_NULL, ['options' => 5], ['options' => null, 'flags' => null]];
foreach ($generators as $filter => $generate) {
    foreach (['', '1', 'x', null, true, false, 0, 1.5, -0.0, 1e100, [], ['', ['x' => '1.2.3.4']]] as $value) {
        foreach ($shapes as $options) {
            $add($value, $filter, $options);
        }
    }
    foreach ([0, ...$sanitizing] as $flags) {
        FILTER_VALIDATE_REGEXP === $filter || $add($all, $filter, $flags);
    }
    for ($i = 0; $i < $count; ++$i) {
        $add(...array_merge(array_slice($case = $generate(), 0, 1), [$filter], array_slice($case, 1)));
    }
}
foreach ([0, 1, 255, 270, 278, 511, 512, 524, 999, 1023, 1025, -1] as $filter) {
    $add('x', $filter, ['flags' => FILTER_NULL_ON_FAILURE, 'options' => ['default' => 3]]);
    $add(['x'], $filter, FILTER_REQUIRE_ARRAY);
}
foreach (['x', '', '2', ' 2.0', '2.5', '1e30', true, 2.0, 2.5, NAN, 1e30] as $options) {
    $add('0x5', FILTER_VALIDATE_INT, $options);
}
foreach ([0, ['options' => 5], ['options' => null], ['options' => []], ['options' => [1, 2]]] as $options) {
    $add('x', FILTER_CALLBACK, $options);
    $add([], FILTER_CALLBACK, $options);
}

echo json_encode($cases, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), "\n";
