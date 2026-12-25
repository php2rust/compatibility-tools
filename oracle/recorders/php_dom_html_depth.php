<?php
// Where DOMDocument::loadHTML() stops in a deeply nested document (PHP
// 8.4.27, libxml 2.9.14): libxml refuses an element below more than 256
// open elements ("Excessive depth in document: 256 use XML_PARSE_HUGE
// option") and reads nothing after its start tag. The elements and the
// text in front of it stay in the document.
//
// Each input is loaded as it is (all ASCII), with libxml's errors
// collected; "stopped" tells that the depth error was among them. The
// document is saved with formatOutput false ("plain") and true ("format").
//
// Output: crates/php2rs-compatibility-tools/tests/dom_html/data/depth.json
// (scripts/record.sh dom-html-depth); sources and results are base64.

$open = static fn (string $name, int $count): string => str_repeat("<$name>", $count);
$close = static fn (string $name, int $count): string => str_repeat("</$name>", $count);
$nested = static fn (string $name, int $count): string => $open($name, $count) . 'x' . $close($name, $count);

$inputs = [
    // html, body and 255 more elements can be open.
    'div 254' => $nested('div', 254),
    'div 255' => $nested('div', 255),
    'div 256' => $nested('div', 256),
    'div 257' => $nested('div', 257),
    'div 1000' => $nested('div', 1000),
    'b 255' => $nested('b', 255),
    'b 256' => $nested('b', 256),
    'unknown element 256' => $nested('x-y', 256),
    'blockquote 300' => $nested('blockquote', 300),
    'ul li 127' => str_repeat('<ul><li>', 127) . 'x' . str_repeat('</li></ul>', 127),
    'ul li 128' => str_repeat('<ul><li>', 128) . 'x' . str_repeat('</li></ul>', 128),
    'table tr td 85' => str_repeat('<table><tr><td>', 85) . 'x' . str_repeat('</td></tr></table>', 85),
    'table tr td 86' => str_repeat('<table><tr><td>', 86) . 'x' . str_repeat('</td></tr></table>', 86),
    'em not closed 300' => str_repeat('<em>x', 300),
    'html and body written 255' => '<html><body>' . $nested('div', 255) . '</body></html>',
    'html and body written 256' => '<html><body>' . $nested('div', 256) . '</body></html>',
    'head written 256' => '<html><head><title>t</title></head><body>' . $nested('div', 256) . '</body></html>',
    'doctype 256' => '<!DOCTYPE html>' . $nested('div', 256),
    // Nothing after the refused element is read, at any depth.
    'after the limit' => $nested('div', 300) . '<p>after</p>',
    'text in front of the limit' => $open('div', 255) . 'in front<div>deep</div>after' . $close('div', 255) . '<p>later</p>',
    'attributes at the limit' => $open('div', 255) . '<div id="deep" class="c">x</div>after',
    'empty element at the limit' => $open('div', 255) . 'a<br>b',
    'empty element below the limit' => $open('div', 254) . 'a<br>b<img src="i">c',
    'xml empty element at the limit' => $open('div', 255) . 'a<x/>b',
    'script at the limit' => $open('div', 255) . 'a<script>var a = 1;</script>b',
    'script below the limit' => $open('div', 254) . 'a<script>var a = "<div><div>";</script>b',
    // What is no element can be at the limit.
    'comment at the limit' => $open('div', 255) . 'a<!-- c -->b<?pi d>e&amp;&#233;f' . $close('div', 255) . '<p>later</p>',
    'end tags at the limit' => $open('div', 255) . 'a</div></div><div><div>b</div><div>c<div>d',
    // The elements libxml adds count as the others do.
    'body added at the limit' => '<html>' . $open('noframes', 256) . '<div>x</div>',
    'body added below the limit' => '<html>' . $open('noframes', 255) . '<div>x</div>',
    'noframes 258' => '<html>' . $nested('noframes', 258),
    // A document that is wide, not deep, has no limit.
    'p 300' => str_repeat('<p>x', 300),
    'li 300' => '<ul>' . str_repeat('<li>x', 300) . '</ul>',
    'div after div 300' => str_repeat('<div>x</div>', 300),
    'depth 255 twice' => $nested('div', 254) . $nested('div', 255) . $nested('div', 254),
];

$cases = [];
foreach ($inputs as $name => $source) {
    $doc = new DOMDocument('1.0', 'UTF-8');
    $internal = libxml_use_internal_errors(true);
    $doc->loadHTML($source);
    $stopped = false;
    foreach (libxml_get_errors() as $error) {
        if (str_starts_with($error->message, 'Excessive depth in document: 256')) {
            $stopped = true;
        }
    }
    libxml_clear_errors();
    libxml_use_internal_errors($internal);
    $case = ['name' => $name, 'source' => base64_encode($source), 'stopped' => $stopped];
    $doc->formatOutput = false;
    $case['plain'] = base64_encode((string) $doc->saveHTML());
    $doc->formatOutput = true;
    $case['format'] = base64_encode((string) $doc->saveHTML());
    $cases[] = $case;
}

echo json_encode(['libxml' => LIBXML_DOTTED_VERSION, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
