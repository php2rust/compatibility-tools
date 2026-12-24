<?php
// NumberFormatter::parse() on ICU 78.3 (crates/php2rs-compatibility-tools/
// tests/intl_format/data/parse.json, scripts/record.sh intl-format-parse, the
// php-icu78 service).
//
// - numbers: per locale, per setting (grouping on or off, the fraction
//   digits, lenient parsing) with TYPE_DOUBLE, and with grouping per type
//   (TYPE_INT64, TYPE_INT32, TYPE_DEFAULT), what parse($text, $type, $position) returns for a corpus
//   of texts: the fixed texts below, and per locale the numbers the
//   locale writes, with their separators swapped, spaces and signs
//   changed and text added;
// - sets: per locale, strict and lenient, the code points (outside Nd)
//   that parse() takes as a grouping separator ("1?234"), a decimal
//   separator ("1?5"), a minus sign ("?1"), a sign or an ignorable ("?1"
//   is 1) and a repeatable sign or ignorable ("??1" is 1);
// - starts: parse() from a position other than 0;
// - errors: getErrorCode() and getErrorMessage() after a failed parse,
//   and the types parse() refuses.
//
// Each answer is [result, position, error code, error message]; a float
// result is ["f", its repr], false is false; a throw is ["throw", class,
// message].

ini_set('display_errors', 'stderr');
ini_set('serialize_precision', '-1');
Locale::setDefault('en_US');

function result($r)
{
    return is_float($r) ? ['f', is_nan($r) ? 'NAN' : (is_infinite($r) ? ($r > 0 ? 'INF' : '-INF') : var_export($r, true))] : $r;
}

$locales = ['en', 'en_US', 'en_IN', 'de', 'de_AT', 'de_DE', 'de_CH', 'fr', 'fr_CH', 'fr_CA', 'ru', 'bg', 'pl', 'cs', 'es', 'it', 'it_CH', 'nl', 'pt_BR', 'pt_PT', 'sv', 'nb', 'fi', 'hu', 'uk', 'tr', 'he', 'ar', 'ar_EG', 'fa', 'hi', 'bn', 'mr', 'ja', 'zh', 'ko', 'el', 'da', 'et', 'lt', 'sk', 'sl', 'hr', 'ro', 'ca', 'id', 'th', 'vi', 'ps', 'my'];

$fixed = [
    '', ' ', '0', '1', '-1', '+1', '01', '007', '1.5', '1,5', '-1.5', '-1,5', '.5', ',5', '-.5', '5.', '5,',
    '1234', '1234.5', '1234,5', '1,234', '1.234', '1,234.5', '1.234,5', '1 234,5', '1 234.5', "1\u{a0}234,5", "1\u{a0}234.5",
    "1\u{202f}234,5", "1'234.5", "1’234.5", '1,234,5', '1.234.5', '1,2,3', '1.2.3', '12,34', '12.34', '1,2345', '1.2345', '1,23', '1.23',
    '12,345,678', '12.345.678', '1,23,45,678', '1,234,567.891', '1.234.567,891',
    '1234,547', '12345,912', '12345.912', '1,0625', '1.0625', '0,0001', '0.0001',
    'foo', 'foo123', '123foo', '1 foo', '12a', 'a12', '1-2', '1+2', '--1', '-+1', '- 1', ' 1', '1 ', ' 1 ', "\t1", "1\n",
    '∞', '-∞', '∞,123', '+∞', 'NaN', 'nan', 'INF', '1E3', '1e3', '1E-3', '1e-3', '1E+3', '1.5E3', '1,5E3', '1E', 'E3', '1x', '0x10',
    '−1', '‐1', '–1', '‑1', '﹣1', '－1', '1-', '(1)', '1%', '%1', '50 %', "50\u{a0}%", '$1', '1$', '€1', '1 €', '1‰',
    '١٢٣', '١٢٣٫٥', '١٬٢٣٤', '۱۲۳', '१२३', '１２３', '１２３．５', '๑๒๓',
    '2147483647', '2147483648', '-2147483648', '-2147483649', '4294967296', '9223372036854775807', '9223372036854775808',
    '-9223372036854775808', '-9223372036854775809', '18446744073709551616', '1E19', '99999999999999999999', '1.7976931348623157E308', '1E309', '-1E309', '4.9E-324', '1E-400',
    '0.1', '0.30000000000000004', '123456789012345678', '1234567890123456789012', '0.000000000000000000001',
    '1.000', '1,000', '1.000,00', '1,000.00', '1 000', '1  000', '10 00', '1 0', '1,0,0', '100,00,000', '1,00,000', '12,3456', '123,4567',
    '1.5.', '1,5,', '1..5', '1,,5', '1.,5', '1,.5', ',', '.', '-', '+', '-,5', '-.', '+.5', "1\u{200e}", "\u{200f}1", "\u{61c}-1",
];

$settings = [
    'grouping' => [[NumberFormatter::GROUPING_USED, 1]],
    'no_grouping' => [[NumberFormatter::GROUPING_USED, 0]],
    'fraction_2' => [[NumberFormatter::GROUPING_USED, 1], [NumberFormatter::FRACTION_DIGITS, 2]],
    'no_grouping_fraction_0' => [[NumberFormatter::GROUPING_USED, 0], [NumberFormatter::FRACTION_DIGITS, 0]],
    'lenient' => [[NumberFormatter::LENIENT_PARSE, 1]],
    'parse_int_only' => [[NumberFormatter::PARSE_INT_ONLY, 1]],
];
$types = ['double' => NumberFormatter::TYPE_DOUBLE, 'int64' => NumberFormatter::TYPE_INT64, 'int32' => NumberFormatter::TYPE_INT32, 'default' => NumberFormatter::TYPE_DEFAULT];

$out = ['icu' => INTL_ICU_VERSION, 'settings' => array_keys($settings), 'types' => array_keys($types), 'numbers' => [], 'sets' => [], 'starts' => [], 'errors' => []];

foreach ($locales as $l) {
    $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
    $texts = $fixed;
    foreach ([0, 1234.5, -1234.5, 1234567.891, 0.5, -0.25, 12, 1000000, 1e-5] as $n) {
        $g = new NumberFormatter($l, NumberFormatter::DECIMAL);
        $g->setAttribute(NumberFormatter::MAX_FRACTION_DIGITS, 6);
        foreach ([1, 0] as $grouping) {
            $g->setAttribute(NumberFormatter::GROUPING_USED, $grouping);
            $s = $g->format($n);
            $texts[] = $s;
            $texts[] = strtr($s, ['.' => ',', ',' => '.']);
            $texts[] = str_replace(["\u{a0}", "\u{202f}"], ' ', $s);
            $texts[] = $s.'x';
            $texts[] = ' '.$s.' ';
            $texts[] = $s.'%';
            $texts[] = '-'.ltrim($s, '-');
            $texts[] = str_replace($g->getSymbol(NumberFormatter::DECIMAL_SEPARATOR_SYMBOL), $g->getSymbol(NumberFormatter::GROUPING_SEPARATOR_SYMBOL), $s);
        }
    }
    foreach ([NumberFormatter::DECIMAL_SEPARATOR_SYMBOL, NumberFormatter::GROUPING_SEPARATOR_SYMBOL, NumberFormatter::MINUS_SIGN_SYMBOL, NumberFormatter::PLUS_SIGN_SYMBOL, NumberFormatter::EXPONENTIAL_SYMBOL, NumberFormatter::INFINITY_SYMBOL, NumberFormatter::NAN_SYMBOL, NumberFormatter::PERCENT_SYMBOL] as $sym) {
        $s = $f->getSymbol($sym);
        $texts[] = $s;
        $texts[] = '1'.$s.'5';
        $texts[] = $s.'1';
        $texts[] = '1'.$s;
    }
    $texts = array_values(array_unique($texts));
    $row = ['locale' => $l, 'texts' => $texts, 'answers' => []];
    foreach ($settings as $name => $attributes) {
        $g = new NumberFormatter($l, NumberFormatter::DECIMAL);
        foreach ($attributes as [$a, $v]) {
            $g->setAttribute($a, $v);
        }
        foreach ($name === 'grouping' ? $types : ['double' => NumberFormatter::TYPE_DOUBLE] as $tname => $type) {
            $answers = [];
            foreach ($texts as $t) {
                $position = 0;
                try {
                    $r = @$g->parse($t, $type, $position);
                    $answers[] = [result($r), $position, $g->getErrorCode(), $g->getErrorMessage()];
                } catch (Throwable $e) {
                    $answers[] = ['throw', get_class($e), $e->getMessage()];
                }
            }
            $row['answers'][$name][$tname] = $answers;
        }
    }
    $out['numbers'][] = $row;
}

foreach (['en', 'de', 'fr', 'de_CH', 'ar', 'fa', 'he'] as $l) {
    foreach (['strict' => 0, 'lenient' => 1] as $mode => $lenient) {
        $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
        $f->setAttribute(NumberFormatter::LENIENT_PARSE, $lenient);
        $sets = ['grouping' => [], 'decimal' => [], 'minus' => [], 'once' => [], 'repeated' => []];
        for ($cp = 0x20; $cp <= 0xFFFF; $cp++) {
            if ($cp >= 0xD800 && $cp <= 0xDFFF) {
                continue;
            }
            $c = mb_chr($cp, 'UTF-8');
            if (preg_match('/\p{Nd}/u', $c)) {
                continue;
            }
            $n = strlen($c);
            $p = 0;
            if (@$f->parse('1'.$c.'234', NumberFormatter::TYPE_DOUBLE, $p) === 1234.0 && $p === 4 + $n) {
                $sets['grouping'][] = $cp;
            }
            $p = 0;
            if (@$f->parse('1'.$c.'5', NumberFormatter::TYPE_DOUBLE, $p) === 1.5 && $p === 2 + $n) {
                $sets['decimal'][] = $cp;
            }
            $p = 0;
            $r = @$f->parse($c.'1', NumberFormatter::TYPE_DOUBLE, $p);
            if ($r === -1.0 && $p === 1 + $n) {
                $sets['minus'][] = $cp;
            } elseif ($r === 1.0 && $p === 1 + $n) {
                $sets['once'][] = $cp;
            }
            $p = 0;
            if (@$f->parse($c.$c.'1', NumberFormatter::TYPE_DOUBLE, $p) === 1.0 && $p === 1 + 2 * $n) {
                $sets['repeated'][] = $cp;
            }
        }
        $out['sets'][] = ['locale' => $l, 'mode' => $mode, 'sets' => $sets];
    }
}

// parse() from a position: the position is in bytes.
foreach (['en', 'de', 'fr', 'ar'] as $l) {
    $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
    foreach (['abc123', 'abc 1,234.5', 'x1.234,5y', "é12", "1\u{a0}234,5", '١٢٣٫٥', '12'] as $t) {
        foreach ([0, 1, 2, 3, 4, 20, -1] as $start) {
            $position = $start;
            $r = @$f->parse($t, NumberFormatter::TYPE_DOUBLE, $position);
            $out['starts'][] = [$l, $t, $start, result($r), $position, $f->getErrorCode(), $f->getErrorMessage()];
        }
    }
}

// Without $position, and the types parse() refuses.
$f = new NumberFormatter('en', NumberFormatter::DECIMAL);
foreach (['12x', 'x'] as $t) {
    $r = @$f->parse($t);
    $out['errors'][] = ['no_position', $t, result($r), $f->getErrorCode(), $f->getErrorMessage()];
}
foreach ([4, 5, -1] as $type) {
    try {
        $r = $f->parse('1', $type);
        $out['errors'][] = ['type', $type, result($r), $f->getErrorCode(), $f->getErrorMessage()];
    } catch (Throwable $e) {
        $out['errors'][] = ['type', $type, get_class($e), $e->getMessage()];
    }
}
// A failure, then a success: the error is reset.
$f->parse('x');
$f->parse('1');
$out['errors'][] = ['reset', $f->getErrorCode(), $f->getErrorMessage()];
foreach ([NumberFormatter::PERCENT, NumberFormatter::CURRENCY] as $style) {
    $g = new NumberFormatter('en', $style);
    foreach (['50%', '50', '$1.50', '1.50'] as $t) {
        $position = 0;
        $r = @$g->parse($t, NumberFormatter::TYPE_DOUBLE, $position);
        $out['errors'][] = ['style', $style, $t, result($r), $position, $g->getErrorCode(), $g->getErrorMessage()];
    }
}

echo json_encode($out, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
