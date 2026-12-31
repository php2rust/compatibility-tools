<?php
// preg_replace($pattern, $replacement, $subject, $limit, $count) for
// crates/php2rs-compatibility-tools/tests/regex/data/replace.json
// (scripts/record.sh regex-replace): the references in the replacement, the
// characters that a backslash keeps, and the limit. Each case: pattern,
// replacement, subject, limit, the result and the number of replacements.

$cases = [];
$replacements = [
    '[$0]', '[$1]', '[\1]', '[${1}]', '[${1}1]', '[$11]', '[$011]', '[$01]', '[${01}]', '[${012}]', '[${1]', '[${}]',
    '[${a}]', '[$]', '$', '\\', '[$$1]', '[\\\\1]', '[\\\\\1]', '[\\$1]', '[\\\\$1]', '[\{1}]', '[\\\\]', '[\\\\\\\\]',
    '[$2]', '[$3]', '[$9]', '[$99]', '[$100]', '[\0\0]', '[$1$1]', '[$1\\$1]', '[\a]', '[$ 1]', '[é$1]', "[\0$1]",
];
foreach ($replacements as $replacement) {
    $cases[] = ['/(a)(x)?b(c)?/', $replacement, '-abc-ab-', -1];
    $cases[] = ['/(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)(k)/', $replacement, 'abcdefghijk', -1];
}
foreach ([-1, 0, 1, 2, 3, 9] as $limit) {
    $cases[] = ['/a/', 'b', 'aaa', $limit];
    $cases[] = ['/x*/', '-', 'axb', $limit];
    $cases[] = ['/(?<=a)a(?=a)/', '-', 'aaaa', $limit];
    $cases[] = ['/x/', '-', 'aaaa', $limit];
}

$out = [];
foreach ($cases as [$pattern, $replacement, $subject, $limit]) {
    $result = preg_replace($pattern, $replacement, $subject, $limit, $count);
    $out[] = [$pattern, $replacement, $subject, $limit, $result, $count];
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
