<?php
// preg_match($pattern, $subject, $m, PREG_OFFSET_CAPTURE, $offset), for
// crates/php2rs-compatibility-tools/tests/regex/data/offset.json (scripts/record.sh
// regex-offset): what `\G`, `^`, `\A`, `\b` and look-behinds see when the
// match starts at an offset, and where `/A` anchors. Each case: pattern, subject, offset, and the
// whole match as [text, byte offset], or null where nothing matches.

$cases = [
    ['/\Gbc/', 'abcdef', 1],
    ['/\Gzz/', 'abcdef', 1],
    ['/\Gbc/', 'abcdef', 0],
    ['/\G\b\w+/', 'foobar', 3],
    ['/\G\b\w+/', 'foo bar', 4],
    ['/\G\b\w+/', 'foo bar', 3],
    ['/\G\B\w+/', 'foobar', 3],
    ['/^bc/', 'abcdef', 1],
    ['/\Abc/', 'abcdef', 1],
    ['/^cd/m', "ab\ncd", 1],
    ['/(?<=a)bc/', 'abcdef', 1],
    ['/\G(?<=a)bc/', 'abcdef', 1],
    ['/\G(?<![a-z])bc/', 'abcdef', 1],
    ['/\Gто/u', 'Это тест', 2],
    ['/\G\bтест/u', 'Это тест', 7],
    ['/\G\bтест/u', 'Это тест', 9],
    ['/\G[ \t]*(?:`{3,}+(?!.*`)|~{3,})/', '  ```php', 0],
    ['/\G(?:\*[ \t]*){3,}$/', 'ab***', 2],
    ['/\G[\]^_]/', 'xa^b', 2],
    ['/x|\Gb/', 'abx', 1],
    ['/(?:\G|,)\d/', '1,2', 1],
    ['/(?:\G|,)\d/', '12', 1],
    // `/A` anchors at the offset, not at the subject's start
    ['/bc/A', 'abcdef', 1],
    ['/bc/A', 'abcdef', 0],
    ['/c/A', 'abcdef', 1],
    ['/\w+/A', 'foo bar', 4],
    ['/^b/A', 'ab', 1],
    ['/(?<=a)b/A', 'ab', 1],
    ['/x|b/A', 'abx', 1],
    ['/тест/Au', 'Это тест', 7],
];

$out = [];
foreach ($cases as [$pattern, $subject, $offset]) {
    $result = preg_match($pattern, $subject, $m, PREG_OFFSET_CAPTURE, $offset);
    $out[] = [$pattern, $subject, $offset, 1 === $result ? $m[0] : null];
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
