<?php
// PHP 8.4.27 / libxml vectors for xs:boolean lexical and enum values.
$prefix = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="r">';
$suffix = '</xs:element></xs:schema>';
$schemas = [
    $prefix . '<xs:simpleType><xs:restriction base="xs:boolean"/></xs:simpleType>' . $suffix,
    $prefix . '<xs:simpleType><xs:restriction base="xs:boolean"><xs:enumeration value="true"/></xs:restriction></xs:simpleType>' . $suffix,
    $prefix . '<xs:simpleType><xs:restriction base="xs:boolean"><xs:enumeration value="0"/></xs:restriction></xs:simpleType>' . $suffix,
];
$values = ['true', 'false', '1', '0', ' true ', "\t0\n", '', 'True', 'FALSE', '+1', '01', '1.0', 'yes', 'true false'];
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
