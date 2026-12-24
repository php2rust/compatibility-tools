<?php
// What saveHTML() and saveHTML($node) write for attribute values that are
// not UTF-8 (PHP 8.4.27, libxml 2.9.14): DOMElement::setAttribute() stores
// the bytes as they are. Each value is set as `title` and `href` (URI
// escaped) on the <p> of a loaded document, under each kind of
// Content-Type meta, and the document, the document element and the <p>
// are saved with formatOutput false and true.
//
// Output: crates/php2rs-compatibility-tools/tests/dom_html/data/attribute_bytes.json
// (scripts/record.sh dom-html-bytes); strings are base64.

$values = [
    "\xFF", "a\xFFb", "\xC3", "a\xC3", "\xE2\x82", "\xE2\x82z", "caf\xC3\xA9\xFF",
    "\xED\xA0\x80", "\xF4\x90\x80\x80", "\xC0\xAF", "\x80", "\xFE\xFF", "<\xFF&",
    "\xFF\xFF\xFF", "x\xF0\x9F\x98",
    "\x80\x80", "\xBF\xBF\xBF", "\xF8\x88\x80\x80\x80", "\xC3\xA9\xC3", "\xE9", "\xEF\xBF\xBF",
    "\xF0\x80\x80\x80", "\xC3\xC3\xA9", "\xC2\x80", "\xC5\x93", "\xE2\x82\xAC", "\xF0\x9F\x98\x80", "\xC1\xBF",
    "\xE0\x80\xAF", "\xC3\x28", "\xE2\x28\xA1", "\xF0\x28\x8C\xBC", "a\x00b", "\xC3\xA9\xE2",
];
$metas = [
    'none' => '',
    'utf-8' => '<meta http-equiv="Content-Type" content="text/html; charset=utf-8">',
    'iso-8859-1' => '<meta http-equiv="Content-Type" content="text/html; charset=iso-8859-1">',
    'us-ascii' => '<meta http-equiv="Content-Type" content="text/html; charset=us-ascii">',
    'meta charset' => '<meta charset="utf-8">',
];

$out = [];
foreach ($values as $value) {
    foreach ($metas as $meta => $tag) {
        foreach (['title', 'href'] as $name) {
            $doc = new DOMDocument();
            libxml_use_internal_errors(true);
            $doc->loadHTML("<html><head>$tag</head><body><p>x</p></body></html>");
            libxml_clear_errors();
            $p = $doc->getElementsByTagName('p')->item(0);
            $p->setAttribute($name, $value);
            $record = ['value' => base64_encode($value), 'meta' => $meta, 'name' => $name];
            foreach ([false, true] as $format) {
                $doc->formatOutput = $format;
                $key = $format ? 'format' : 'plain';
                $saved = $doc->saveHTML();
                $record["document_$key"] = false === $saved ? false : base64_encode($saved);
                $record["element_$key"] = base64_encode($doc->saveHTML($doc->documentElement));
                $record["p_$key"] = base64_encode($doc->saveHTML($p));
            }
            $out[] = $record;
        }
    }
}
echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
