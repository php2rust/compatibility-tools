<?php
// NumberFormatter with the locale keyword "numbers" on ICU 78.3
// (crates/php2rs-compatibility-tools/tests/intl_format/data/numbering.json,
// scripts/record.sh intl-format-numbering, the php-icu78 service):
//
// - systems: the numbering systems with ten digits, each with its digits;
// - refused: names that are not one (a system with rules, native,
//   traditional, finance, default, unknown ones), and what a formatter of
//   en does with each;
// - own: per locale and system, the values (the patterns of the DECIMAL,
//   PERCENT, CURRENCY and SCIENTIFIC styles, the 18 symbols, the
//   approximately sign) that are not the locale's without the keyword;
// - corpus: numbers in sample locales with every system, and what parse()
//   reads from the DECIMAL texts;
// - sums: per locale, the md5 of the numbers in every system.

ini_set('display_errors', 'stderr');
ini_set('serialize_precision', '-1');
Locale::setDefault('en_US');

// CLDR 48's numbering systems with digits.
$names = explode(' ', 'adlm ahom arab arabext bali beng bhks brah cakm cham deva diak fullwide gara gong gonm gujr gukh guru hanidec hmng hmnp java kali kawi khmr knda krai lana lanatham laoo latn lepc limb mathbold mathdbl mathmono mathsanb mathsans mlym modi mong mroo mtei mymr mymrepka mymrpao mymrshan mymrtlng nagm newa nkoo olck onao orya osma outlined rohg saur segment shrd sind sinh sora sund sunu takr talu tamldec telu thai tibt tirh tnsa tols vaii wara wcho');
$styles = [NumberFormatter::DECIMAL, NumberFormatter::PERCENT, NumberFormatter::CURRENCY, NumberFormatter::SCIENTIFIC];

$values = static function (string $locale) use ($styles): array {
    $row = [];
    foreach ($styles as $style) {
        $row[] = (new NumberFormatter($locale, $style))->getPattern();
    }
    $f = new NumberFormatter($locale, NumberFormatter::DECIMAL);
    for ($i = 0; $i < 18; ++$i) {
        $row[] = $f->getSymbol($i);
    }
    $one = $f->format(1);
    $f->setTextAttribute(NumberFormatter::POSITIVE_PREFIX, 'a~');
    $text = $f->format(1);
    $row[] = substr($text, 1, strlen($text) - 1 - strlen($one));

    return $row;
};

$out = ['icu' => INTL_ICU_VERSION, 'systems' => [], 'refused' => [], 'own' => [], 'corpus' => [], 'sums' => []];
$systems = [];
foreach ($names as $name) {
    try {
        $f = new NumberFormatter('en@numbers='.$name, NumberFormatter::DECIMAL);
    } catch (IntlException) {
        fwrite(STDERR, "not a system of this ICU: $name\n");
        continue;
    }
    $systems[] = $name;
    $out['systems'][$name] = implode('', array_map($f->format(...), range(0, 9)));
}

foreach (['armn', 'armnlow', 'cyrl', 'ethi', 'geor', 'grek', 'greklow', 'hanidays', 'hans', 'hansfin', 'hant', 'hantfin', 'hebr', 'jpan', 'jpanfin', 'jpanyear', 'roman', 'romanlow', 'taml', 'native', 'traditional', 'finance', 'default', 'foo', 'ARAB', 'Latn', '', 'arabic', 'latin'] as $name) {
    try {
        $f = new NumberFormatter('en@numbers='.$name, NumberFormatter::DECIMAL);
        $out['refused'][] = ['name' => $name, 'out' => $f->format(-1234.5)];
    } catch (IntlException $e) {
        $out['refused'][] = ['name' => $name, 'throws' => $e->getMessage()];
    }
}

$numbers = [0, -1234567.891, 9.5, NAN, -INF];
$texts = static function (string $locale) use ($styles, $numbers): array {
    $row = [];
    foreach (array_slice($styles, 0, 3) as $style) {
        $f = new NumberFormatter($locale, $style);
        foreach ($numbers as $n) {
            $row[] = NumberFormatter::CURRENCY === $style ? $f->formatCurrency($n, 'EUR') : $f->format($n);
        }
    }

    return $row;
};
$parse = static function (string $locale, array $texts): array {
    $f = new NumberFormatter($locale, NumberFormatter::DECIMAL);

    return array_map(static fn ($text) => is_nan((float) $n = $f->parse($text)) || is_infinite((float) $n) ? (string) $n : $n, $texts);
};
$out['numbers'] = array_map(static fn ($n) => is_finite($n) ? $n : (string) $n, $numbers);
$sample = ['en', 'de_CH', 'fr', 'ar', 'ar_EG', 'fa', 'hi', 'ur', 'he', 'my', 'pt_PT'];
foreach (ResourceBundle::getLocales('') as $l) {
    $default = $values($l);
    $all = '';
    foreach ($systems as $name) {
        $own = array_diff_assoc($values("$l@numbers=$name"), $default);
        $out['own'][] = [$l, $name, (object) $own];
        $row = $texts("$l@numbers=$name");
        $all .= implode("\n", $row)."\n";
        if (in_array($l, $sample, true)) {
            $out['corpus'][] = ['locale' => $l, 'system' => $name, 'out' => $row, 'parse' => $parse("$l@numbers=$name", array_slice($row, 0, 5))];
        }
    }
    $out['sums'][$l] = md5($all);
}

echo json_encode($out, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_PRESERVE_ZERO_FRACTION), "\n";
