<?php
// Closures that throw: the caller catches the same object, and
// filter_var() with FILTER_CALLBACK stops at the first exception.
// Output: {"same": {name: bool}, "filter": [[value, options, the text that
// throws, texts the closure got, result]]}; a result is ["value", value] or
// ["throws", same object, class, message, code, previous class].

/** Runs $f and tells whether what it throws is $e. */
function caught(Throwable $e, Closure $f): ?bool
{
    try {
        $f();
    } catch (Throwable $got) {
        return $got === $e;
    }

    return null;
}

$e = new RangeException('from the closure', 7, new LogicException('before'));
$throw = static function () use ($e) { throw $e; };
$same = [
    'call' => caught($e, $throw),
    '__invoke' => caught($e, static fn () => $throw->__invoke()),
    '__INVOKE' => caught($e, static fn () => $throw->__INVOKE()),
    'array_map' => caught($e, static fn () => array_map($throw, [1])),
    'returns' => caught($e, static fn () => 1),
];
try {
    try {
        $throw();
    } finally {
        throw new DomainException('from finally');
    }
} catch (Throwable $got) {
    $same['previous'] = $got->getPrevious() === $e;
}

$filter = [];
$values = ['a', 'b', 5, null, ['a', 'b', 'c'], ['a', ['b', 'c'], 'd'], ['k' => 'b', 'l' => ['m' => 'a']], []];
$flags = [null, 0, FILTER_NULL_ON_FAILURE, FILTER_REQUIRE_ARRAY, FILTER_FORCE_ARRAY, FILTER_REQUIRE_SCALAR, FILTER_REQUIRE_ARRAY | FILTER_NULL_ON_FAILURE];
foreach ($values as $value) {
    foreach ($flags as $flag) {
        foreach (['a', 'b', 'c', '5', '', 'never'] as $at) {
            foreach ([false, true] as $default) {
                $got = [];
                $options = null === $flag ? [] : ['flags' => $flag];
                if ($default) {
                    $options['default'] = 'D';
                }
                $closure = static function ($text) use ($e, $at, &$got) {
                    $got[] = $text;
                    if ($text === $at) {
                        throw $e;
                    }

                    return strtoupper($text);
                };
                try {
                    $result = ['value', filter_var($value, FILTER_CALLBACK, $options + ['options' => $closure])];
                } catch (Throwable $t) {
                    $result = ['throws', $t === $e, $t::class, $t->getMessage(), $t->getCode(), $t->getPrevious()::class];
                }
                // An object, so that [] and {} stay apart
                $filter[] = [$value, (object) $options, $at, $got, $result];
            }
        }
    }
}
echo json_encode(['same' => $same, 'filter' => $filter], JSON_THROW_ON_ERROR), "\n";
