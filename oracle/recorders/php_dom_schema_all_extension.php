<?php
// xs:all and complexContent extensions that add particles or attributes,
// recorded from PHP 8.4.27/libxml for
// crates/php2rs-compatibility-tools/tests/dom/data/schema_all_extension.json
// (scripts/record.sh dom-all-extension). Each case is a schema, a document,
// what schemaValidateSource() returned and libxml's errors.

$schema = static fn (string $body): string => '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">'.$body.'</xs:schema>';
$root = static fn (string $type): string => $schema('<xs:element name="r"><xs:complexType>'.$type.'</xs:complexType></xs:element>');
$extended = static fn (string $base, string $extension): string => $schema('<xs:complexType name="base">'.$base.'</xs:complexType><xs:complexType name="derived"><xs:complexContent><xs:extension base="base">'.$extension.'</xs:extension></xs:complexContent></xs:complexType><xs:element name="r" type="derived"/>');
$any = static fn (string $extension): string => $schema('<xs:element name="known" type="xs:integer"/><xs:complexType name="derived"><xs:complexContent><xs:extension base="xs:anyType">'.$extension.'</xs:extension></xs:complexContent></xs:complexType><xs:element name="r" type="derived"/>');
$el = static fn (string $name, string $more = ''): string => '<xs:element name="'.$name.'" type="xs:string"'.$more.'/>';
$key = '<xs:attribute name="key" type="xs:string" use="required"/>';
$id = '<xs:attribute name="id" type="xs:string" use="required"/>';
$opt = ' minOccurs="0"';

// Every sequence of up to three children of a, b, c and an unknown x.
$children = [''];
$level = [''];
for ($n = 0; $n < 3; ++$n) {
    $next = [];
    foreach ($level as $before) {
        foreach (['a', 'b', 'c', 'x'] as $name) {
            $next[] = $before."<$name/>";
        }
    }
    $children = array_merge($children, $next);
    $level = $next;
}

$cases = [];
$alls = [
    $root('<xs:all>'.$el('a').$el('b').$el('c').'</xs:all>'),
    $root('<xs:all>'.$el('a', $opt).$el('b', $opt).'</xs:all>'),
    $root('<xs:all>'.$el('a', $opt).$el('b').$el('c', $opt).'</xs:all>'),
    $root('<xs:all minOccurs="0">'.$el('a').$el('b').'</xs:all>'),
    $root('<xs:all>'.$el('b', ' maxOccurs="1"').'</xs:all>'),
    $extended('<xs:all>'.$el('a').$el('b', $opt).'</xs:all>', $key),
    $extended('', '<xs:all>'.$el('a').$el('b', $opt).'</xs:all>'),
];
foreach ($alls as $s) {
    foreach ($children as $content) {
        $cases[] = [$s, "<r>$content</r>"];
        $cases[] = [$s, "<r key=\"k\">$content</r>"];
    }
}
$sequences = [
    $extended('<xs:sequence>'.$el('a').'</xs:sequence>', '<xs:sequence>'.$el('b').'</xs:sequence>'),
    $extended('<xs:sequence>'.$el('a', $opt).'</xs:sequence>', '<xs:sequence>'.$el('b', $opt).$el('c').'</xs:sequence>'),
    $extended('<xs:sequence>'.$el('a').'</xs:sequence>', '<xs:choice>'.$el('b').$el('c').'</xs:choice>'),
    $extended('<xs:choice>'.$el('a').$el('b').'</xs:choice>', '<xs:sequence>'.$el('c', ' maxOccurs="unbounded"').'</xs:sequence>'),
    $extended('<xs:sequence>'.$el('a', $opt.' maxOccurs="unbounded"').'</xs:sequence>', '<xs:sequence>'.$el('b').'</xs:sequence>'),
    $extended('', '<xs:sequence>'.$el('a').$el('b').'</xs:sequence>'),
    $extended('<xs:sequence>'.$el('a').'</xs:sequence>', $key),
];
foreach ($sequences as $s) {
    foreach ($children as $content) {
        $cases[] = [$s, "<r>$content</r>"];
    }
}
$attributes = [
    $extended($id, $key),
    $extended($id.'<xs:attribute name="n" type="xs:integer"/>', $key.'<xs:attribute name="m" type="xs:boolean"/>'),
    $extended('<xs:sequence>'.$el('a').'</xs:sequence>'.$id, '<xs:sequence>'.$el('b').'</xs:sequence>'.$key),
    $extended($id.'<xs:anyAttribute processContents="lax"/>', $key),
    $extended($id, $key.'<xs:anyAttribute processContents="lax"/>'),
    $any($key),
    $any(''),
];
foreach ($attributes as $s) {
    foreach (['', ' id="1"', ' key="1"', ' id="1" key="2"', ' key="2" id="1"', ' id="1" key="2" n="x" m="y"', ' id="1" key="2" other="z"', ' other="z"'] as $given) {
        foreach (['', 'text', '<a/>', '<a/><b/>', '<known>1</known>', '<known>no</known>', 'text<x y="1"><z/></x>more'] as $content) {
            $cases[] = [$s, "<r$given>$content</r>"];
        }
    }
}

libxml_use_internal_errors(true);
$schemas = [];
$out = [];
foreach ($cases as [$source, $xml]) {
    $index = array_search($source, $schemas, true);
    if (false === $index) {
        $index = \count($schemas);
        $schemas[] = $source;
    }
    libxml_clear_errors();
    $doc = new DOMDocument();
    $doc->loadXML($xml);
    $valid = $doc->schemaValidateSource($source);
    $errors = [];
    foreach (libxml_get_errors() as $error) {
        $errors[] = [$error->code, trim($error->message)];
    }
    $out[] = [$index, $xml, $valid, $errors];
}
echo json_encode(['schemas' => $schemas, 'cases' => $out], JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
