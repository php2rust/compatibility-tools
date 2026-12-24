<?php
// pcre.backtrack_limit and preg_last_error(), for
// crates/php2rs-compatibility-tools/tests/regex/data/backtrack_limit.json (scripts/record.sh
// regex-backtrack-limit). Each case: the function, pattern, subject,
// pcre.jit, pcre.backtrack_limit, then the result, preg_last_error() and
// preg_last_error_msg().
//
// The first two inputs are guzzlehttp/psr7's
// HeaderTest::testParseReportsPcreFailures (limit 0) and league/commonmark's
// DisallowedRawHtmlRendererTest::testRegexErrorIsNotTreatedAsNoMatch (limit 1
// without the JIT).
//
// PHP caches a compiled pattern with the pcre.jit it was compiled under, so
// the two settings are recorded in two processes.

if (!isset($argv[1])) {
    $cases = [];
    foreach (['0', '1'] as $jit) {
        $json = shell_exec(implode(' ', array_map(escapeshellarg(...), [PHP_BINARY, '-d', "pcre.jit=$jit", __FILE__, $jit])));
        array_push($cases, ...json_decode($json, true, flags: JSON_THROW_ON_ERROR));
    }
    $settings = [
        'default_limit' => ini_get('pcre.backtrack_limit'),
        'default_jit' => ini_get('pcre.jit'),
        'set_returns' => ini_set('pcre.backtrack_limit', '0'),
        'after_set' => ini_get('pcre.backtrack_limit'),
        'fails' => preg_match('/a+/', 'a'),
        'error' => preg_last_error(),
        'restore_returns' => ini_set('pcre.backtrack_limit', '1000000'),
        'error_kept' => preg_last_error(),
        'matches' => preg_match('/a+/', 'a'),
        'error_cleared' => preg_last_error(),
        'error_msg_cleared' => preg_last_error_msg(),
    ];
    // Compiled with the JIT, then run with pcre.jit off: still the JIT's count
    preg_match('/qa/', 'qa');
    ini_set('pcre.jit', '0');
    ini_set('pcre.backtrack_limit', '0');
    $settings['jit_kept'] = preg_match('/qa/', 'qa');
    echo json_encode(['php' => PHP_VERSION, 'settings' => $settings, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
    exit;
}

$inputs = [
    ['preg_match', '/^=*(<[^>]+>|[^=]+)=*(.*)$/Ds', 'rel=front'],
    ['preg_replace', '/<(\/?(?:script|regex\-error\-test)(?:[\s\/>]|$))/i', '<script>alert(1)</script>'],
    ['preg_match_all', '/a+/', 'aba'],
    ['preg_replace', '/a+/', 'aa'],
    ['preg_replace', '/a+/', 'xx'],
    ['preg_replace_callback', '/a+/', 'aa'],
    ['preg_match', '/(?:x+x+)+(?=y)/', str_repeat('x', 30)],
    ['preg_match', '/^(?:(x+)x+)+\1[^x]/', str_repeat('x', 30)],
];
foreach ([
    ['/a/', 'a'], ['/a/', 'b'], ['/a/', ''], ['/a/', 'xxxxa'], ['/^a/', 'b'], ['//', 'abc'], ['//', ''],
    ['/^/', ''], ['/$/', 'a'], ['/(?=a)/', 'a'], ['/\Ga/', 'a'], ['/a/A', 'a'], ['/[^a]b/', 'ab'], ['/./u', 'é'],
    ['/a+/', 'a'], ['/a*/', 'a'], ['/a?/', 'a'], ['/a?b/', 'b'], ['/a++/', 'a'], ['/a+?b/', 'aab'], ['/a+b/', 'aab'],
    ['/a{2}/', 'aa'], ['/a{2,}/', 'aaaa'], ['/[^=]+/', 'rel'], ['/([^=]+)/', 'rel'], ['/(a)+/', 'aa'], ['/(a)/', 'a'],
    ['/a|b/', 'b'], ['/(?:a|bc)d/', 'bcd'], ['/[ab]/', 'b'], ['/\d*x/', '12x'], ['/.*/', 'abc'], ['/.*c/s', 'abc'],
    ['/^=*x/', 'x'], ['/x=*/', 'x'], ['/a(?:b)?/', 'ab'], ['/(?>a+)b/', 'aab'], ['/\s*,\s*/', 'a , b'], ['/é+/u', 'éé'],
    ['/[a-z]+@[a-z]+/', 'foo@bar'], ['/(?=a+)a/', 'a'], ['/a|b+/', 'a'],
] as [$pattern, $subject]) {
    $inputs[] = ['preg_match', $pattern, $subject];
}

$out = [];
foreach ($inputs as [$function, $pattern, $subject]) {
    foreach (['0', '1', '1000000'] as $limit) {
        ini_set('pcre.backtrack_limit', $limit);
        $result = match ($function) {
            'preg_match' => preg_match($pattern, $subject),
            'preg_match_all' => preg_match_all($pattern, $subject),
            'preg_replace' => preg_replace($pattern, '&lt;$1', $subject),
            'preg_replace_callback' => preg_replace_callback($pattern, static fn (array $m): string => '[' . $m[0] . ']', $subject),
        };
        $out[] = [$function, $pattern, $subject, $argv[1], $limit, $result, preg_last_error(), preg_last_error_msg()];
        ini_set('pcre.backtrack_limit', '1000000');
    }
}
echo json_encode($out, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
