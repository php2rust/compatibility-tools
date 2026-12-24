<?php
// base64_decode($text, true), for
// crates/php2rs-compatibility-tools/tests/value/data/base64_strict.json (scripts/record.sh
// value-base64-strict): each input in base64, and the result in hex, or
// null where PHP returns false. Covers whitespace, padding and bad bytes.

$inputs = [
    '', 'Zm9v', 'Zm9', 'Zm', 'Z', 'Zm9vZ', 'Zm==', 'Zm=', 'Zm9=', 'Zm9==', 'Zm===', 'Zm9v=', 'Zm9v==',
    'Zm9v====', 'Zm=9v', 'Zh==', 'Zm9vOmJhcg==', "Zm9v\nOmJh\ncg==\n", ' Zm9v', 'Zm9v ', 'Zm 9v',
    "Zm\t9v", "Zm\r9v", "Zm\x0b9v", "Zm\x0c9v", "Zm\x009v", 'Zm= =', 'Zm =', "Zm==\n", 'Zm== Zg',
    'Zm9v!', 'Zm9v-', 'Zm9v_', '====', '=', "\n", 'Zg=a', 'Zm9vOmJhcg==x', 'Zm9vO', 'YWJjZA=',
    'YWJjZA= =', 'Zm9vOmJhc', "YWJj\r\nZGVm\r\n", 'Zm9v=Zg', "=\n", 'Zm9vOm==', 'Zm9vOmI=',
];

$out = [];
foreach ($inputs as $input) {
    $result = base64_decode($input, true);
    $out[] = [base64_encode($input), false === $result ? null : bin2hex($result)];
}

echo json_encode(['php' => PHP_VERSION, 'cases' => $out], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
