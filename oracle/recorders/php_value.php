<?php
// PHP value behaviour for crates/php2rs-compatibility-tools/tests/value/data/php.json
// (scripts/record.sh value). Floats travel as 16 hex digits of their
// IEEE 754 bits; every other value as [type, value] from typed().

error_reporting(E_ALL & ~E_WARNING & ~E_DEPRECATED);

require __DIR__ . '/lib/typed.php';

function bits(float $x): string
{
    return bin2hex(pack('E', $x));
}

function typed($v): array
{
    return match (true) {
        null === $v => ['null', null],
        \is_bool($v) => ['bool', $v],
        \is_int($v) => ['int', $v],
        \is_float($v) => ['float', bits($v)],
        \is_string($v) => ['string', base64_encode($v)],
        default => ['other', get_debug_type($v)],
    };
}

$strings = ['', '0', '1', '-1', '01', '+1', '1.0', ' 1', '1 ', "1\n", "\t1", '-0', '00', '0x1A', '0b11', '0o17',
    '9223372036854775807', '9223372036854775808', '-9223372036854775808', '-9223372036854775809',
    '1e3', '1E3', '1e', '.5', '5.', '-.5', '+.5', '1_000', 'abc', '12abc', ' 12abc', '1e1000', '-1e1000',
    'inf', 'INF', 'nan', '0.1', '1.5e-7', '123456789012345678901234567890', '  ', '.', '-', '+', 'e3',
    '0123', '-0123', '0.0', '-0.0', "1\0", '١', '1.2.3', '9223372036854775807.0', '0e0', '1e+3', '1e-3'];

$keys = [];
foreach ($strings as $s) {
    $a = [];
    $a[$s] = 1;
    $keys[] = [base64_encode($s), typed(array_key_first($a))];
}
foreach ([true, false, null] as $k) {
    $a = [];
    $a[$k] = 1;
    $keys[] = [typed($k), typed(array_key_first($a))];
}

$casts = [];
foreach ($strings as $s) {
    $casts[] = [base64_encode($s), (int) $s, bits((float) $s), is_numeric($s)];
}

$appends = [];
$scenario = static function (string $label, callable $build) use (&$appends) {
    try {
        $a = $build();
        $appends[] = [$label, array_map('typed', array_keys($a))];
    } catch (\Throwable $e) {
        $appends[] = [$label, get_class($e) . ': ' . $e->getMessage()];
    }
};
$scenario('empty', static function () { $a = []; $a[] = 'x'; return $a; });
$scenario('after 5', static function () { $a = [5 => 'a']; $a[] = 'x'; return $a; });
$scenario('after -5', static function () { $a = [-5 => 'a']; $a[] = 'x'; return $a; });
$scenario('after -5 and 2', static function () { $a = [-5 => 'a', 2 => 'b']; $a[] = 'x'; return $a; });
$scenario('after string key', static function () { $a = ['k' => 'a']; $a[] = 'x'; return $a; });
$scenario('after unset of the last', static function () { $a = ['a', 'b', 'c']; unset($a[2]); $a[] = 'x'; return $a; });
$scenario('after "7"', static function () { $a = ['7' => 'a']; $a[] = 'x'; return $a; });
$scenario('after PHP_INT_MAX', static function () { $a = [PHP_INT_MAX => 'a']; $a[] = 'x'; return $a; });
$scenario('overwrite keeps place', static function () { $a = ['a' => 1, 'b' => 2]; $a['a'] = 3; return $a; });

$floats = [0.0, -0.0, 1.0, -1.0, 0.1, 0.5, 1.5, 100.0, 1e14, 1e15, 1e16, 123456789012345.0, 1234567890123456.0,
    0.1 + 0.2, 1 / 3, 2 / 3, 1e-4, 1e-5, 0.0001234, 1.25e-10, 1e25, -1e25, 1.5e300, 5e-324, PHP_FLOAT_MAX,
    PHP_FLOAT_EPSILON, INF, -INF, NAN, 3.14159265358979, 12.0, 99999999999999.0, 999999999999999.0,
    0.30000000000000004, 1e100, 123.456, -0.000001, 7e-7];
mt_srand(11);
for ($i = 0; $i < 300; ++$i) {
    $floats[] = (mt_rand() / mt_getrandmax() - 0.5) * 10 ** mt_rand(-20, 25);
}
$float_strings = [];
foreach ($floats as $f) {
    $float_strings[] = [bits($f), (string) $f, var_export($f, true), json_encode($f)];
}

$radix = [];
foreach (['0', '1A', 'ff', 'FF', 'fffffffffffffff', '7fffffffffffffff', '8000000000000000', 'ffffffffffffffffff',
    'g1', '1g', '', 'xyz', '-1', '0x1A', '17', '777', '1777777777777777777777', '9', '18'] as $s) {
    $radix[] = [$s, typed(hexdec($s)), typed(octdec($s))];
}

// Code points matched by PCRE's \s and \p{Zs} under PHP's /u modifier.
$space = [];
$zs = [];
for ($c = 0; $c <= 0x10FFFF; ++$c) {
    if ($c >= 0xD800 && $c <= 0xDFFF) {
        continue;
    }
    $char = mb_chr($c, 'UTF-8');
    if (preg_match('/\s/u', $char)) {
        $space[] = $c;
    }
    if (preg_match('/\p{Zs}/u', $char)) {
        $zs[] = $c;
    }
}

// json_encode() of strings, with the flag sets Symfony uses.
$json_inputs = ['', 'plain', 'a/b', 'quote"back\\', "tab\tnl\ncr\rbs\x08ff\x0c", "\x00\x01\x1f\x7f", 'äöü.yml',
    "\u{1F600}", "\u{2028}\u{2029}", "\xff\xfe", "a\xc3", '<>&\'', "\u{FEFF}", "é/ü"];
$json_strings = [];
foreach ($json_inputs as $s) {
    $row = [base64_encode($s)];
    foreach ([0, JSON_UNESCAPED_SLASHES, JSON_UNESCAPED_UNICODE, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE] as $flags) {
        $row[] = json_encode($s, $flags);
    }
    $json_strings[] = $row;
}

// serialize() and unserialize(). The allow-list the Rust side uses is
// modelled by allowed_classes: only RecorderAllowed may be created; any
// other class becomes __PHP_Incomplete_Class.
enum RecorderSuit: string { case Hearts = 'H'; case Spades = 'S'; }
enum RecorderUnit { case One; }
class RecorderAllowed { public $a = 'foo'; public $b = 1; }
class RecorderOther { public $x = [1]; }
$o = new \stdClass();
$o->name = 'n';
$o->{'0'} = 'zero';
$serialize_inputs = [null, true, false, 0, -7, PHP_INT_MAX, PHP_INT_MIN, 0.0, -0.0, 1.0, 0.1, 1 / 3, 1e25, -1.5e-7,
    1e15, 1e16, 123456789012345678.0, INF, -INF, NAN, '', 'abc', "a\"b\0c", 'é', [], [1, 2], ['k' => 'v', 5 => [true]],
    [-1 => 'neg', '01' => 'str'], $o, new RecorderAllowed(), RecorderSuit::Hearts, RecorderUnit::One,
    new \DateTimeImmutable('2001-12-14 21:59:43.1', new \DateTimeZone('UTC'))];
$serialized = [];
foreach ($serialize_inputs as $v) {
    $serialized[] = base64_encode(serialize($v));
}
$unserialize_inputs = array_map('serialize', $serialize_inputs);
array_push($unserialize_inputs, serialize(new RecorderOther()), 'O:11:"NoSuchClass":1:{s:1:"p";i:1;}', '',
    'N', 'N;', 'N;extra', 'b:2;', 'b:1', 'i:12;', 'i:+12;', 'i:-0;', 'i:1.5;', 'i:99999999999999999999;', 'i:;',
    'd:1;', 'd:1.5e3;', 'd:.5;', 'd:INF;', 'd:-INF;', 'd:NAN;', 'd:abc;', 's:3:"abc";', 's:4:"abc";', 's:2:"abc";',
    's:3:"abc"', 's:-1:"";', 'S:3:"abc";', 'a:1:{i:0;i:1;}', 'a:2:{i:0;i:1;}', 'a:1:{i:0;i:1;', 'a:1:{d:1;i:1;}',
    'a:1:{s:1:"1";i:1;}', 'a:2:{i:0;i:1;i:0;i:2;}', 'a:2:{i:0;a:0:{}i:1;r:2;}', 'a:2:{i:0;s:1:"x";i:1;R:2;}',
    'a:1:{i:0;r:9;}', 'O:8:"stdClass":1:{s:1:"a";i:1;}', 'O:8:"stdClass":0:{}', 'O:8:"stdclass":0:{}',
    'O:15:"RecorderAllowed":1:{s:1:"a";s:3:"bar";}', 'O:13:"RecorderOther":0:{}',
    'E:16:"RecorderSuit:Hearts";', 'E:16:"RecorderSuit:Clubs";', 'E:15:"RecorderUnit:One";', 'E:10:"NoSuch:One";',
    'C:8:"stdClass":0:{}', 'x:1;', 'O:8:"stdClass":1:{i:0;i:1;}');
$unserialized = [];
foreach ($unserialize_inputs as $s) {
    $value = @unserialize($s, ['allowed_classes' => ['RecorderAllowed']]);
    $unserialized[] = [base64_encode($s), false === $value && 'b:0;' !== $s ? ['false'] : typed_value($value)];
}

echo json_encode([
    'serialize' => array_map(static fn ($v, $s) => [typed_value($v), $s], $serialize_inputs, $serialized),
    'unserialize' => $unserialized,
    'pcre_space_u' => $space,
    'pcre_zs_u' => $zs,
    'json_strings' => $json_strings,
    'keys' => $keys,
    'casts' => $casts,
    'appends' => $appends,
    'float_strings' => $float_strings,
    'radix' => $radix,
], JSON_UNESCAPED_SLASHES | JSON_PRETTY_PRINT), "\n";
