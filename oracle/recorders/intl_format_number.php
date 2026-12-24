<?php
// ext/intl's NumberFormatter on ICU 78.3 (crates/php2rs-compatibility-tools/tests/intl_format/data/number.json,
// scripts/record.sh intl-format-number, the php-icu78 service):
//
// - locales: per locale ICU ships, the patterns of the DECIMAL, PERCENT,
//   CURRENCY and SCIENTIFIC styles, the symbols (NumberFormatter's
//   *_SYMBOL constants, in their order) and the currency spacing (what
//   formatCurrency() writes for a currency whose symbol ends in a letter);
// - currencies: per locale, the symbol of each ISO 4217 code ICU knows
//   (CURRENCY_SYMBOL with the code as CURRENCY_CODE), where it is not the
//   code itself;
// - formats: per locale, the currencies with their own decimal and grouping
//   separators (ICU's Currencies/<code>[2] in the first of the locale and
//   the locales it falls back to, its %%Parent or its truncation, then
//   root, that has the code);
// - digits: each code's fraction digits and rounding increment, and
//   formatCurrency(1234.5678) in en;
// - corpus: numbers in each style in sample locales, as format() and
//   formatCurrency() write them;
// - attributes: format() with each attribute set, in sample locales;
// - types: format() with TYPE_INT32, TYPE_INT64, TYPE_DOUBLE;
// - errors: what the constructor and the setters do with bad values.
//
// false (a call failing) is written as false.

ini_set('display_errors', 'stderr');
Locale::setDefault('en_US');

$styles = ['decimal' => NumberFormatter::DECIMAL, 'percent' => NumberFormatter::PERCENT, 'currency' => NumberFormatter::CURRENCY, 'scientific' => NumberFormatter::SCIENTIFIC];
$symbols = [
    'decimal_separator' => NumberFormatter::DECIMAL_SEPARATOR_SYMBOL,
    'grouping_separator' => NumberFormatter::GROUPING_SEPARATOR_SYMBOL,
    'pattern_separator' => NumberFormatter::PATTERN_SEPARATOR_SYMBOL,
    'percent' => NumberFormatter::PERCENT_SYMBOL,
    'zero_digit' => NumberFormatter::ZERO_DIGIT_SYMBOL,
    'digit' => NumberFormatter::DIGIT_SYMBOL,
    'minus_sign' => NumberFormatter::MINUS_SIGN_SYMBOL,
    'plus_sign' => NumberFormatter::PLUS_SIGN_SYMBOL,
    'currency' => NumberFormatter::CURRENCY_SYMBOL,
    'intl_currency' => NumberFormatter::INTL_CURRENCY_SYMBOL,
    'monetary_separator' => NumberFormatter::MONETARY_SEPARATOR_SYMBOL,
    'exponential' => NumberFormatter::EXPONENTIAL_SYMBOL,
    'permill' => NumberFormatter::PERMILL_SYMBOL,
    'pad_escape' => NumberFormatter::PAD_ESCAPE_SYMBOL,
    'infinity' => NumberFormatter::INFINITY_SYMBOL,
    'nan' => NumberFormatter::NAN_SYMBOL,
    'significant_digit' => NumberFormatter::SIGNIFICANT_DIGIT_SYMBOL,
    'monetary_grouping_separator' => NumberFormatter::MONETARY_GROUPING_SEPARATOR_SYMBOL,
];

// ISO 4217 codes ICU knows, and a few it does not.
$codes = [];
foreach (ResourceBundle::create('en', 'ICUDATA-curr')['Currencies'] as $code => $names) {
    $codes[] = $code;
}

$out = ['icu' => INTL_ICU_VERSION, 'symbols' => array_keys($symbols), 'locales' => [], 'currencies' => [], 'digits' => [], 'corpus' => [], 'attributes' => [], 'types' => [], 'errors' => [], 'probes' => [], 'formats' => []];

foreach (ResourceBundle::getLocales('') as $l) {
    $row = ['locale' => $l, 'patterns' => [], 'symbols' => []];
    foreach ($styles as $name => $style) {
        $row['patterns'][] = (new NumberFormatter($l, $style))->getPattern();
    }
    $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
    foreach ($symbols as $const) {
        $row['symbols'][] = $f->getSymbol($const);
    }
    $c = new NumberFormatter($l, NumberFormatter::CURRENCY);
    $row['currency'] = $c->getTextAttribute(NumberFormatter::CURRENCY_CODE);
    $row['spacing'] = [$c->formatCurrency(1, 'XYZ'), $c->formatCurrency(-1, 'XYZ')];
    $out['locales'][] = $row;
    $own = [];
    foreach ($codes as $code) {
        $c->setTextAttribute(NumberFormatter::CURRENCY_CODE, $code);
        if ($code !== $symbol = $c->getSymbol(NumberFormatter::CURRENCY_SYMBOL)) {
            $own[$code] = $symbol;
        }
    }
    $out['currencies'][] = ['locale' => $l, 'symbols' => $own];
}

// The curr tree's own entries with a format, and its parents.
$own = [];
$parents = [];
foreach (ResourceBundle::getLocales('') as $l) {
    $b = ResourceBundle::create($l, 'ICUDATA-curr', false);
    if (!$b) {
        continue;
    }
    $parent = $b['%%Parent'];
    if (is_string($parent)) {
        $parents[$l] = $parent;
    }
    $c = $b['Currencies'];
    if ($c instanceof ResourceBundle) {
        foreach ($c as $code => $v) {
            $own[$l][$code] = $v instanceof ResourceBundle && $v->count() > 2 ? [$v[2][1], $v[2][2]] : null;
        }
    }
}
foreach (ResourceBundle::getLocales('') as $l) {
    $resolved = [];
    for ($k = $l; null !== $k;) {
        $resolved += $own[$k] ?? [];
        if ('root' === $k) {
            break;
        }
        $k = $parents[$k] ?? (false !== ($i = strrpos($k, '_')) ? substr($k, 0, $i) : 'root');
    }
    $resolved = array_filter($resolved);
    ksort($resolved);
    $out['formats'][] = ['locale' => $l, 'formats' => $resolved];
}

$en = new NumberFormatter('en', NumberFormatter::CURRENCY);
foreach (array_merge($codes, ['XYZ', 'YEN', 'ABC']) as $code) {
    $en->setTextAttribute(NumberFormatter::CURRENCY_CODE, $code);
    $out['digits'][$code] = [$en->getAttribute(NumberFormatter::FRACTION_DIGITS), $en->getAttribute(NumberFormatter::ROUNDING_INCREMENT), $en->formatCurrency(1234.5678, $code)];
}

$sample = ['en', 'en_IN', 'en_CH', 'fr', 'fr_CH', 'de', 'de_CH', 'es', 'it', 'pt_BR', 'nl', 'sv', 'pl', 'ru', 'ar', 'ar_EG', 'fa', 'he', 'hi', 'bn', 'th', 'ja', 'zh', 'ko', 'tr', 'es_419', 'sw', 'my', 'mr', 'ne'];
$numbers = [0, 1, -1, 12.345, -12.345, 0.5, 1.5, 2.5, -2.5, 1234, 12345, 123456, 1234567.891, -1234567.891, 0.000123, 1e15, 1.5e20, 1e-7, 100, 0.1 + 0.2, 999.9995, 2147483647, PHP_INT_MAX, -PHP_INT_MAX - 1, INF, -INF, NAN, '12.345', '1e3', '-0', 0.125, 0.135, -0.0, 1e-20, 123456789012345678, -9.995, 5e-324, 1.7976931348623157e308];
foreach ($sample as $l) {
    foreach ($styles as $name => $style) {
        $f = new NumberFormatter($l, $style);
        $row = [];
        foreach ($numbers as $n) {
            $row[] = $f->format($n);
        }
        $out['corpus'][] = ['locale' => $l, 'style' => $name, 'out' => $row];
    }
    $c = new NumberFormatter($l, NumberFormatter::CURRENCY);
    foreach (['EUR', 'USD', 'JPY', 'GBP', 'CHF', 'INR', 'BHD', 'XYZ', 'YEN'] as $code) {
        $row = [];
        foreach ($numbers as $n) {
            $row[] = is_string($n) ? $c->formatCurrency((float) $n, $code) : $c->formatCurrency($n, $code);
        }
        $out['corpus'][] = ['locale' => $l, 'style' => 'currency:'.$code, 'out' => $row];
    }
}
$out['numbers'] = array_map(fn ($n) => is_float($n) && (is_nan($n) || is_infinite($n)) ? (string) $n : $n, $numbers);

$attributes = [
    'GROUPING_USED' => [NumberFormatter::GROUPING_USED, [0, 1]],
    'DECIMAL_ALWAYS_SHOWN' => [NumberFormatter::DECIMAL_ALWAYS_SHOWN, [0, 1]],
    'MAX_INTEGER_DIGITS' => [NumberFormatter::MAX_INTEGER_DIGITS, [0, 1, 3, 10]],
    'MIN_INTEGER_DIGITS' => [NumberFormatter::MIN_INTEGER_DIGITS, [0, 1, 3, 10]],
    'INTEGER_DIGITS' => [NumberFormatter::INTEGER_DIGITS, [0, 2, 5]],
    'MAX_FRACTION_DIGITS' => [NumberFormatter::MAX_FRACTION_DIGITS, [0, 1, 2, 5, 20]],
    'MIN_FRACTION_DIGITS' => [NumberFormatter::MIN_FRACTION_DIGITS, [0, 1, 2, 5]],
    'FRACTION_DIGITS' => [NumberFormatter::FRACTION_DIGITS, [0, 1, 2, 4]],
    'MULTIPLIER' => [NumberFormatter::MULTIPLIER, [1, 2, 100, -1, 0]],
    'GROUPING_SIZE' => [NumberFormatter::GROUPING_SIZE, [0, 1, 2, 4]],
    'ROUNDING_MODE' => [NumberFormatter::ROUNDING_MODE, [NumberFormatter::ROUND_CEILING, NumberFormatter::ROUND_FLOOR, NumberFormatter::ROUND_DOWN, NumberFormatter::ROUND_UP, NumberFormatter::ROUND_HALFEVEN, NumberFormatter::ROUND_HALFDOWN, NumberFormatter::ROUND_HALFUP]],
    'ROUNDING_INCREMENT' => [NumberFormatter::ROUNDING_INCREMENT, [0, 0.05, 0.5, 5, 1]],
    'FORMAT_WIDTH' => [NumberFormatter::FORMAT_WIDTH, [0, 5, 12]],
    'PADDING_POSITION' => [NumberFormatter::PADDING_POSITION, [NumberFormatter::PAD_BEFORE_PREFIX, NumberFormatter::PAD_AFTER_PREFIX, NumberFormatter::PAD_BEFORE_SUFFIX, NumberFormatter::PAD_AFTER_SUFFIX]],
    'SECONDARY_GROUPING_SIZE' => [NumberFormatter::SECONDARY_GROUPING_SIZE, [0, 2, 4]],
    'SIGNIFICANT_DIGITS_USED' => [NumberFormatter::SIGNIFICANT_DIGITS_USED, [0, 1]],
    'MIN_SIGNIFICANT_DIGITS' => [NumberFormatter::MIN_SIGNIFICANT_DIGITS, [1, 3, 6]],
    'MAX_SIGNIFICANT_DIGITS' => [NumberFormatter::MAX_SIGNIFICANT_DIGITS, [1, 3, 6]],
    'LENIENT_PARSE' => [NumberFormatter::LENIENT_PARSE, [0, 1]],
];
$attrNumbers = [0, 1.5, -2.5, 12.345, 0.12345, 1234567.891, -0.005, 123];
foreach (['en', 'fr', 'de_CH', 'hi', 'ar'] as $l) {
    foreach (['decimal' => NumberFormatter::DECIMAL, 'percent' => NumberFormatter::PERCENT, 'currency' => NumberFormatter::CURRENCY] as $sname => $style) {
        $f = new NumberFormatter($l, $style);
        $defaults = [];
        foreach ($attributes as $name => [$const, $values]) {
            $defaults[$name] = $f->getAttribute($const);
        }
        $out['attributes'][] = ['locale' => $l, 'style' => $sname, 'defaults' => $defaults];
        foreach ($attributes as $name => [$const, $values]) {
            foreach ($values as $v) {
                $f = new NumberFormatter($l, $style);
                $ok = $f->setAttribute($const, $v);
                $row = [];
                foreach ($attrNumbers as $n) {
                    $row[] = 'currency' === $sname ? $f->formatCurrency($n, 'EUR') : $f->format($n);
                }
                $out['attributes'][] = ['locale' => $l, 'style' => $sname, 'attribute' => $name, 'value' => $v, 'set' => $ok, 'pattern' => $f->getPattern(), 'out' => $row];
            }
        }
    }
}

$f = new NumberFormatter('en', NumberFormatter::DECIMAL);
foreach ([12.345, -12.9, 2147483648, 1e20, '12.345', '99', PHP_INT_MAX, true, null] as $n) {
    $row = [];
    foreach ([NumberFormatter::TYPE_DEFAULT, NumberFormatter::TYPE_INT32, NumberFormatter::TYPE_INT64, NumberFormatter::TYPE_DOUBLE, NumberFormatter::TYPE_CURRENCY] as $t) {
        try {
            $row[] = $f->format($n, $t);
        } catch (\Throwable $e) {
            $row[] = ['throws' => [$e::class, $e->getMessage()]];
        }
    }
    $out['types'][] = ['input' => var_export($n, true), 'out' => $row];
}

foreach (['en_US', 'en_IN', 'en@numbers=arab', 'ar@numbers=latn', 'hi@numbers=deva', 'de_CH@currency=EUR', 'sr_Latn', 'zh_Hant_HK', 'pt_PT', 'es_MX', 'C', 'iw', 'no', 'xx_YY', 'en_XX'] as $l) {
    try {
        $f = new NumberFormatter($l, NumberFormatter::DECIMAL);
        $c = new NumberFormatter($l, NumberFormatter::CURRENCY);
        $out['probes'][] = ['locale' => $l, 'resolved' => $f->getLocale(), 'out' => [$f->format(-1234567.891), $c->formatCurrency(-1234.5, 'EUR'), $c->formatCurrency(1234.5, 'USD')]];
    } catch (\Throwable $e) {
        $out['probes'][] = ['locale' => $l, 'throws' => [$e::class, $e->getMessage()]];
    }
}

foreach ([['xx', NumberFormatter::DECIMAL], ['en', 999], ['', NumberFormatter::DECIMAL], ['root', NumberFormatter::DECIMAL], ['en', NumberFormatter::PATTERN_DECIMAL], ['en', NumberFormatter::SPELLOUT], ['en', NumberFormatter::ORDINAL], ['en', NumberFormatter::DURATION]] as [$l, $s]) {
    try {
        $f = new NumberFormatter($l, $s);
        $out['errors'][] = ['args' => [$l, $s], 'pattern' => $f->getPattern(), 'locale' => $f->getLocale(), 'out' => $f->format(12.345)];
    } catch (\Throwable $e) {
        $out['errors'][] = ['args' => [$l, $s], 'throws' => [$e::class, $e->getMessage()]];
    }
}

$c = new NumberFormatter('en_US', NumberFormatter::CURRENCY);
$d = new NumberFormatter('en_US', NumberFormatter::DECIMAL);
foreach (['en_CH', 'en_150', 'en_AT', 'de_AT', 'pt_PT', 'kea', 'tr', 'ca', 'it', 'el', 'et', 'gl', 'de_LU', 'eu', 'pt_CV'] as $l) {
    $s = new NumberFormatter($l, NumberFormatter::CURRENCY);
    foreach (['EUR', 'ESP', 'LUF', 'GRD', 'EEK', 'ITL', 'CVE', 'PTE', 'TRY', 'USD'] as $code) {
        $out['specific'][] = ['locale' => $l, 'code' => $code, 'out' => $s->formatCurrency(-1234567.891, $code)];
    }
}

foreach (['eur', 'EURO', '', 'E1', 'usd', 'Eur', 'XXX', 'ABCD', "\u{e9}ur"] as $code) {
    try {
        $out['codes'][] = ['code' => $code, 'out' => [$c->formatCurrency(-1234.5, $code), $d->formatCurrency(-1234.5, $code)]];
    } catch (\Throwable $e) {
        $out['codes'][] = ['code' => $code, 'throws' => [$e::class, $e->getMessage()]];
    }
}

echo json_encode($out, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRETTY_PRINT | JSON_PRESERVE_ZERO_FRACTION), "\n";
