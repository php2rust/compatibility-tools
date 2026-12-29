<?php
// NumberFormatter's patterns and its SCIENTIFIC style on ICU 78.3
// (crates/php2rs-compatibility-tools/tests/intl_format/data/number_patterns.json,
// scripts/record.sh intl-format-number-patterns, the php-icu78 service):
//
// - patterns: setPattern() with patterns written by hand and random ones:
//   the error, or getPattern(), the attributes and what format() writes;
// - steps: setPattern(), setAttribute(), setTextAttribute() and setSymbol()
//   in any order on each style, with getPattern() and format() after them;
// - scientific: the SCIENTIFIC style in every locale ICU ships;
// - constructor: PATTERN_DECIMAL;
// - messages: {0,number,PATTERN} of MessageFormatter.
//
// php intl_format_number_patterns.php [SEED [COUNT]]

ini_set('display_errors', 'stderr');
Locale::setDefault('en_US');
mt_srand((int) ($argv[1] ?? 1));
$count = (int) ($argv[2] ?? 500);

$numbers = [0, 1, -1, 1234.5678, -0.00123, 999.96, 99.5, -123456789, 5e-7, 0.05, 1.5e22, INF, -INF, NAN];
$pick = static fn (array $a) => $a[mt_rand(0, count($a) - 1)];
$formats = static fn (NumberFormatter $f, array $numbers) => array_map(static fn ($n) => $f->format($n), $numbers);
$attributes = static function (NumberFormatter $f) {
    $r = [];
    for ($a = 0; $a <= 19; ++$a) {
        $r[] = $f->getAttribute($a);
    }

    return $r;
};

$affix = static function () use ($pick) {
    $s = '';
    for ($n = mt_rand(0, 2); $n > 0; --$n) {
        $s .= $pick(['a', ' ', '-', '+', '%', '‰', '¤', '¤¤', "'0'", "''", "'-'", 'é', '~', '(', 'x', '$', "'a;b'"]);
    }

    return $s;
};
$body = static function () use ($pick) {
    $s = $pick(['#,##0', '0', '#', '#,##,##0', '#0', '00', '##0', '000', '0,000', '@', '@@', '@#', '@@##', '#,##@', '', '#,###', '5', '#,#50', '0,0', '#,###,##0']);
    $s .= $pick(['', '', '.', '.0', '.00', '.#', '.0#', '.###', '.05', '.25', '.00##', '.5']);

    return $s.$pick(['', '', '', 'E0', 'E00', 'E+0', 'E']);
};
$pad = static fn () => 0 === mt_rand(0, 9) ? '*'.$pick(['x', '*', ' ', "''", "'y'", '0', '#', 'é']) : '';
$random = static function () use ($affix, $body, $pad, $pick) {
    $one = static fn () => $pad().$affix().$pad().$body().$pad().$affix().$pad();
    $s = $one();
    if (0 === mt_rand(0, 3)) {
        $s .= ';'.$one();
    }
    if (0 === mt_rand(0, 14)) {
        $at = mt_rand(0, mb_strlen($s));
        $s = mb_substr($s, 0, $at).$pick(['#', '0', ',', '.', 'E', ';', "'", '*', '@', '1']).mb_substr($s, $at);
    }

    return $s;
};

$patterns = ['0.00E0', '##0.##E0', '#E0', '000E00', '0.0E+00', '@@E0', '@@#E0', '#,##0E0', '##0E0', '00.00E0', '#.##E0', '.00E0', '##########0E0', '########0E0', '#######0E0', '0.05', '#,##0.25', '*x#,##0.00', '$*x#,##0.00', '#,##0*x a', '#,##0 a*x', "*'x'0000000000", "*''000000", '¤#,##0.00', '¤0', '¤¤ 0.0', '0;(0)', '0;-0', '0.0;0.0-', "'a'b0", '', '#', '.', '0.', '#.', 'abc', '0a0', '0;', ';', '0;0;0', '0.0.0', '**0', '*', '0E', '0E+', '0E0.0', '#0#', '0,', '0,0,00', ',0', '0@', '@0', '#,##,##0.###', '%0', '0‰', "0'", "'", "0*'", '0 E0', '0E0%', 'x*a0y', '0.00#0', '1', '10', '100', '0.00#5', '@@5', "'0'0", '-0', '+0', '+0;-0', '~0', '*x0*y', "\u{200e}0", '0;*x0', '0E00000', '#@#', '00@', '@@.0', '@,@@@', '0,000.0,0', '0,,0', '¤#,##0.05', '¤0.0E0', '¤#E0', '0.000;0', '¤;0', '#,##0.00¤;(#,##0.00¤)'];
$locales = ['en', 'de_CH', 'ar_EG', 'fa', 'hi', 'sv'];

$out = ['icu' => INTL_ICU_VERSION, 'numbers' => array_map(static fn ($n) => is_float($n) && !is_finite($n) ? (string) $n : $n, $numbers), 'patterns' => [], 'steps' => [], 'scientific' => [], 'constructor' => [], 'messages' => []];
$cases = [];
foreach ($patterns as $p) {
    foreach (['en', 'ar_EG'] as $l) {
        $cases[] = [$l, $p];
    }
}
for ($i = 0; $i < $count; ++$i) {
    $cases[] = [$pick($locales), $random()];
}
foreach ($cases as [$l, $p]) {
    $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
    if ($f->setPattern($p)) {
        $out['patterns'][] = [$l, $p, $f->getPattern(), $attributes($f), $formats($f, $numbers), $f->formatCurrency(1234.5678, 'EUR')];
    } else {
        $out['patterns'][] = [$l, $p, $f->getErrorCode(), $f->getErrorMessage()];
    }
}

$values = [NumberFormatter::GROUPING_USED => [0, 1], NumberFormatter::DECIMAL_ALWAYS_SHOWN => [0, 1], NumberFormatter::MAX_INTEGER_DIGITS => [0, 2, 6, 9], NumberFormatter::MIN_INTEGER_DIGITS => [0, 1, 3], NumberFormatter::INTEGER_DIGITS => [1, 2, 4], NumberFormatter::MAX_FRACTION_DIGITS => [0, 1, 5], NumberFormatter::MIN_FRACTION_DIGITS => [0, 1, 4], NumberFormatter::FRACTION_DIGITS => [0, 3], NumberFormatter::MULTIPLIER => [1, 3, 100, -10], NumberFormatter::GROUPING_SIZE => [0, 2, 3], NumberFormatter::ROUNDING_MODE => [0, 1, 2, 3, 4, 5, 6], NumberFormatter::ROUNDING_INCREMENT => [0, 0.05, 5, 0.25, 100], NumberFormatter::FORMAT_WIDTH => [0, 10, 16], NumberFormatter::PADDING_POSITION => [0, 1, 2, 3], NumberFormatter::SECONDARY_GROUPING_SIZE => [0, 2, 3], NumberFormatter::SIGNIFICANT_DIGITS_USED => [0, 1], NumberFormatter::MIN_SIGNIFICANT_DIGITS => [1, 3], NumberFormatter::MAX_SIGNIFICANT_DIGITS => [2, 4]];
$styles = [NumberFormatter::DECIMAL, NumberFormatter::CURRENCY, NumberFormatter::PERCENT, NumberFormatter::SCIENTIFIC];
for ($i = 0; $i < $count; ++$i) {
    $l = $pick($locales);
    $style = $pick($styles);
    $f = new NumberFormatter($l, $style);
    $steps = [];
    for ($n = mt_rand(1, 4); $n > 0; --$n) {
        switch (mt_rand(0, 5)) {
            case 0:
                $p = $pick(['#,##0.00', '0.###E0', '¤0.0', '(0);-0', '*x#,##0', '##0.00E+0', '0.05', $random()]);
                $steps[] = ['pattern', $p, $f->setPattern($p)];
                break;
            case 1:
                $a = mt_rand(0, 5);
                $v = 4 === $a ? $pick(['z', "'", '*']) : (5 === $a ? $pick(['JPY', 'eur', 'BHD', '']) : $pick(['', '-', "a'b", ' x', '%', '-+a', '~', '¤', '(']));
                $steps[] = ['text', $a, $v, $f->setTextAttribute($a, $v)];
                break;
            default:
                $a = array_rand($values);
                $v = $pick($values[$a]);
                $steps[] = ['attribute', $a, $v, $f->setAttribute($a, $v)];
        }
    }
    if (0 === mt_rand(0, 5)) {
        $s = $pick([[NumberFormatter::EXPONENTIAL_SYMBOL, '×10^'], [NumberFormatter::ZERO_DIGIT_SYMBOL, '٠'], [NumberFormatter::MINUS_SIGN_SYMBOL, '−'], [NumberFormatter::PLUS_SIGN_SYMBOL, 'p']]);
        $steps[] = ['symbol', $s[0], $s[1], $f->setSymbol($s[0], $s[1])];
    }
    $out['steps'][] = [$l, $style, $steps, $f->getPattern(), $attributes($f), $formats($f, $numbers)];
}

foreach (ResourceBundle::getLocales('') as $l) {
    $f = new NumberFormatter($l, NumberFormatter::SCIENTIFIC);
    $out['scientific'][] = [$l, $f->getPattern(), $f->format(-1234.5), $f->format(0.00012), $f->format(0)];
}

foreach (['#,##0.0', '0.00E0', '¤0.000', '*', '0a0', '#,##0E0', '0@', '*x0*y', "0'"] as $p) {
    try {
        $f = new NumberFormatter('de', NumberFormatter::PATTERN_DECIMAL, $p);
        $out['constructor'][] = [$p, $f->getPattern(), $f->format(1234.5678)];
    } catch (IntlException $e) {
        $out['constructor'][] = [$p, $e->getMessage()];
    }
    try {
        $f = new MessageFormatter('de', '{0,number,'.$p.'}');
        $out['messages'][] = [$p, $f->format([1234.5678])];
    } catch (IntlException $e) {
        $out['messages'][] = [$p, $e->getCode(), $e->getMessage()];
    }
}

echo json_encode($out, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
