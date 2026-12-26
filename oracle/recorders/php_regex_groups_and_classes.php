<?php
// Quantifiers after a lookaround, and POSIX classes and properties under /u, for
// crates/php2rs-compatibility-tools/tests/regex/data/groups_and_classes.json
// (scripts/record.sh regex-groups-and-classes).
//
// `cases`: [pattern, subject, the byte ranges of the groups of
// preg_match(), [] without a match, or false for a pattern that does not
// compile]. The generator has a fixed seed.
//
// `classes`: for each POSIX class the ranges of code points that it matches
// under /u, without and with /i, and the same for some properties. PHP's PCRE
// can have an older Unicode version: `unassigned` has the ranges that it does
// not know.

const NAMES = ['alpha', 'lower', 'upper', 'alnum', 'ascii', 'blank', 'cntrl', 'digit', 'graph', 'print', 'punct', 'space', 'word', 'xdigit'];

const PROPERTIES = ['L', 'Lu', 'Ll', 'L&', '^Lu', 'M', 'Nd', 'Sc', 'Any', 'Xan', 'Xwd', 'Xsp', 'Xps', 'Greek', 'Latin', 'Han', 'Cyrillic', 'Arabic', 'Hebrew',
    'Hiragana', 'Katakana', 'Thai', 'Devanagari', 'sc:Greek', 'scx:Greek', 'latin', ' Old_Italic', 'White_Space', 'Uppercase'];

mt_srand(44);
function pick(array $list): string
{
    return $list[mt_rand(0, count($list) - 1)];
}

$looks = ['(?=a)', '(?!a)', '(?<=a)', '(?<!a)', '(?=(a)b)', '(?=(b))', '(?!(b))', '(?<=(b))', '(?=)', '(?=a(?=b)*)', '(?=a|b)', '(?:(?=a))', '((?=b))'];
$quantifiers = ['', '*', '+', '?', '*?', '+?', '??', '*+', '++', '?+', '{0}', '{1}', '{2}', '{0,2}', '{0,}', '{1,3}', '{2,}', '{,2}', '{0,2}?', '{1,}+', '{0}?', '**', '+*'];
$parts = ['a', 'b', '.', '(a|b)', '\1', 'c?', '$', '^', '[ab]+', '|', '\b'];
$set = fn () => '[' . (mt_rand(0, 3) ? '' : '^') . '[:' . (mt_rand(0, 3) ? '' : '^') . pick(NAMES) . ':]'
    . pick(['', '', 'a', 'é', '0-9', '-', '\s', '\p{Lu}', '^', '[:' . pick(NAMES) . ':]', 'k', 'ſ', '\P{L}', '\p{Greek}', '\pN', '\p{^Ll}']) . ']' . pick(['', '+', '*', '?']);
$subjects = ['', 'a', 'b', 'ab', 'ba', 'aab', 'bab', 'abab', 'cab', 'xaby'];
$texts = ['aé1 ', 'ÀÉ', "\t\n x", '$+-~', "\u{200E}\u{61C}k", 'ſK', "٣７Ａf", '日本 語', "ͅι", "«a»", "\u{180E}\u{85}", 'Zz_9', "\x7f\u{9f}"];

$cases = [];
for ($i = 0; $i < 3000; $i++) {
    if ($i % 2 === 0) {
        $pattern = '/' . pick($parts) . pick($looks) . pick($quantifiers) . pick($parts) . (mt_rand(0, 1) ? pick($looks) . pick($quantifiers) : '') . '/' . pick(['', '', 'U', 'i', 'u']);
        $subject = pick($subjects);
    } else {
        $pattern = '/' . (mt_rand(0, 1) ? $set() : pick(['', '\p{Lu}', '\P{Ll}', '\p{L&}+', '\p{ greek }'])) . $set() . '/' . pick(['u', 'u', 'ui']);
        $subject = pick($texts) . pick($texts);
    }
    $count = @preg_match($pattern, $subject, $groups, PREG_OFFSET_CAPTURE);
    $cases[] = [$pattern, $subject, $count === false ? false
        : array_map(static fn (array $g) => $g[1] < 0 ? null : [$g[1], $g[1] + strlen($g[0])], $groups)];
}

$classes = [];
$sets = [...array_map(static fn ($name) => "[[:$name:]]", NAMES), ...array_map(static fn ($name) => "\\p{{$name}}", PROPERTIES), 'unassigned'];
foreach ($sets as $set) {
    foreach (['u', 'ui'] as $modifiers) {
        $pattern = '/' . ($set === 'unassigned' ? '\p{Cn}' : $set) . "/$modifiers";
        $ranges = [];
        $start = null;
        for ($code = 0; $code <= 0x110000; $code++) {
            $in = $code < 0x110000 && ($code < 0xD800 || $code > 0xDFFF) && preg_match($pattern, mb_chr($code));
            if ($in && $start === null) {
                $start = $code;
            } elseif (!$in && $start !== null) {
                $ranges[] = $start === $code - 1 ? $start : [$start, $code - 1];
                $start = null;
            }
        }
        $classes[$set][$modifiers] = $ranges;
    }
    if ($classes[$set]['ui'] === $classes[$set]['u']) {
        $classes[$set]['ui'] = 'same';
    }
}

echo "{\"php\":\"", PHP_VERSION, "\",\"cases\":[\n";
echo implode(",\n", array_map(static fn ($c) => json_encode($c, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), $cases));
echo "\n],\"classes\":", json_encode($classes, JSON_THROW_ON_ERROR), "}\n";
