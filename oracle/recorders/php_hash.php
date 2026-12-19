<?php

// hash(), hash_hmac(), hash_init()/hash_update()/hash_final() and
// hash_equals(), and the errors for names that cannot be used. The inputs
// are the first $length bytes of one fixed sequence (see data()), so that
// only the lengths are recorded: around the block sizes of each algorithm
// and, for xxh3, its length classes. Arguments: the first length and the
// number of lengths of a held-out run.

const ALGORITHMS = ['md5', 'sha1', 'sha224', 'sha256', 'sha384', 'sha512', 'sha512/224', 'sha512/256', 'crc32b', 'xxh64', 'xxh3', 'xxh128'];

function data(int $length, int $from = 0): string
{
    $data = '';
    for ($i = $from; $i < $from + $length; ++$i) {
        $data .= chr(($i * 167 + intdiv($i, 251) * 13 + 5) & 255);
    }

    return $data;
}

function thrown(callable $call): array
{
    try {
        return ['ok', $call()];
    } catch (\Throwable $e) {
        return [get_class($e), $e->getMessage()];
    }
}

$lengths = $argc > 2
    ? range((int) $argv[1], (int) $argv[1] + (int) $argv[2] - 1)
    : [...range(0, 260), 511, 512, 513, 1023, 1024, 1025, 1088, 2048, 4095, 4096, 4097, 10000];
$recorded = ['algorithms' => ALGORITHMS, 'hash' => [], 'hmac' => [], 'parts' => [], 'names' => [], 'equals' => []];
foreach ($lengths as $length) {
    $data = data($length);
    $recorded['hash'][] = [$length, array_map(fn ($algo) => hash($algo, $data), ALGORITHMS)];
}

// Keys shorter than, equal to and longer than a block (64 or 128 bytes).
$cryptographic = array_values(array_intersect(ALGORITHMS, hash_hmac_algos()));
foreach ([0, 1, 20, 63, 64, 65, 127, 128, 129, 300] as $key) {
    foreach (array_slice($lengths, 0, 300, true) as $i => $length) {
        if ($i % 13 === 0) {
            $digests = array_map(fn ($algo) => hash_hmac($algo, data($length), data($key, 1000)), $cryptographic);
            $recorded['hmac'][] = [$key, $length, $digests];
        }
    }
}

// The same data in parts of one size.
foreach ([1, 7, 64, 100, 256] as $part) {
    foreach ([0, 1, 63, 64, 240, 241, 1000, 3000] as $length) {
        $digests = [];
        foreach (ALGORITHMS as $algo) {
            $context = hash_init($algo);
            foreach (str_split(data($length), $part) as $chunk) {
                hash_update($context, $chunk);
            }
            $digests[] = bin2hex(hash_final($context, true));
        }
        $recorded['parts'][] = [$part, $length, $digests];
    }
}

foreach (['', 'nope', "md5\0", ' md5', 'MD5', 'Sha512/256', 'sha-256', 'sha512256', 'CRC32B', 'XXH128', ...array_values(array_diff(hash_algos(), ALGORITHMS))] as $algo) {
    $recorded['names'][] = [
        bin2hex($algo),
        in_array($algo, hash_algos(), true),
        thrown(fn () => hash($algo, 'x')),
        thrown(fn () => hash_hmac($algo, 'x', 'k')),
        thrown(fn () => hash_final(hash_init($algo))),
    ];
}
foreach (['crc32b', 'xxh64', 'xxh3', 'xxh128'] as $algo) {
    $recorded['names'][] = [bin2hex($algo), true, thrown(fn () => hash($algo, 'x')), thrown(fn () => hash_hmac($algo, 'x', 'k')), thrown(fn () => hash_final(hash_init($algo)))];
}

foreach (['', 'a', 'A', 'ab', "a\0", 'abc'] as $known) {
    foreach (['', 'a', 'ab', "a\0", 'abd'] as $user) {
        $recorded['equals'][] = [bin2hex($known), bin2hex($user), hash_equals($known, $user)];
    }
}

echo json_encode($recorded, JSON_THROW_ON_ERROR), "\n";
