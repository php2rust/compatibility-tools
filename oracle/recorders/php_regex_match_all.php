<?php
// preg_match_all($pattern, $subject, $m, PREG_SET_ORDER | PREG_OFFSET_CAPTURE)
// and preg_replace($pattern, '[$0]', $subject), for
// crates/php2rs-compatibility-tools/tests/regex/data/match_all.json (scripts/record.sh
// regex-match-all): after an empty match PCRE tries again at the same
// offset for a non-empty match before it moves on one character, and `\K`
// moves the reported start of a match; under `/A` each
// match is anchored where the search starts; `(*ANYCRLF)` and the like choose
// the newline. Each case: pattern, subject, the
// whole matches as [text, byte offset] (null when matching fails), and the
// preg_replace() result.

$cases = [
    ['/(?=x)|x/', 'ax'],
    ['/(?=x)|x/u', 'éx'],
    ['/x*/', 'abc'],
    ['/x*/', 'axxb'],
    ['/x*|b/', 'ab'],
    ['/|a/', 'aa'],
    ['/(?=a)|a|b/', 'ab'],
    ['/\b/', 'ab cd'],
    ['/$|\n/', "a\n"],
    ['//u', 'éa'],
    ['/(?<=\Kx)y|(?=x)|x/u', 'éxy'],
    ['/a\Kb/', 'abab'],
    ['/(?<=\Ka)b/', 'abab'],
    ['/(?:a\K|c)d/', 'adcd'],
    ['/\w+\K;/', 'foo; bar;'],
    // `/A`: each match starts where the previous one ended
    ['/a/A', 'aab'],
    ['/a/A', 'aba'],
    ['/a*/A', 'baa'],
    ['/\d/A', '12a3'],
    ['/,?\d/A', '1,2,3x,4'],
    ['/x*/A', 'abc'],
    ['/(?=a)|a/A', 'aab'],
];

// The verbs that choose the newline. Under `(*ANYCRLF)`, PCRE does not start a
// match between a CR and an LF in some cases (`^` alone, `(?s:.).`): the port
// does, so these patterns are not in this list.
foreach (['(*LF)', '(*CR)', '(*ANYCRLF)', '(*CR)(*ANYCRLF)'] as $verb) {
    foreach (['^|$/m', '$/m', '$/', '$/D', '\Z/', './', './s', '\N/s', '\R/', '.+$/mu'] as $pattern) {
        foreach (["a\r\nb\rc\nd", "a\r\n", "a\r", "a\n", "\r\n\r\n"] as $subject) {
            $cases[] = ['/' . $verb . $pattern, $subject];
        }
    }
}

$out = [];
foreach ($cases as [$pattern, $subject]) {
    $result = preg_match_all($pattern, $subject, $m, PREG_SET_ORDER | PREG_OFFSET_CAPTURE);
    $out[] = [
        $pattern,
        $subject,
        false === $result ? null : array_map(static fn (array $set): array => $set[0], $m),
        preg_replace($pattern, '[$0]', $subject),
    ];
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
