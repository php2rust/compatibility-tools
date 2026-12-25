<?php

// Records str_replace(), trim(), ltrim(), rtrim(), htmlspecialchars() and
// getenv() for the module value (tests/value/text_functions.rs). Values are written
// with serialize(), in hex. Arguments: the first seed and the number of
// seeds.

$reported = [];
set_error_handler(static function (int $level, string $message) use (&$reported): bool {
    $reported[] = [$level, $message];

    return true;
});

final class Text
{
    public function __toString(): string
    {
        return 'Some Text';
    }
}

function pick(array $from): mixed
{
    return $from[mt_rand(0, count($from) - 1)];
}

function written(mixed $value): string
{
    return bin2hex(serialize($value));
}

function call(callable $function): array
{
    global $reported;
    $reported = [];
    try {
        $outcome = ['result' => written($function())];
    } catch (Throwable $e) {
        $outcome = ['thrown' => $e::class.': '.$e->getMessage()];
    }

    return $outcome + ['reported' => $reported];
}

function text(array $alphabet, int $length): string
{
    $text = '';
    for ($i = mt_rand(0, $length); $i > 0; --$i) {
        $text .= pick($alphabet);
    }

    return $text;
}

/** An entry of an array: mostly a string. */
function entry(int $length): mixed
{
    return 0 === mt_rand(0, 9) ? pick([null, true, false, 1, 1.5, ['a'], [], "\xff"]) : text(['a', 'b', 'c', 'A', '1'], $length);
}

function entries(int $count, int $length): array
{
    $entries = [];
    for ($i = mt_rand(0, $count); $i > 0; --$i) {
        if (mt_rand(0, 1)) {
            $entries[] = entry($length);
        } else {
            $entries[pick(['x', 'y', 5, -3, '07'])] = entry($length);
        }
    }

    return $entries;
}

function replace(mixed $search, mixed $replace, mixed $subject): array
{
    return [written($search), written($replace), written($subject), call(static function () use ($search, $replace, $subject) {
        $result = str_replace($search, $replace, $subject, $count);

        return [$result, $count];
    })];
}

function trims(mixed $string, mixed $characters): array
{
    $cases = [];
    foreach (['trim', 'ltrim', 'rtrim'] as $function) {
        $cases[] = [$function, written($string), written($characters), call(static fn () => $function($string, $characters))];
    }

    return $cases;
}

const FLAGS = [
    'None' => ENT_NOQUOTES, 'Double' => ENT_COMPAT, 'Both' => ENT_QUOTES,
    'Empty' => 0, 'Ignore' => ENT_IGNORE, 'Substitute' => ENT_SUBSTITUTE,
    'Html401' => ENT_HTML401, 'Other' => ENT_XML1,
];

/** `[$string, names of the flags, htmlspecialchars()]`. */
function escaped(string $string, string $quotes, string $invalid, string $doctype): array
{
    $flags = FLAGS[$quotes] | FLAGS[$invalid] | FLAGS[$doctype];
    $escaped = htmlspecialchars($string, $flags, 'UTF-8');
    if ('Other' === $doctype) {
        foreach ([ENT_XHTML, ENT_HTML5] as $other) {
            if ($escaped !== htmlspecialchars($string, $flags & ~ENT_XML1 | $other, 'UTF-8')) {
                throw new LogicException('the document types differ');
            }
        }
    }
    if ('Ignore' === $invalid && $escaped !== htmlspecialchars($string, $flags | ENT_SUBSTITUTE, 'UTF-8')) {
        throw new LogicException('ENT_SUBSTITUTE is not ignored');
    }

    return [bin2hex($string), $quotes, $invalid, $doctype, bin2hex($escaped)];
}

$values = [null, true, false, 0, 5, -1.5, '', 'a', 'ab5 1.5', [], ['a', 'b'], new stdClass(), new Text()];
$recorded = ['str_replace' => [], 'trim' => [], 'htmlspecialchars' => [], 'getenv' => []];
$first = (int) ($argv[1] ?? 1);
foreach (range($first, $first + (int) ($argv[2] ?? 1000) - 1) as $seed) {
    mt_srand($seed);
    $search = mt_rand(0, 2) ? entries(4, 2) : text(['a', 'b', 'c'], 3);
    $replace = is_array($search) && mt_rand(0, 1) ? entries(4, 2) : text(['a', 'b', 'x', ''], 3);
    $subject = mt_rand(0, 1) ? entries(4, 8) : text(['a', 'b', 'c', 'A', "\xff", '1'], 20);
    $recorded['str_replace'][] = replace($search, $replace, $subject);

    $alphabet = ['a', 'b', 'c', 'd', '.', '-', ' ', "\0", "\xff", "\xc3"];
    array_push($recorded['trim'], ...trims(text($alphabet, 12), text(['..', '.', 'a', 'b', 'd', "\0", "\xff", ' '], 5)));

    $bytes = [...array_map(chr(...), [0x80, 0x8f, 0x90, 0x9f, 0xa0, 0xbf, 0xc0, 0xc1, 0xc2, 0xdf, 0xe0, 0xe1, 0xed, 0xef, 0xf0, 0xf1, 0xf4, 0xf5, 0xff, 0x00]), 'a', '&', '<', '>', '"', "'", 'é', '€', '😀', '&amp;'];
    for ($i = 0; $i < 4; ++$i) {
        $recorded['htmlspecialchars'][] = escaped(text($bytes, 8), pick(['None', 'Double', 'Both']), pick(['Empty', 'Ignore', 'Substitute']), pick(['Html401', 'Other']));
    }
}
foreach ($values as $search) {
    foreach ($values as $replace) {
        foreach ($values as $subject) {
            $recorded['str_replace'][] = replace($search, $replace, $subject);
        }
    }
}
// Entries that are converted, in their order.
foreach ([[['a'], 'b'], ['b', ['a']], [new Text(), 'b'], [new stdClass()]] as $search) {
    foreach (['', 'b', new Text(), [['a'], 'c'], [new Text()], [new stdClass()]] as $replace) {
        foreach (['', 'b', 'Some Text', ['b', 'bb', ''], ['x' => new stdClass()], [new Text(), ['a']]] as $subject) {
            $recorded['str_replace'][] = replace($search, $replace, $subject);
        }
    }
}
foreach ($values as $value) {
    array_push($recorded['trim'], ...trims($value, ' '), ...trims('a1.5 Some Text', $value));
}
foreach ([" \t\n\r\0\x0ba b\x0b\0\r\n\t ", "\x0ca\x0c", "\xc2\xa0a", '', '   '] as $string) {
    foreach (['trim', 'ltrim', 'rtrim'] as $function) {
        $recorded['trim'][] = [$function, written($string), null, call(static fn () => $function($string))];
    }
}

// getenv() in a process with these variables only.
$variables = ['D' => '6', 'd' => 'lower', 'E' => '', 'A B' => '1', 'A.B' => '2', 'A[B' => '3', ' L' => '4', '012' => '9', 'x' => 'a=b', 'M' => "l\nm", 'U' => "\xff\xc3\xa9", 'A]B' => '5', 'A-B' => '7'];
$names = [...array_keys($variables), 'NONE', '', 'D=6', "D\0", 'é', '12', '-3', '007'];
$command = ['env', '-i', '12=number', '-3=negative'];
foreach ($variables as $name => $value) {
    $command[] = $name.'='.$value;
}
$code = '$names = unserialize(hex2bin("'.bin2hex(serialize($names)).'")); echo serialize([getenv(), array_map(getenv(...), $names)]);';
$process = proc_open([...$command, PHP_BINARY, '-r', $code], [1 => ['pipe', 'w']], $pipes);
[$all, $found] = unserialize(stream_get_contents($pipes[1]));
proc_close($process);
$hex = static fn (string|false $text): ?string => false === $text ? null : bin2hex($text);
$given = array_map(static fn (string $pair): string => bin2hex($pair), array_slice($command, 2));
$recorded['getenv'] = ['given' => $given, 'all' => bin2hex(serialize($all)), 'names' => array_map(null, array_map(bin2hex(...), array_map(strval(...), $names)), array_map($hex, $found))];
echo json_encode($recorded, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), "\n";
