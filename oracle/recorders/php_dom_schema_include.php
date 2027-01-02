<?php
// Schemas that include other schema files, recorded from PHP 8.5.14/libxml 2.9.14 for
// crates/php2rs-compatibility-tools/tests/dom/data/schema_include.json
// (scripts/record.sh dom-include). Each case is a set of schema files, a
// document, what schemaValidate('main.xsd') returned and libxml's errors.

$schema = static fn (string $attributes, string $body): string => "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" $attributes>\n$body\n</xs:schema>";
$a = 'targetNamespace="urn:a" xmlns="urn:a" elementFormDefault="qualified"';
$include = static fn (string $file): string => "<xs:include schemaLocation=\"$file\"/>";
$root = '<xs:element name="r" type="rootType"/>';
$rootType = '<xs:complexType name="rootType"><xs:sequence><xs:element name="n" type="number" maxOccurs="unbounded"/></xs:sequence><xs:attribute name="k" type="number"/></xs:complexType>';
$number = '<xs:simpleType name="number"><xs:restriction base="xs:integer"><xs:maxInclusive value="9"/></xs:restriction></xs:simpleType>';

$sets = [
    'same namespace' => ['main.xsd' => $schema($a, $include('types.xsd').$root), 'types.xsd' => $schema($a, $rootType.$number)],
    'an included file includes' => ['main.xsd' => $schema($a, $include('one.xsd').$root), 'one.xsd' => $schema($a, $include('two.xsd').$rootType), 'two.xsd' => $schema($a, $number)],
    'included twice' => ['main.xsd' => $schema($a, $include('one.xsd').$include('two.xsd').$root), 'one.xsd' => $schema($a, $include('two.xsd').$rootType), 'two.xsd' => $schema($a, $number)],
    'files that include each other' => ['main.xsd' => $schema($a, $include('one.xsd').$root.$number), 'one.xsd' => $schema($a, $include('main.xsd').$rootType)],
    'takes the namespace' => ['main.xsd' => $schema($a, $include('types.xsd').$root), 'types.xsd' => $schema('elementFormDefault="qualified"', $rootType.$number)],
    'takes the namespace over two files' => ['main.xsd' => $schema($a, $include('one.xsd').$root), 'one.xsd' => $schema('elementFormDefault="qualified"', $include('two.xsd').$rootType), 'two.xsd' => $schema('', $number)],
    'own form of the elements' => ['main.xsd' => $schema($a, $include('types.xsd').$root), 'types.xsd' => $schema('targetNamespace="urn:a" xmlns="urn:a"', $rootType.$number)],
    'no namespace' => ['main.xsd' => $schema('', $include('types.xsd').$root), 'types.xsd' => $schema('', $rootType.$number)],
    'after an import' => [
        'main.xsd' => $schema($a, '<xs:import namespace="urn:b" schemaLocation="b.xsd"/>'.$include('types.xsd').$root),
        'types.xsd' => $schema($a.' xmlns:b="urn:b"', '<xs:import namespace="urn:b" schemaLocation="b.xsd"/>'.str_replace('type="number"', 'type="b:number"', $rootType)),
        'b.xsd' => $schema('targetNamespace="urn:b" xmlns="urn:b"', $include('number.xsd')),
        'number.xsd' => $schema('', $number),
    ],
    'one file in two namespaces' => [
        'main.xsd' => $schema($a.' xmlns:b="urn:b"', '<xs:import namespace="urn:b" schemaLocation="b.xsd"/>'.$include('number.xsd').$root.str_replace('name="k" type="number"', 'name="k" type="b:number"', $rootType)),
        'b.xsd' => $schema('targetNamespace="urn:b" xmlns="urn:b"', $include('number.xsd')),
        'number.xsd' => $schema('', $number),
    ],
];
$documents = [];
foreach (['', ' xmlns="urn:a"', ' xmlns="urn:b"'] as $namespace) {
    foreach (['<n>1</n>', '<n>1</n><n>2</n>', '<n>10</n>', '<n xmlns="">1</n>', '<m/>', ''] as $content) {
        foreach (['', ' k="1"', ' k="x"'] as $attribute) {
            $documents[] = "<r$namespace$attribute>$content</r>";
        }
    }
}

$directory = sys_get_temp_dir().'/schema_include';
@mkdir($directory);
chdir($directory);
libxml_use_internal_errors(true);
$cases = [];
foreach ($sets as $name => $files) {
    foreach ($files as $file => $source) {
        file_put_contents($file, $source);
    }
    foreach ($documents as $xml) {
        $document = new DOMDocument();
        $document->loadXML($xml);
        $valid = $document->schemaValidate('main.xsd');
        $cases[] = [$name, $xml, $valid, array_map(static fn (LibXMLError $e): array => [$e->code, trim($e->message)], libxml_get_errors())];
        libxml_clear_errors();
    }
    array_map(unlink(...), array_keys($files));
}
echo json_encode(['schemas' => $sets, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_THROW_ON_ERROR), "\n";
