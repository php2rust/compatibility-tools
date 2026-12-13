<?php
// PHP 8.4.27 / libxml vectors for xs:integer lexical, enum and min/maxInclusive values.
$prefix = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="r">';
$suffix = '</xs:element></xs:schema>';
$schemas = [
    'plain' => $prefix . '<xs:simpleType><xs:restriction base="xs:integer"/></xs:simpleType>' . $suffix,
    'enum' => $prefix . '<xs:simpleType><xs:restriction base="xs:integer"><xs:enumeration value="-0"/><xs:enumeration value="+1"/><xs:enumeration value="-3"/></xs:restriction></xs:simpleType>' . $suffix,
    'min' => $prefix . '<xs:simpleType><xs:restriction base="xs:integer"><xs:minInclusive value="0"/></xs:restriction></xs:simpleType>' . $suffix,
    'range' => $prefix . '<xs:simpleType><xs:restriction base="xs:integer"><xs:minInclusive value="-3"/><xs:maxInclusive value="+0012"/></xs:restriction></xs:simpleType>' . $suffix,
];
$values = ['0', '-0', '+0', '000', '-000', '+001', '1', '-1', '-003', '3', ' 42 ', '', '+', '1.0', '1e2', '1 2', '999999999999999999', '9999999999999999999', '99999999999999999999', '999999999999999999999', '999999999999999999999999999999', '00000000000000000000000000000000000000000000000001', '99999999999999999999999999999999999999999999999999', '-99999999999999999999999999999999999999999999999999'];
foreach (range(21, 31) as $digits) { $values[] = str_repeat('9', $digits); $values[] = '-' . str_repeat('9', $digits); }
libxml_use_internal_errors(true);
$cases=[];
foreach ($schemas as $schema) {
    foreach ($values as $value) {
        $xml = '<r>' . htmlspecialchars($value, ENT_QUOTES | ENT_XML1, 'UTF-8') . '</r>';
        libxml_clear_errors(); $doc = new DOMDocument(); $doc->loadXML($xml);
        $valid = $doc->schemaValidateSource($schema); $errors = [];
        foreach (libxml_get_errors() as $e) { $errors[] = [$e->code, trim($e->message)]; }
        $cases[] = ['schema'=>$schema, 'xml'=>$xml, 'valid'=>$valid, 'errors'=>$errors];
    }
}
echo json_encode(['cases'=>$cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
