<?php
// The syntax of PCRE2 that is translated since issue 101 (`\X`, `\N{U+…}`,
// `\g{name}`, `(?^)`, conditions on a group), the syntax that only PCRE2
// itself runs (recursion, verbs, `\C`, branch reset, callouts, `/J`, `/r`),
// and the messages for patterns with an error, for
// crates/php2rs-compatibility-tools/tests/regex/data/more_syntax.json
// (scripts/record.sh regex-more-syntax). Each case: pattern (hexadecimal), subject,
// then the message of the warning (a text), or the offsets of the groups of
// all matches and preg_last_error(), and the same for the matches from offset 1.
//
//   php_regex_more_syntax.php [SEED [COUNT]]    random patterns only

error_reporting(E_ALL);
$translated = [
    '/\X/u', '/\X{2}/u', '/a\X/u', '/^\X$/u', '/\X/', '/\X\X/', '/(\X)\1/u', '/\X+?b/u', '/(?i)\X/u', '/\Xe/u', '/\X\K./u',
    '/\N{U+e9}/u', '/\N{U+1F1E6}+/u', '/\N{U+61}b/ui', '/\N{2}/', '/\N{2,}/u', '/\N{1}b/',
    '/(?<n>a|b)\g{n}/', '/(?<n>a|b)x?\g{n}/i', '/(?P<first>.)(?P<second>.)\g{second}\g{first}/',
    '/(?i)a(?^)b/', '/(?ims)a.(?^:b.)c/', '/(?i:a(?^s:b.))a/', '/a(?^i)b/m', '/(?^x) a b /i',
    '/(.?)*/', '/(b*)+/u', '/c*?((.*)?)+/', '/(b*){2}/', '/(b*)*?$/', '/(?:(b*)|c)+/', '/(?<n>\b|a)*/', '/(?>(a*))+/', '/((?i)(b*))*+/', '/(\w)+/', '/((c.?)*)?a?+/', '/(?<=(a?))+b/',
    '/(a)?(?(1)b|c)/', '/(a)?b(?(1)c)/', '/^(\()?[^()]+(?(1)\))$/', '/(a)?(b)?(?(2)c|(?(1)d|e))/', '/(?<n>a)?(?(<n>)b|c)/', "/(?'n'a)?(?('n')b|c)/", '/(?<n>a)?(?(n)b|c)/', '/(a)?(?(-1)b|c)/', '/(?:(?(+1)b|a)(c)?)+/', '/(a)?(?(1)b)+/', '/(a)?(?(1)|c)/', '/(?:(a)|b)*(?(1)c|d)/', '/(a)?+(?(1)(b)|(c))\w/', '/(a)?(?(1)(?i)B|C)c/', '/(?:(a)?(?(1)b|c)){2}/',
];
$native = [
    '/\((?:[^()]++|(?R))*\)/', '/\((?:[^()]|(?R))*\)/', '/^(\((?:[^()]|(?1))*\))$/', '/(?<p>\[(?:\w|(?&p))*\])/', '/(?P<p>\[(?:\w|(?P>p))*\])/', '/(a|b(?1)c)/', '/^((.)(?1)\2|.?)$/', '/(?:(a)|b)(?1)/', '/(?+1)(a|b)/', '/(a|b)(?-1)/', '/(a|b)\g<1>/', "/(?<x>a|b)\g'x'/", '/\g<-1>(a)/', '/(?(DEFINE)(?<d>\d+))(?&d)-(?&d)/', '/(?(?=a)ab|cd)/', '/(?(?!a)\w|ab)/', '/(?(?<=a)b|c)/', '/(?(R)a|b)(?R)?/', '/(?:a(?R)?b)/A', '/a(?R)?b|c/A', '/(?R)?a|b/', '/^(?:a(?1)?|(b))/',
    '/a(*SKIP)(*FAIL)|\w/', '/a+(*COMMIT)b/', '/a(*PRUNE)b|./', '/a(*THEN)b|a/', '/a(*ACCEPT)b/', '/(a(*ACCEPT))b/', '/(*FAIL)|a/', '/(*F)|b/', '/a(*MARK:x)b/', '/a(*:x)b(*SKIP:x)c|b/', '/"[^"]*"(*SKIP)(*F)|\w+/', '/(?:a(*THEN)b|(a))c?/', '/(*NO_START_OPT)a/', '/(*UTF)é/', '/(*UCP)\w/', '/(*NOTEMPTY)a*/', '/(*CRLF)^a$/m', '/(*ANY)a$/m', '/(*BSR_ANYCRLF)\R/', '/(*NUL)a$/m', '/(*atomic:a+)ab|b/', '/(*pla:a)\w/', '/(*positive_lookbehind:a)\w/', '/(*napla:(a|ab))\1c/', '/(*sr:\w+)b/u',
    '/\C/', '/\C{2}/', '/a\C/', '/\C/u', '/(?|(a)|(b))\1/', '/(?|(a)(b)|(c))(d)?/', '/(?|(?<n>a)|(?<n>b))\k<n>/', '/(?C)a/', '/a(?C1)b/', '/a(?C"text")b/',
    '/(?<n>a)|(?<n>b)\k<n>/J', '/(?:(?<n>a)|(?<n>b))\k<n>/J', '/(?J)(?<n>a)|(?<n>b)/', '/(?:(?<n>a)|(?<n>b))(?(<n>)c)/J', '/k/iur', '/\p{Lu}(?R)?/iu', '/(?1)?(\P{Ll})/i', '/(?i)\p{L u}(?R)?b/', '/[[:upper:]]\C?/i', '/(?1)?([[:alpha:]])/iu', '/\x{17F}|K/iur', '/(?i)s/ur', '/(?r)k/iu',
    '/\p{L}/', '/\p{Lu}+/i', '/[\p{N}a]/', '/\w(?R)?$/D', '/^(a|(?1)b)$/D', '/(?1)(a)#$/xD', '/(?1)(a) # $/x', '/(?1)(a) # x/xA', '/(?1)(a)\Q)/A', '/(?1)(a)/U', '/(?1)(a+)b?/U', '/(?1)(a)(?<n>b)?/n', '/(?1) (a)/x', "/\xe9(?R)?/", "/(\xc3)(?1)?/", '/(?1)?(\xE9)/', '/a*(*SKIP)/', '/(?R)?/', '/(?:(?1)|)(a?)/', '/(a?)(?1)/A', '/(?|a|)/', '/(*MARK:m)x*/u',
];
$errors = [
    '/(/', '/a(b/', '/)/', '/a)b/', '/[/', '/[a/', '/a**/', '/*a/', '/+/', '/?/', '/a{2,1}/', '/a{65536}/', '/[b-a]/', '/[\d-z]/', '/[a-\d]/', '/\\/', '/(?<n/', '/(?<n>a)(?<n>b)/', '/(?<1n>a)/', '/(?<>a)/', '/(?z)/', '/(?/', '/(?i/', '/(?P/', '/(?Px)/', '/\k/', '/\k<n>/', '/\k{n/', '/(a)\2/', '/\g/', '/\g{/', '/\g{0}/', '/\g{-1}/', '/\g{-2}(a)/', '/\x{110000}/u', '/\x{100}/', '/\x{zz}/', '/\x{d800}/u', '/\o{9}/', '/\o/', '/\c/', '/\cé/', '/\i/', '/\y/', '/\p{Foo}/u', '/\pX/u', '/\p/u', '/\p{L/u', '/[[:foo:]]/', '/[[.a.]]/', '/(?#a/', '/(?(1)a|b|c)(d)/', '/(a)(?(1)a|b|c)/', '/(?(2)a)(b)/', '/(?(<x>)a)/', '/(?(x)a)/', '/(?(1a)b/', '/(?(/', '/(?R/', '/(?1)/', '/(?&n)/', '/(?C256)/', '/(?C1/', '/(*FOO)/', '/(*FOO)a/', '/a(*SKIP/', '/(?<=a+)b/', '/(?<=a*?)b/', '/(?^-i)a/', '/(?i-^)a/', '/\N{U+61}/', '/\N{U+}/u', '/\N{U+110000}/u', '/\N{LATIN}/u', '/\L/', '/\u0041/', '/(?i-/', '/[a\\/', '/\Qa\E*b(/', '/é(/', '/é(/u', "/\xe9(/", '/x(?=/', '/(?>a/', '/(?|a/', '/(*sr:a)/', '/(?<n>a)(?J)(?<n>/', '/a(?:b/x', '/a # (/x', '/ab', 'a', '', '/a/k', '(a', '[a', "/a/i\0", "/a\0b(/", '/\xe9(/u', "/\xe9/u", '\\a\\', '/[a\d-z]/u', '/[[:digit:]-z]/', '/[\w-\d]/', '/[a-[:digit:]]/', '/[a-\w]/', '/[\p{L}-z]/u', '/[a-\pL]/u', '/[[:^foo:]]/', '/[a[:foo:]b]/', '/[[:foo:][:digit:]]/', '/[[=a=]]/', '/[x[.ab.]]/', '/[a-[.b.]]/', '/[a-[:foo:]]/', '/[[:foo:]-b]/',
    '/(?<=\X)a/', '/(?<=\R)a/', '/(?<=a{2,})b/', '/(?<=(a|b+))c/', '/(?<=a(?=b+))/', '/(?<!a*)b/', '/(?<=(?>a+))b/', '/(?<=\N{2,3})a/', '/(?<=a|bc+)d/', '/(?<=.*)/u', '/(a)(?<=\1+)/', '/(?<=(?=a)+)b/', '/(?<=a(?<=b+))/', '/(?<=x(?=a)b+)/',
    "/\x80/u", "/a\x80/u", "/\xc3a/u", "/\xe2\x82/u", "/\xe2/u", "/\xe2a\x82/u", "/\xe2\x82a/u", "/\xf0\x9f/u", "/\xf0/u", "/\xf0a/u", "/\xf0\x9fa/u", "/\xf0\x9f\x98a/u", "/\xc0\x80/u", "/\xc1\xbf/u", "/\xe0\x80\x80/u", "/\xe0\x80/u", "/\xf0\x80\x80\x80/u", "/\xed\xa0\x80/u", "/\xf4\x90\x80\x80/u", "/\xf5\x80\x80\x80/u", "/\xf7\xbf\xbf\xbf/u", "/\xf8\x88\x80\x80\x80/u", "/\xf8/u", "/\xf8a/u", "/\xf8\x80\x80\x80\x80/u", "/\xf8\x88\x80a\x80/u", "/\xfc/u", "/\xfc\x84\x80\x80\x80\x80/u", "/\xfc\x80\x80\x80\x80\x80/u", "/\xfc\x84\x80\x80\x80a/u", "/\xfe/u", "/é\xffa/u",
    ' /a(/', '~a(~i', '{a{2,1}}',
];
$subjects = ['', 'a', 'aab', 'abcabc', 'bbca', '(a(b)c)()', '[a[b]]c[', '12-345 "ab" cd', "a\r\nb\na", 'racecar', "éàe\u{301}b", "\u{1F1E6}\u{1F1E7}\u{1F1E8}x\u{1F468}\u{200D}\u{1F469}\u{FE0F}a", "\u{1100}\u{1161}\u{11A8}\u{AC00}\u{0915}\u{094D}\u{0937}", "sSkK\u{17F}\u{212A}"];

// Random patterns from pieces of syntax.
function random_pattern(int $depth, int &$groups): string
{
    $pattern = '';
    for ($i = mt_rand(1, 3); $i > 0; --$i) {
        $kind = mt_rand(0, $depth > 0 ? 24 : 9);
        $atom = match (true) {
            $kind <= 3 => 'abc('[mt_rand(0, 2)],
            4 === $kind => '.',
            5 === $kind => '[ab]',
            6 === $kind => ['\X', '\N{U+61}', '[^a]', '\C'][mt_rand(0, 3)],
            7 === $kind => $groups ? '\\' . mt_rand(1, $groups) : 'c',
            8 === $kind => ['(*SKIP)', '(*PRUNE)', '(*THEN)', '(*F)', '(*COMMIT)', '(*ACCEPT)'][mt_rand(0, 5)],
            9 === $kind => ['(?1)', '(?R)', '(?2)', '\b', '^', '$'][mt_rand(0, 5)],
            $kind <= 13 => (static function () use ($depth, &$groups) { ++$groups; return '(' . random_pattern($depth - 1, $groups) . ')'; })(),
            $kind <= 15 => '(?:' . random_pattern($depth - 1, $groups) . '|' . random_pattern($depth - 1, $groups) . ')',
            16 === $kind => '(?>' . random_pattern($depth - 1, $groups) . ')',
            17 === $kind => ['(?=', '(?!'][mt_rand(0, 1)] . random_pattern($depth - 1, $groups) . ')',
            $kind <= 21 => '(?(' . mt_rand(1, max(1, $groups)) . ')' . random_pattern($depth - 1, $groups) . (mt_rand(0, 3) ? '|' . random_pattern($depth - 1, $groups) : '') . ')',
            22 === $kind => '(?|' . random_pattern(0, $groups) . '|(b)|(c))',
            23 === $kind => '(?^i:' . random_pattern($depth - 1, $groups) . ')',
            default => '(?i)',
        };
        $quantifier = ['', '', '', '?', '*', '+', '*?', '?+', '{2}', '??'][mt_rand(0, 9)];
        $pattern .= $atom . (preg_match('/^(?:\^|\$|\\\\b|\(\*|\(\?i\)|\(\?[=!])/', $atom) ? '' : $quantifier);
    }

    return $pattern;
}

function run(string $pattern, string $subject, int $offset): mixed
{
    error_clear_last();
    $result = @preg_match_all($pattern, $subject, $m, PREG_SET_ORDER | PREG_OFFSET_CAPTURE | PREG_UNMATCHED_AS_NULL, $offset);
    if (null !== $error = error_get_last()) {
        return str_replace('preg_match_all(): ', '', $error['message']);
    }
    $sets = [];
    foreach (false === $result ? [] : $m as $set) {
        $offsets = [];
        foreach ($set as $key => [$text, $at]) {
            if (is_int($key)) {
                array_push($offsets, $at, null === $text ? -1 : $at + strlen($text));
            }
        }
        $sets[] = $offsets;
    }

    return [$sets, preg_last_error()];
}

$cases = [];
if ($argc > 1) {
    mt_srand((int) $argv[1]);
    for ($i = 0; $i < (int) ($argv[2] ?? 2000); ++$i) {
        $groups = 0;
        $pattern = '/' . random_pattern(3, $groups) . '/' . ['', '', 'u', 'i', 'A', 's', 'U', 'uA'][mt_rand(0, 7)];
        $subject = '';
        for ($j = mt_rand(0, 9); $j > 0; --$j) {
            $subject .= ['a', 'b', 'c', 'a', 'b', "\n", 'é'][mt_rand(0, 6)];
        }
        $cases[] = [$pattern, $subject];
    }
} else {
    foreach ([...$translated, ...$native] as $pattern) {
        foreach ($subjects as $subject) {
            $cases[] = [$pattern, $subject];
        }
    }
    foreach ($errors as $pattern) {
        $cases[] = [$pattern, 'a'];
    }
}
$out = [];
foreach ($cases as [$pattern, $subject]) {
    $from = 1 < strlen($subject) && ("\x80" & $subject[1]) !== "\x80" ? run($pattern, $subject, 1) : null;
    $out[] = json_encode([bin2hex($pattern), $subject, run($pattern, $subject, 0), $from], JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR);
}
echo '{"php": "', PHP_VERSION, '", "pcre": "', PCRE_VERSION, "\", \"cases\": [\n", implode(",\n", $out), "\n]}\n";
