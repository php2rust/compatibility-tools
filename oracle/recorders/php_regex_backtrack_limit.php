<?php
// pcre.backtrack_limit and preg_last_error(), for
// crates/php2rust-regex/tests/data/backtrack_limit.json (scripts/record.sh
// regex-backtrack-limit). Each case: the function, pattern, subject,
// pcre.jit, pcre.backtrack_limit, then the result (false and null kept),
// preg_last_error() and preg_last_error_msg() after the call.
//
// The inputs include guzzlehttp/psr7's HeaderTest::testParseReportsPcreFailures
// (Header::parse()'s pattern, limit 0) and league/commonmark's
// DisallowedRawHtmlRendererTest::testRegexErrorIsNotTreatedAsNoMatch
// (DisallowedRawHtmlRenderer's pattern, limit 1 without the JIT).

$header = '/^=*(<[^>]+>|[^=]+)=*(.*)$/Ds';
$commonmark = '/<(\/?(?:script|regex\-error\-test)(?:[\s\/>]|$))/i';

$cases = [];
foreach (['1', '0'] as $jit) {
    foreach (['0', '1'] as $limit) {
        foreach ([
            ['preg_match', $header, 'rel=front'],
            ['preg_replace', $commonmark, '<script>alert(1)</script>'],
            ['preg_match', '/a/', 'a'],
            ['preg_match', '/a/', 'b'],
            ['preg_match', '/a/', ''],
            ['preg_match', '/x/', 'abc'],
            ['preg_match', '/^a/', 'b'],
            ['preg_match', '//', 'abc'],
            ['preg_match', '/\d+/', 'abc123'],
            ['preg_match_all', '/a/', 'aa'],
            ['preg_match_all', '/a/', 'bb'],
            ['preg_replace', '/a/', 'aa'],
            ['preg_replace', '/a/', 'xx'],
            ['preg_replace_callback', '/a/', 'aa'],
        ] as [$function, $pattern, $subject]) {
            $cases[] = [$function, $pattern, $subject, $jit, $limit];
        }
    }
}
// The default limit
foreach ([['preg_match', $header, 'rel=front'], ['preg_replace', $commonmark, '<script>alert(1)</script>']] as [$function, $pattern, $subject]) {
    $cases[] = [$function, $pattern, $subject, '1', '1000000'];
}

function run(string $function, string $pattern, string $subject): mixed
{
    return match ($function) {
        'preg_match' => preg_match($pattern, $subject),
        'preg_match_all' => preg_match_all($pattern, $subject),
        'preg_replace' => preg_replace($pattern, '&lt;$1', $subject),
        'preg_replace_callback' => preg_replace_callback($pattern, static fn (array $m): string => '[' . $m[0] . ']', $subject),
    };
}

$out = [];
foreach ($cases as [$function, $pattern, $subject, $jit, $limit]) {
    ini_set('pcre.jit', $jit);
    ini_set('pcre.backtrack_limit', $limit);
    $result = run($function, $pattern, $subject);
    $out[] = [$function, $pattern, $subject, $jit, $limit, $result, preg_last_error(), preg_last_error_msg()];
    ini_set('pcre.jit', '1');
    ini_set('pcre.backtrack_limit', '1000000');
}

// ini_set() and ini_get(), and the error state a later call clears
$settings = [
    'default_limit' => ini_get('pcre.backtrack_limit'),
    'default_jit' => ini_get('pcre.jit'),
    'set_returns' => ini_set('pcre.backtrack_limit', '0'),
    'after_set' => ini_get('pcre.backtrack_limit'),
    'fails' => preg_match('/a/', 'a'),
    'error' => preg_last_error(),
    'restore_returns' => ini_set('pcre.backtrack_limit', '1000000'),
    'error_kept' => preg_last_error(),
    'matches' => preg_match('/a/', 'a'),
    'error_cleared' => preg_last_error(),
    'error_msg_cleared' => preg_last_error_msg(),
    'constant' => PREG_BACKTRACK_LIMIT_ERROR,
];

echo json_encode(['php' => PHP_VERSION, 'pcre' => PCRE_VERSION, 'settings' => $settings, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
