<?php
// PHP 8.5.14 / libxml 2.9.14 vectors for xs:nonNegativeInteger lexical, enum and min/maxInclusive values, of elements and attributes.
$prefix = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="r">';
$suffix = '</xs:element></xs:schema>';
$schemas = [
    'plain' => $prefix . '<xs:simpleType><xs:restriction base="xs:nonNegativeInteger"/></xs:simpleType>' . $suffix,
    'enum' => $prefix . '<xs:simpleType><xs:restriction base="xs:nonNegativeInteger"><xs:enumeration value="-0"/><xs:enumeration value="+1"/><xs:enumeration value="003"/></xs:restriction></xs:simpleType>' . $suffix,
    'min' => $prefix . '<xs:simpleType><xs:restriction base="xs:nonNegativeInteger"><xs:minInclusive value="0"/></xs:restriction></xs:simpleType>' . $suffix,
    'range' => $prefix . '<xs:simpleType><xs:restriction base="xs:nonNegativeInteger"><xs:minInclusive value="2"/><xs:maxInclusive value="+0012"/></xs:restriction></xs:simpleType>' . $suffix,
    'attribute' => $prefix . '<xs:complexType><xs:attribute name="a" type="xs:nonNegativeInteger"/></xs:complexType>' . $suffix,
    'attribute enum' => $prefix . '<xs:complexType><xs:attribute name="a"><xs:simpleType><xs:restriction base="xs:nonNegativeInteger"><xs:enumeration value="42"/></xs:restriction></xs:simpleType></xs:attribute></xs:complexType>' . $suffix,
];
$values = ['0', '-0', '+0', '000', '-000', '+001', '1', '-1', '-003', '3', ' 42 ', '', '+', '1.0', '1e2', '1 2', '2147483647', '999999999999999999999999', '9999999999999999999999999', '-999999999999999999999999', '+2147483647', '02147483647', '2147483648', '-2147483648', '-02147483648', '-2147483649', '4294967296', '9999999999', '999999999999999999', '00000000000000000000000000000000000000000000000001', '00000000000000000000000000000002147483648', '99999999999999999999999999999999999999999999999999'];
libxml_use_internal_errors(true);
$cases=[];
foreach ($schemas as $name => $schema) {
    foreach ($values as $value) {
        $text = htmlspecialchars($value, ENT_QUOTES | ENT_XML1, 'UTF-8');
        $xml = str_starts_with($name, 'attribute') ? '<r a="' . $text . '"/>' : '<r>' . $text . '</r>';
        libxml_clear_errors(); $doc = new DOMDocument(); $doc->loadXML($xml);
        $valid = $doc->schemaValidateSource($schema); $errors = [];
        foreach (libxml_get_errors() as $e) { $errors[] = [$e->code, trim($e->message)]; }
        $cases[] = ['schema'=>$schema, 'xml'=>$xml, 'valid'=>$valid, 'errors'=>$errors];
    }
}
echo json_encode(['cases'=>$cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
