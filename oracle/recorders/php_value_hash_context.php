<?php
// hash_init('md5'), hash_update(), hash_final(), hash_copy() and the
// HashContext's __serialize() answers for
// crates/php2rs-compatibility-tools/tests/value/data/hash_context.json (scripts/record.sh
// value-hash-context): for each list of chunks, the serialized state after
// each hash_update() (the buffer in hexadecimal), the digest, and what a
// finalized context and another algorithm throw.

error_reporting(E_ALL);

function state(HashContext $h): array
{
    $s = $h->__serialize();
    $s[2] = array_map(fn ($v) => is_string($v) ? bin2hex($v) : $v, $s[2]);

    return $s;
}

function throws(callable $f): array
{
    try {
        $f();

        return ['returns'];
    } catch (\Throwable $e) {
        return [$e::class, $e->getMessage()];
    }
}

$lists = [
    [],
    [''],
    ['foo'],
    ['foo', 'bar'],
    [str_repeat('a', 55)],
    [str_repeat('a', 56)],
    [str_repeat('a', 63), 'b'],
    [str_repeat('abcdefgh', 8)],
    [str_repeat('abcdefgh', 9)],
    ['abc', str_repeat('x', 100), 'yz', str_repeat("\0\xff", 70)],
    [str_repeat('The quick brown fox jumps over the lazy dog. ', 30)],
];
$out = ['cases' => []];
foreach ($lists as $chunks) {
    $h = hash_init('md5');
    $states = [state($h)];
    foreach ($chunks as $chunk) {
        hash_update($h, $chunk);
        $states[] = state($h);
    }
    $copy = hash_copy($h);
    $out['cases'][] = [
        'chunks' => array_map('bin2hex', $chunks),
        'states' => $states,
        'final' => hash_final($h),
        'copy_final' => hash_final($copy),
    ];
}
$h = hash_init('md5');
hash_final($h);
$out['finalized'] = [
    'update' => throws(fn () => hash_update($h, 'x')),
    'final' => throws(fn () => hash_final($h)),
    'copy' => throws(fn () => hash_copy($h)),
    'serialize' => throws(fn () => $h->__serialize()),
];
$out['unknown_algo'] = throws(fn () => hash_init('nope'));

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
