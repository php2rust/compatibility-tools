<?php
// The code points outside ASCII of \pL and \pN, which
// FILTER_FLAG_EMAIL_UNICODE lets in: the ranges of
// crates/php2rs-compatibility-tools/data/value/letters.tsv
// (scripts/record.sh value-letters).

$ranges = [];
for ($c = 0x80; $c <= 0x10FFFF; ++$c) {
    if (0xD800 === $c) {
        $c = 0xE000;
    }
    if (false === filter_var(mb_chr($c).'@example.com', FILTER_VALIDATE_EMAIL, FILTER_FLAG_EMAIL_UNICODE)) {
        continue;
    }
    if ($ranges && end($ranges)[1] === $c - 1) {
        $ranges[array_key_last($ranges)][1] = $c;
    } else {
        $ranges[] = [$c, $c];
    }
}
foreach ($ranges as [$first, $last]) {
    printf("%x\t%x\n", $first, $last);
}
