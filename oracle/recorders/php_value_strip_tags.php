<?php
// strip_tags($string, $allowed_tags), for
// crates/php2rs-compatibility-tools/tests/value/data/strip_tags.json
// (scripts/record.sh value-strip-tags): [string, allowed, result], in
// base64. Arguments: the seed and the number of random strings.

[, $seed, $count] = $argv + [1 => '1', 2 => '4000'];
mt_srand((int) $seed);

$parts = [
    'markup' => ['<', '<', '>', '>', '</', '/>', '"', "'", ' ', "\n", 'a', 'b', 'br', 'a href=', '!', '!--', '-->', '--', '-', '?', '?>', '<?', '<?php ', '<?xml ', '<!--', '<!', '(', ')', '\\', "\0", '=', '/', 'x', 'é', '<a>', '</a>', '<b x="1">', '<br/>', '1', '&lt;', 'doctype', '<!DOCTYPE '],
    'names' => ['<', '>', '</', '/', ' ', "\t", 'a', 'A', 'b', '<a', '<A', '<b', '<br', '<a>', '</a>', '<B>', '<br />', '<h1>', '1', '-', ':', "\0", '"', "'"],
];
$allowed = ['', '', '', '<a>', '<a><b>', '<A><br>', 'a', '<h1><a>', '<a', '<a >', '<br/>', '</a>', '<!--><a>', '<?><a>', '<>', '<a-b>', '< a>', "<a\0><b>"];
$fixed = ['', 'a < b', 'a <b', 'a<', '<', '<<a>>x', '< a>x', "<a\n>x", '<a title=">">x', "<a title='>'>x", '<!-- > -->x', '<!-- " -->x', "<!-- it's -->x", '<!->x', '<!-->x', '<!--->x', '<?php echo "?>"; ?>x', "<?php it's ?>x", '<? a > b ?>x', '<?xml version="1.0"?>x', '<!DOCTYPE html [ <!ENTITY a "b"> ]>x', "a\0b", '<a<b>c>d', '<a "<b>" >c', "1<2 and 3>2", 'x<3', '<3>x', '<ａ>x', '</>x', '<>x', '<br/>x', '<br />x', '<p>a</p><P>b</P>', '<script>alert("<b>")</script>x'];

$cases = [];
$add = static function (string $string, string $tags) use (&$cases): void {
    $cases[] = [base64_encode($string), base64_encode($tags), base64_encode(strip_tags($string, $tags))];
};
foreach ($fixed as $string) {
    foreach (['', '<a>', '<p><br>'] as $tags) {
        $add($string, $tags);
    }
}
for ($i = 0; $i < $count; ++$i) {
    $words = $parts[mt_rand(0, 2) ? 'markup' : 'names'];
    $string = '';
    for ($n = mt_rand(1, 12); $n > 0; --$n) {
        $string .= $words[mt_rand(0, count($words) - 1)];
    }
    $add($string, $allowed[mt_rand(0, count($allowed) - 1)]);
}

echo json_encode($cases, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), "\n";
