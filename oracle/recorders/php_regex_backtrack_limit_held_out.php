<?php
// Searches that match, under pcre.backtrack_limit 0 and 1, for
// crates/php2rs-compatibility-tools/tests/regex/data/backtrack_limit_held_out.json
// (scripts/record.sh regex-backtrack-limit-held-out). They check the rules
// php2rs_compatibility_tools::regex derived from php_regex_backtrack_limit.php's cases on
// patterns those rules were not derived from. Each case: where the pattern
// is from, pattern, subject, then preg_match()'s result (or its
// preg_last_error() as a negative number) with the JIT at limit 0, and
// without the JIT at limits 0 and 1.
//
// php_regex_backtrack_limit_upstream.json holds every single-quoted literal
// pattern that psr7, commonmark, Twig and Symfony pass to a preg_* function,
// each with the first subjects of a fixed list that it matches.

$pairs = json_decode(file_get_contents(__DIR__ . '/php_regex_backtrack_limit_upstream.json'), true, flags: JSON_THROW_ON_ERROR);

foreach ([
    // literals, classes, anchors
    ['/rel/', 'a rel b'], ['/^GET /', 'GET /'], ['/\.php$/', 'x.php'], ['/^$/', ''], ['/\A\z/', ''], ['/\b/', 'ab'],
    ['/\B/', 'ab'], ['/[a-f0-9]/', 'zz9'], ['/[^a-z]/', 'ab1'], ['/\s/', 'a b'], ['/\S\S/', 'ab'], ['/[[:alpha:]]/', '1a'],
    ['/^abc$/m', "x\nabc\ny"], ['/^/m', "a\nb"], ['/(a)(b)(c)/', 'abc'], ['/(?<n>a)b/', 'ab'], ['/\x41/', 'A'], ['/a\/b/', 'a/b'],
    // quantified literals, sequences with several quantifiers
    ['/ab*c/', 'ac'], ['/ab*c/', 'abbbc'], ['/ab+c+/', 'abcc'], ['/a?b?c?/', ''], ['/a?b?c?/', 'abc'], ['/x*y*z/', 'z'],
    ['/a*b/', 'xxb'], ['/a+b+c+d+/', 'abcd'], ['/fo+/', 'xfoo'], ['/colou?r/', 'color'], ['/https?:/', 'http:'],
    ['/a*a/', 'a'], ['/a*a/', 'aaa'], ['/.*a/', 'bab'], ['/.+b.+/', 'abc'], ['/.*?b/', 'aab'], ['/a+?/', 'aaa'], ['/a*?/', 'a'],
    ['/a??b/', 'ab'], ['/a*+b/', 'aab'], ['/a?+b/', 'ab'], ['/[ab]*+c/', 'abc'], ['/\d++x/', '12x'],
    // {n,m} next to, and without, other quantifiers
    ['/a{3}b/', 'aaab'], ['/a{1,3}b/', 'aab'], ['/a{0,2}/', 'b'], ['/\d{4}-\d{2}/', '2024-01'], ['/a{2,}?b/', 'aab'],
    ['/a{1}b+/', 'ab'], ['/a{2}b*/', 'aa'], ['/(ab){2}/', 'abab'], ['/(?:ab){2,}c?/', 'abab'], ['/x{0}y+/', 'y'],
    // lookarounds, back references, atomic and conditional shapes
    ['/(?=ab)a+/', 'ab'], ['/(?!x)a+/', 'a'], ['/(?<=x)a+/', 'xa'], ['/(?<!x)a+/', 'ya'], ['/a+(?=b)/', 'aab'], ['/a+(?!b)/', 'aab'],
    ['/a*(?<=a)/', 'aa'], ['/(?=a*)b/', 'b'], ['/(?=a|b)b/', 'b'], ['/(?!a+)b/', 'b'], ['/(a+)\1/', 'aaaa'], ['/(a)\1+/', 'aaa'],
    ['/(a*)b\1/', 'aabaa'], ['/(["\']).*?\1/', '"x"'], ['/(a)?b\1?/', 'b'], ['/(?>a|ab)c?/', 'ab'], ['/(?>a*)b/', 'aab'],
    // groups: a quantifier inside only, outside only, both
    ['/(a+)/', 'a'], ['/(a+)b/', 'ab'], ['/(a*)*/', 'aa'], ['/(?:a+)+/', 'aa'], ['/(a|b)+/', 'ab'], ['/(a|b)*c/', 'abc'],
    ['/(a|b)?c/', 'c'], ['/(a|b)c/', 'bc'], ['/(?:a(?:b|c))d/', 'acd'], ['/((a)(b))?/', ''], ['/()+/', ''], ['/(?:)*/', ''],
    ['/(?:a|)+/', 'b'], ['/(|a)b*/', 'a'], ['/(?:^a)?b/', 'b'], ['/(?:\b)*a/', 'a'],
    // top-level alternation
    ['/a+|b/', 'b'], ['/a|b|c/', 'c'], ['/^a|b$/', 'b'], ['/|a+/', 'a'], ['/a+|/', 'b'], ['/abc|abd/', 'abd'], ['/\d+|\w+/', 'ab'],
    // modifiers
    ['/a+/i', 'AA'], ['/É+/iu', 'éé'], ['/É/iu', 'é'], ['/\p{L}+/u', 'añb'], ['/\p{Lu}/u', 'aÑ'], ['/.+/u', '日本'], ['/a+/A', 'aa'],
    ['/a*/A', 'b'], ['/a|b/A', 'b'], ['/a+$/D', 'aa'], ['/a+$/', "aa\n"], ['/a+/U', 'aaa'], ['/a+?b/U', 'aab'], ['/a +/x', 'aa'],
    ['/a + b # c/x', 'aab'], ['/(a)+/n', 'aa'], ['/.+/s', "a\nb"], ['/^a+/m', "b\naa"], ['/(?i)a+/', 'AA'], ['/(?i:a)b*/', 'Ab'],
    ['/\Ga*/', 'aa'], ['/a+\Kb/', 'aab'], ['/\R+/', "\r\n\n"], ['/\h*\v?/', " \n"],
    // escapes that look like quantifiers or groups
    ['/a\+/', 'a+'], ['/\(a\)\?/', '(a)?'], ['/[+*?|(]/', '|'], ['/\Qa+\E/', 'a+'], ['/a\|b+/', 'a|b'], ['/[(]a+/', '(a'], ['/(?#x+)a/', 'a'],
] as [$pattern, $subject]) {
    $pairs[] = ['handwritten', $pattern, $subject];
}

// Every atom with every quantifier in every place, each with the first
// subject it matches
$quantifiers = ['*', '+', '?', '*?', '+?', '??', '*+', '++', '?+', '{2}', '{0,3}', '{1,3}', '{2,}', '{1,2}?', '{1,2}+'];
foreach (['a' => 'a', '[ab]' => 'b', '\d' => '7', '.' => 'q', '(a)' => 'a', '(?:ab)' => 'ab', '(?:a|b)' => 'b', '[^x]' => 'c', '\1' => ''] as $atom => $sample) {
    foreach ($quantifiers as $quantifier) {
        foreach (['%s', '^%s', '%s$', 'x%s', '%sx', '^%sx$', '(?=%s)', '(%s)x'] as $place) {
            $body = sprintf($place, $atom . $quantifier);
            $pattern = '/' . ('\1' === $atom ? '(z)' . ltrim($body, '^') : $body) . '/';
            foreach ([2, 1, 0] as $count) {
                $text = str_repeat($sample, $count);
                $subject = ('\1' === $atom ? 'z' . str_repeat('z', $count) : '') . (str_contains($place, 'x') ? ('x%s' === $place ? "x$text" : "{$text}x") : $text);
                if (1 === @preg_match($pattern, $subject)) {
                    $pairs[] = ['systematic', $pattern, $subject];
                    break;
                }
            }
        }
    }
}

// Patterns the rules were derived from are not held out
$derivedFrom = ['/(a)+/', '/.*/', '/\\d*x/', '/\\d+/', '/a*/', '/a++/', '/a+/', '/a?/', '/a{2,}/', '/a{2}/'];
$pairs = array_values(array_filter($pairs, static fn (array $pair): bool => !in_array($pair[1], $derivedFrom, true)));

if (isset($argv[1])) {
    $results = [];
    foreach ($pairs as [, $pattern, $subject]) {
        $row = [];
        foreach (explode(',', $argv[2]) as $limit) {
            ini_set('pcre.backtrack_limit', $limit);
            $result = @preg_match($pattern, $subject);
            $row[] = false === $result ? -preg_last_error() : $result;
        }
        $results[] = $row;
    }
    echo json_encode($results, JSON_THROW_ON_ERROR);
    exit;
}

// PHP caches a compiled pattern with its pcre.jit: one process for each
$run = static fn (string $jit, string $limits): array => json_decode(shell_exec(implode(' ', array_map(escapeshellarg(...), [PHP_BINARY, '-d', "pcre.jit=$jit", __FILE__, $jit, $limits]))), true, flags: JSON_THROW_ON_ERROR);
$with = $run('1', '0,1000000');
$without = $run('0', '0,1');
$lines = [];
foreach ($pairs as $i => $pair) {
    if (1 !== $with[$i][1]) {
        fwrite(STDERR, 'no match: ' . json_encode($pair) . "\n");
        continue;
    }
    $lines[] = '    ' . json_encode([...$pair, $with[$i][0], ...$without[$i]], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
}
echo '{"php": "', PHP_VERSION, "\", \"cases\": [\n", implode(",\n", $lines), "\n]}\n";
