<?php
// htmlspecialchars() with a false $double_encode, recorded from PHP 8.5.14 for
// crates/php2rs-compatibility-tools/tests/value/data/htmlspecialchars_once.json
// (scripts/record.sh value-htmlspecialchars-once): text in base64, flags, result.

$texts = ['', '<a href="x">\'&amp; &#39; &#x27; &nbsp; &unknown; &1; &; & &lt;/a>', '&#1114111; &#1114112; &#x110000; &#; &#x; &#xZ; &Amp; &eacute; &amp', '&&amp;;&amp;amp;', "é\xff&lt;\xe2\x82&gt;'", "&\xff;"];
$cases = [];
foreach ($texts as $text) {
    foreach ([0, 2, 3, 8, 11, 48, 51, 59] as $flags) {
        $cases[] = [base64_encode($text), $flags, base64_encode(htmlspecialchars($text, $flags, 'UTF-8', false))];
    }
}
echo json_encode($cases, JSON_THROW_ON_ERROR), "\n";
