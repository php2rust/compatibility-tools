<?php

// Records idn_to_ascii() and idn_to_utf8() of PHP's intl, for tests/idn.rs
// in php2rs_compatibility_tools::intl: random domains put together from the characters that
// the rules of UTS 46 treat apart, with random options, and what becomes
// of every code point on its own.

ini_set('display_errors', '0');

/** Labels that meet a rule as a whole. */
const LABELS = [
    '', 'a', 'example', 'xn--', 'xn--a', 'xn--a-', 'xn--abc', 'XN--FA-HIA', 'xn--fa-hia', 'xn--zca', 'xn--mxa0b',
    'xn--3xa', 'xn--mgba3gch31f060k', 'xn--11b2ezcw70k', 'xn--ab-m1t', 'xn--1ug', 'xn--99999999', "xn--\u{fc}",
    'xn--tiq49xqyjfh', 'xn--0ca', 'xn--a-ecp', 'xn--u-ccb', 'xn--nxasmq6b', 'xn--1ch', 'xn--a_-yka', 'xn--4db',
    'xn--a-zhc', 'xn--0-eha', 'xn---', 'xn----', 'xn--xn--a--gua', 'xn--ls8h', 'xn--fiqs8s', "\u{91c}\u{94d}\u{200d}",
    'ab--c', "ab--\u{fc}", '-a', 'a-', '-', '--', "\u{1100}\u{1161}", "\u{5d0}1", "1\u{5d0}", "\u{628}\u{200c}\u{628}",
    "\u{628}\u{64e}\u{200c}\u{64e}\u{628}", "\u{200c}\u{628}", "\u{94d}\u{200c}", "a\u{94d}\u{200c}", "l\u{b7}l",
    "\u{375}\u{3b1}", "\u{5d0}\u{5f3}", "\u{5f4}\u{5d0}", "\u{30fb}\u{30a2}", "\u{30fb}a", "\u{661}\u{6f1}", "\u{661}2",
    "l\u{b7}", "\u{b7}l", "L\u{b7}L", "l\u{b7}\u{b7}l", "\u{375}", "\u{375}a", "\u{375}\u{1f00}", "\u{5d0}\u{5f4}", "a\u{5f3}", "\u{30fb}\u{4e2d}",
    "\u{30fb}\u{30fb}", "\u{3042}\u{30fb}", "\u{30fb}\u{30fc}", "\u{6f1}\u{661}", "\u{627}\u{661}\u{6f1}", "\u{b7}\u{661}\u{6f1}", 'xn--ll-0ea', 'xn--uba',
];

/** Characters by what the rules make of them. */
const CHARACTERS = [
    'a', 'b', 'Z', '0', '9', '-', '-', '_', ' ', '/', '=', '<', "\x7f", "\x01", '%', ':',
    "\u{df}", "\u{1e9e}", "\u{3c2}", "\u{3c3}", "\u{3a3}", "\u{200c}", "\u{200d}", "\u{ad}", "\u{200b}", "\u{fe0f}", "\u{34f}", "\u{2060}",
    "\u{fc}", "\u{dc}", "\u{e9}", "e\u{301}", "\u{300}", "\u{338}", "\u{323}\u{307}", "\u{130}", "\u{131}", "\u{2260}", "\u{226e}",
    "\u{5d0}", "\u{5d1}", "\u{5b0}", "\u{628}", "\u{627}", "\u{62f}", "\u{64e}", "\u{661}", "\u{6f1}", "\u{6f5}", "\u{7ca}", "\u{7c1}", "\u{10800}", "\u{1e900}",
    "\u{915}", "\u{94d}", "\u{93e}", "\u{9cd}", "\u{a4d}", "\u{840}", "\u{a872}", "\u{1820}",
    "\u{b7}", "\u{375}", "\u{5f3}", "\u{5f4}", "\u{30fb}", "\u{3042}", "\u{4e2d}", "\u{1100}", "\u{ac00}", "\u{11a8}",
    "\u{ff0f}", "\u{ff0e}", "\u{3002}", "\u{ff61}", "\u{2024}", "\u{2488}", "\u{ff21}", "\u{2100}", "\u{2fa1d}", "\u{2f868}", "\u{fdfa}", "\u{33c2}", "\u{3316}",
    "\u{1f600}", "\u{2665}", "\u{20ac}", "\u{2212}", "\u{2b}", "\u{fffd}", "\u{378}", "\u{e000}", "\u{202e}", "\u{2028}", "\u{e0001}", "\u{10ffff}", "\u{19da}",
    "\xff", "\xc3", "\xed\xa0\x80", "\xf0\x9f",
];

function pick(array $from): mixed
{
    return $from[mt_rand(0, count($from) - 1)];
}

function label(): string
{
    $kind = mt_rand(0, 9);
    if ($kind <= 1) {
        return pick(LABELS);
    }
    if (2 === $kind) {
        return str_repeat(pick(['a', "\u{fc}", "\u{df}", "\u{5d0}", "\u{3316}", "\u{1f600}", '1']), pick([9, 30, 57, 58, 59, 62, 63, 64, 70]));
    }
    $label = '';
    // Most characters of a label are of few kinds, so that some are valid.
    $some = [pick(CHARACTERS), pick(CHARACTERS), pick(CHARACTERS), 'a'];
    for ($i = pick([1, 1, 2, 2, 3, 4, 6]); $i > 0; --$i) {
        $label .= pick($some);
    }
    if (3 === $kind) {
        // The same characters, encoded: these must be valid as they are.
        $points = array_values(array_filter(mb_str_split(mb_scrub($label)), static fn ($c) => "\u{fffd}" !== $c));
        $encoded = punycode(array_map(mb_ord(...), $points));
        $label = pick(['xn--', 'xn--', 'Xn--']).$encoded;
    }

    return $label;
}

/** RFC 3492, so that a label can have code points ICU would not encode. */
function punycode(array $points): string
{
    $basic = array_filter($points, static fn ($c) => $c < 128);
    $out = implode('', array_map(chr(...), $basic));
    $done = $handled = count($basic);
    $out .= $handled > 0 ? '-' : '';
    [$n, $delta, $bias] = [128, 0, 72];
    while ($done < count($points)) {
        $m = min(array_filter($points, static fn ($c) => $c >= $n));
        $delta += ($m - $n) * ($done + 1);
        $n = $m;
        foreach ($points as $c) {
            if ($c < $n) {
                ++$delta;
            } elseif ($c === $n) {
                for ($q = $delta, $k = 36; ; $k += 36) {
                    $t = max(1, min(26, $k - $bias));
                    if ($q < $t) {
                        break;
                    }
                    $out .= 'abcdefghijklmnopqrstuvwxyz0123456789'[$t + ($q - $t) % (36 - $t)];
                    $q = intdiv($q - $t, 36 - $t);
                }
                $out .= 'abcdefghijklmnopqrstuvwxyz0123456789'[$q];
                $delta = intdiv($delta, $done === $handled ? 700 : 2);
                $delta += intdiv($delta, $done + 1);
                for ($k = 0; $delta > 455; $k += 36) {
                    $delta = intdiv($delta, 35);
                }
                $bias = $k + intdiv(36 * $delta, $delta + 38);
                $delta = 0;
                ++$done;
            }
        }
        ++$delta;
        ++$n;
    }

    return $out;
}

/** Domains recorded with each function and the options that matter most. */
const DOMAINS = [
    // What Guzzle's and guzzlehttp/psr7's tests convert.
    "\u{44f}\u{43d}\u{434}\u{435}\u{43a}\u{441}.\u{440}\u{444}", "fa\u{df}.de", "\u{3b2}\u{3cc}\u{3bb}\u{3bf}\u{3c2}.com",
    "-\u{44f}\u{43d}\u{434}\u{435}\u{43a}\u{441}.\u{440}\u{444}", "\u{44f}\u{43d}\u{434}\u{435}\u{43a}\u{441}-.\u{440}\u{444}", 'ab--cd.com',
    "evil.example\u{ff0f}.good.example", "127.0.0.\u{ff11}\u{3002}", '127.0.0.1..', 'a..b', '.a', 'a_b.com', 'a b.com', 'xn--0.test',
    'xn--fa-hia.de', "\u{ad}", '0', "\u{301}x.com", 'a%b', "good.example\u{ff1a}8080", "\xff.com", "a\0b",
    // An empty label at the end, and one that maps to nothing.
    '.', '..', 'a.', 'a..', "a\u{3002}", "\u{fc}.", "a.\u{2060}", "\u{fc}.\u{2060}", "a.b.\u{ad}", "a_.\u{ad}", "ab--.\u{ad}", "abcd--.\u{ad}",
    "xn--fa-hia.b.\u{ad}", "xn--a.\u{ad}", "a.\u{200d}", "\u{2060}.", "a.\u{2060}.", "a\u{ad}.",
];

/** Labels repeated around the lengths that have a limit. */
const REPEATED = [
    ['a', [62, 63, 64, 253, 254, 255, 1007, 1008]], ['a.', [126, 127, 128, 503, 504]], ["\u{fc}", [50, 57, 58, 59, 248, 249, 503, 504]],
    ["\u{4e2d}.", [31, 32, 251, 252]], ["\u{3316}", [39, 40, 55, 56]], ["\u{1f600}", [247, 248, 251, 252]], ["\u{ad}", [3000]],
];

/** The function, the domain (in hex unless it is UTF-8), the options, the
 * result and $idna_info: `[result, isTransitionalDifferent, errors]`. */
function record(string $function, string $domain, int $options): array
{
    $info = null;
    $result = $function($domain, $options, INTL_IDNA_VARIANT_UTS46, $info);
    if ([] !== $info) {
        if (['result', 'isTransitionalDifferent', 'errors'] !== array_keys($info)) {
            throw new LogicException('another $idna_info');
        }
        $info = array_values($info);
    }
    $domain = mb_check_encoding($domain, 'UTF-8') ? $domain : ['hex' => bin2hex($domain)];

    return [$function, $domain, $options, $result, $info];
}

function draw(): array
{
    do {
        $labels = [];
        for ($i = pick([1, 1, 1, 2, 2, 3, 4, 5]); $i > 0; --$i) {
            $labels[] = label();
        }
        $domain = implode(pick(['.', '.', '.', '.', "\u{3002}"]), $labels);
        if (0 === mt_rand(0, 19)) {
            // Around the limits of 253 and 254 bytes.
            $domain .= str_repeat('.'.str_repeat('a', 49), 5);
            $domain = substr($domain, -mt_rand(248, 258));
        }
    } while ('' === $domain);
    // Every option, each on or off; 64 is ICU's UIDNA_CHECK_CONTEXTO, which
    // has no constant in PHP.
    $options = pick([0, 16, 32, 48, 60, 62, 126, mt_rand(0, 127), mt_rand(0, 127), mt_rand(0, 127)]);

    return record(pick(['idn_to_ascii', 'idn_to_utf8']), $domain, $options);
}

/** What becomes of each code point: ranges of valid ones, of ignored ones,
 * and the mapped ones; the others are disallowed. */
function code_points(): array
{
    $ranges = ['valid' => [], 'ignored' => []];
    $mapped = [];
    for ($c = 0; $c <= 0x10FFFF; ++$c) {
        if (0xD800 === $c) {
            $c = 0xE000;
        }
        $char = mb_chr($c);
        // Between letters that compose with no mark.
        idn_to_utf8("\u{4e2d}{$char}\u{4e2d}", IDNA_NONTRANSITIONAL_TO_UNICODE, INTL_IDNA_VARIANT_UTS46, $info);
        if (0 !== ($info['errors'] & ~IDNA_ERROR_HYPHEN_3_4)) {
            continue;
        }
        $result = substr($info['result'], 3, -3);
        $kind = match ($result) {
            $char => 'valid',
            '' => 'ignored',
            default => null,
        };
        if (null === $kind) {
            $mapped[] = [$c, $result];
            continue;
        }
        $last = array_key_last($ranges[$kind]);
        if (null !== $last && $ranges[$kind][$last][1] === $c - 1) {
            $ranges[$kind][$last][1] = $c;
        } else {
            $ranges[$kind][] = [$c, $c];
        }
    }

    return $ranges + ['mapped' => $mapped];
}

/** What a call throws. */
function thrown(string $function, mixed ...$arguments): string
{
    try {
        $function(...$arguments);
    } catch (Throwable $e) {
        return $e::class.': '.$e->getMessage();
    }
    throw new LogicException('nothing thrown');
}

$seeds = isset($argv[2]) ? range((int) $argv[1], $argv[1] + $argv[2] - 1) : range(1, 6000);
$cases = [];
if (!isset($argv[2])) {
    $fixed = DOMAINS;
    foreach (REPEATED as [$label, $counts]) {
        foreach ($counts as $count) {
            $fixed[] = str_repeat($label, $count);
        }
    }
    foreach ($fixed as $domain) {
        foreach ([0, 2, 48, 62, 126] as $options) {
            $cases[] = record('idn_to_ascii', $domain, $options);
            $cases[] = record('idn_to_utf8', $domain, $options);
        }
    }
}
foreach ($seeds as $seed) {
    mt_srand($seed);
    $cases[] = draw();
}
$recorded = ['icu' => INTL_ICU_VERSION, 'cases' => $cases];
if (!isset($argv[2])) {
    foreach (['idn_to_ascii', 'idn_to_utf8'] as $function) {
        $recorded['thrown'][$function] = [
            'empty' => thrown($function, ''),
            'variant' => thrown($function, 'a', 0, 0),
        ];
    }
    $recorded['code_points'] = code_points();
}
echo json_encode($recorded, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
