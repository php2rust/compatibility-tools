<?php
// Searches through long subjects, for
// crates/php2rs-compatibility-tools/tests/regex/data/long_subject.json (scripts/record.sh
// regex-long-subject): a match that is far from the start of the search is
// still found, because pcre.backtrack_limit counts for one start position at
// a time. Each case: the pattern, the subject's start, the repeated piece,
// how often it is repeated, the subject's end, pcre.jit, then the byte
// ranges of the preg_match_all() matches (false when it fails) and
// preg_last_error().
//
// The first two are league/commonmark's email autolinks (the pathological
// script's "Email autolink candidates each followed by another @" and
// "Email autolink with a long xmpp resource").
//
// PHP caches a compiled pattern with the pcre.jit it was compiled under, so
// the two settings are recorded in two processes.

if (!isset($argv[1])) {
    $cases = [];
    foreach (['0', '1'] as $jit) {
        $json = shell_exec(implode(' ', array_map(escapeshellarg(...), [PHP_BINARY, '-d', "pcre.jit=$jit", __FILE__, $jit])));
        array_push($cases, ...json_decode($json, true, flags: JSON_THROW_ON_ERROR));
    }
    echo json_encode(['php' => PHP_VERSION, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
    exit;
}

$email = '/(?:\G(?<=[A-Za-z0-9\-_])(?:\.[A-Za-z0-9][A-Za-z0-9\-_]*+){1,64}+|(?:(?<![A-Za-z0-9])(?:mailto|xmpp):|\G|(?<![A-Za-z0-9.\-_+]))[A-Za-z0-9.\-_+]++@[A-Za-z0-9\-_]*+(?:(?:\.[A-Za-z0-9][A-Za-z0-9\-_]*+){1,64}+(?:(?<=[A-Za-z])|(?!@))|(?!@|\.[A-Za-z0-9])))/';

$cases = [];
foreach ([
    [$email, '', 'a.1@', 100000, ' contact@example.com'],
    [$email, 'xmpp:a@b.c/', 'a.', 200000, 'a'],
    // A lookaround keeps the search on the backtracking engine
    ['/(?<!a)(?:b|c)d(?=e)/', '', 'bcbdcbcd', 100000, 'xcde'],
    ['/(?<!a)(?:b|c)d(?=e)/', '', 'bcbdcbcd', 100000, 'xcd'],
    ['/(?<!a)(?:b|c)d(?=e)/u', '', 'bécbd', 150000, 'écde'],
    ['/(\w)(?!\1)(?:x|y)*+z/', '', 'aab', 200000, 'xyxz'],
    // \G matches where the search starts, not at each start position
    ['/\Ga|(?<!b)c(?=d)/', 'a', 'bcbad', 200000, 'xcd'],
    ['/(?<!^)\Ga|(?<!b)c(?=d)/', 'b', 'bcbad', 200000, 'xcd'],
    // Anchored patterns have only one start position
    ['/^(?<!a)b(?=c)/', '', 'xb', 300000, 'bc'],
    ['/^(?<!a)b(?=c)/m', '', "xb\n", 200000, 'bc'],
    ['/(?<!a)b(?=c)/A', '', 'xb', 300000, 'bc'],
    // One start position that needs more steps than the limit allows
    ['/^(?:(x+)x+)+\1[^x]/', '', 'x', 30, ''],
    ['/(?<!y)(?:(x+)x+)+\1[^x]/', 'z', 'x', 30, ''],
] as $case) {
    [$pattern, $start, $piece, $times, $end] = $case;
    $count = preg_match_all($pattern, $start . str_repeat($piece, $times) . $end, $matches, PREG_OFFSET_CAPTURE);
    $ranges = $count === false ? false : array_map(static fn(array $m): array => [$m[1], $m[1] + strlen($m[0])], $matches[0]);
    if ($ranges !== false && count($ranges) > 5) {
        throw new LogicException("too many matches to record: $pattern");
    }
    $cases[] = [...$case, $argv[1], $ranges, preg_last_error()];
}
echo json_encode($cases, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
