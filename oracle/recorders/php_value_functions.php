<?php

// Records the array and string functions of php2rs_compatibility_tools::value's `functions`
// module and round(), for tests/functions.rs. Values are written with
// serialize(), in hex; floats as the hex of their bytes.

/** The state of the handler: what a call reported. */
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

function written(mixed $value): array
{
    return match (true) {
        $value instanceof Text => ['object' => Text::class],
        is_object($value) => ['object' => 'stdClass'],
        default => ['serialized' => bin2hex(serialize($value))],
    };
}

/** An array and what `$array[] = 'next'` makes of it, which shows the key
 * that the array gives next. */
function state(array $array): array
{
    $written = bin2hex(serialize($array));
    try {
        $array[] = 'next';
        $next = array_key_last($array);
    } catch (Error $e) {
        $next = $e->getMessage();
    }

    return ['array' => $written, 'next' => $next];
}

/** Calls a function; `$arguments[0]` is given by reference. */
function call(callable $function, array $arguments): array
{
    global $reported;
    $reported = [];
    try {
        $result = $function(...$arguments);
        $outcome = match (true) {
            is_array($result) => state($result),
            is_float($result) => ['float' => bin2hex(pack('E', $result))],
            default => written($result),
        };
    } catch (Throwable $e) {
        $outcome = ['thrown' => $e::class.': '.$e->getMessage()];
    }

    return $outcome + ['reported' => $reported];
}

const KEYS = [0, 1, 2, 3, 5, 9, -1, -5, 'a', 'A', 'b', 'Ab', 'aB', "\xc3\xa9", "\xc3\x89", '', '01', '1.5', '-0', 'x1', 'X1', PHP_INT_MAX, PHP_INT_MIN, PHP_INT_MAX - 1];

/** An array, and a key that was set and removed after the others. */
function draw(): array
{
    $entries = [];
    $isList = 0 === mt_rand(0, 2);
    for ($i = mt_rand(0, 6); $i > 0; --$i) {
        $value = pick([mt_rand(0, 99), 'v'.mt_rand(0, 99), null, [1], 1.5]);
        if ($isList) {
            $entries[] = $value;
        } else {
            $entries[pick(KEYS)] = $value;
        }
    }
    $removed = 0 === mt_rand(0, 3) ? pick([4, 7, 0, -3, 'z', PHP_INT_MAX]) : null;
    if (null !== $removed && array_key_exists($removed, $entries)) {
        $removed = null;
    }
    $array = $entries;
    if (null !== $removed) {
        $array[$removed] = 0;
        unset($array[$removed]);
    }

    return [$array, ['array' => bin2hex(serialize($entries)), 'removed' => $removed]];
}

/** One random call of each array function. */
function arrays(int $seed): array
{
    mt_srand($seed);
    $cases = [];
    $lengths = [0, 0, 1, 1, 2, 3, 5, 7, -1, -1, -2, -4, -7, PHP_INT_MAX, PHP_INT_MIN];

    [$array, $input] = draw();
    $offset = pick($lengths);
    $length = pick([null, null, ...$lengths]);
    $preserve = (bool) mt_rand(0, 1);
    $cases[] = ['array_slice', [$input], [$offset, $length, $preserve], call(array_slice(...), [$array, $offset, $length, $preserve])];

    $arrays = $inputs = [];
    for ($i = pick([0, 1, 1, 2, 2, 3]); $i > 0; --$i) {
        [$arrays[], $inputs[]] = draw();
    }
    $cases[] = ['array_merge', $inputs, [], call(array_merge(...), $arrays)];

    [$array, $input] = draw();
    $case = pick([CASE_LOWER, CASE_UPPER]);
    $cases[] = ['array_change_key_case', [$input], [$case], call(array_change_key_case(...), [$array, $case])];

    [$array, $input] = draw();
    $left = null;
    $popped = call(static function () use (&$array): mixed {
        $value = array_pop($array);

        return is_array($value) ? 'an array' : $value;
    }, []);
    $cases[] = ['array_pop', [$input], [], $popped + ['left' => state($array)]];

    return $cases;
}

const VALUES = [null, true, false, 0, -7, 1.5, 1e25, NAN, '', 'abc', 'ABC xyz', "\xc3\xa9\xc3\x89", ' 1.25', '1.25 ', '1.25x', '1e3', '.5', '0x1A', "1\n", [], [1]];

function arguments(): array
{
    $cases = [];
    $all = [...VALUES, "hello wORLD\tfoo\nbar\rbaz\x0bqux\x0cquux-a \xc3\xa9 b", new stdClass(), new Text(), implode('', array_map(chr(...), range(0, 255)))];
    foreach ($all as $value) {
        foreach (['strtoupper', 'strtolower', 'ucfirst', 'lcfirst', 'ucwords', 'gettype', 'is_scalar'] as $function) {
            $cases[] = [$function, [written($value)], call($function(...), [$value])];
        }
        $cases[] = ['round', [written($value)], call(round(...), [$value, 1])];
        if (!is_array($value)) {
            $cases[] = ['array_slice', [written($value)], call(array_slice(...), [$value, 0])];
            $cases[] = ['array_change_key_case', [written($value)], call(array_change_key_case(...), [$value])];
            $cases[] = ['array_merge', [written($value)], call(array_merge(...), [$value])];
            $cases[] = ['array_merge', [written([1]), written($value)], call(array_merge(...), [[1], $value])];
            $cases[] = ['array_pop', [written($value)], call(static function () use ($value) { return array_pop($value); }, [])];
        }
    }

    return $cases;
}

function digits(int $count): string
{
    $digits = '';
    while ($count-- > 0) {
        $digits .= mt_rand(0, 9);
    }

    return $digits;
}

/** The float `$steps` floats after `$float`. */
function neighbour(float $float, int $steps): float
{
    return unpack('E', pack('J', unpack('J', pack('E', $float))[1] + $steps))[1];
}

/** `[$num, $precision, round($num, $precision)]` for one seed. */
function rounded(int $seed): array
{
    mt_srand($seed);
    $precision = mt_rand(-5, 20);
    switch (mt_rand(0, 9)) {
        case 0: // Any bits.
            $num = unpack('E', pack('J', mt_rand() << 33 ^ mt_rand() << 11 ^ mt_rand()))[1];
            break;
        case 1:
            $num = (float) (digits(mt_rand(1, 10)).'.'.digits(mt_rand(1, 8)));
            break;
        case 2: // A tie in decimal,
        case 3:
            $precision = mt_rand(0, 12);
            $num = (float) (digits(mt_rand(1, 9)).'.'.digits($precision).'5');
            break;
        case 4: // and next to one.
            $precision = mt_rand(0, 10);
            $num = neighbour((float) (digits(mt_rand(1, 6)).'.'.digits($precision).'5'), mt_rand(-3, 3));
            break;
        case 5:
            $precision = -mt_rand(0, 12);
            $num = (float) (digits(mt_rand(1, 6)).'5'.str_repeat('0', max(0, -$precision - 1)));
            break;
        case 6: // As many digits as a float has.
            $precision = mt_rand(-3, 17);
            $num = mt_rand() / mt_getrandmax() * 10 ** mt_rand(-3, 17);
            break;
        case 7:
            $precision = mt_rand(-4, 4);
            $num = (float) (digits(mt_rand(14, 19)).'.'.digits(mt_rand(0, 4)));
            break;
        case 8: // Scaled, 15 or 16 digits.
            $precision = mt_rand(-25, 25);
            $num = neighbour((float) (mt_rand(1, 99999999).digits(mt_rand(6, 9)).'e'.-$precision), mt_rand(-2, 2));
            break;
        case 9:
            $precision = mt_rand(-310, 330);
            $num = (float) (digits(mt_rand(1, 17)).'e'.mt_rand(-330, 300));
            break;
    }
    if (1 === mt_rand(0, 1)) {
        $num = -$num;
    }

    return [bin2hex(pack('E', $num)), $precision, bin2hex(pack('E', round($num, $precision)))];
}

$seeds = isset($argv[2]) ? range((int) $argv[1], $argv[1] + $argv[2] - 1) : range(1, 1500);
$recorded = ['arrays' => array_merge(...array_map(arrays(...), $seeds)), 'round' => []];
foreach ($seeds as $seed) {
    for ($i = 0; $i < 4; ++$i) {
        $recorded['round'][] = rounded(1000 * $seed + $i);
    }
}
$recorded['arguments'] = arguments();
foreach ([0.0, -0.0, NAN, INF, -INF, 2.5, -2.5, 5e-324, PHP_FLOAT_MAX, 0.5, 0.49999999999999994, 1e15, 123456789012345678.0] as $num) {
    foreach ([0, 1, -1, 22, 23, -22, -23, 210, -210, 308, 309, 400, -308, -309, -400, PHP_INT_MAX, PHP_INT_MIN] as $precision) {
        $recorded['round'][] = [bin2hex(pack('E', $num)), $precision, bin2hex(pack('E', round($num, $precision)))];
    }
}
$recorded['ucwords'] = [];
foreach (['', '-', ' -', 'x', 'l', "\xa9"] as $separators) {
    foreach (['', 'hello-world foo', 'axbxc xx', "\xc3\xa9a b"] as $string) {
        $recorded['ucwords'][] = [bin2hex($string), bin2hex($separators), bin2hex(ucwords($string, $separators))];
    }
}
$resource = fopen('php://memory', 'r');
$recorded['resources'] = [gettype($resource), is_scalar($resource)];
fclose($resource);
$recorded['resources'] = [$recorded['resources'], [gettype($resource), is_scalar($resource)]];
$recorded['round_int'] = [];
foreach ([0, 5, -5, 15, 25, 149, 9007199254740993, PHP_INT_MAX, PHP_INT_MIN] as $num) {
    foreach ([0, 1, -1, -2, -3, -18, -19, -20, -400] as $precision) {
        $recorded['round_int'][] = [$num, $precision, bin2hex(pack('E', round($num, $precision)))];
    }
}
$recorded['case'] = [];
foreach ([2, -1, PHP_INT_MAX] as $case) {
    $recorded['case'][] = [$case, call(array_change_key_case(...), [['aB' => 1], $case])];
}
echo json_encode($recorded, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
