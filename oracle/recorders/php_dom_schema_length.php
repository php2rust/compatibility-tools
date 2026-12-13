<?php
// PHP 8.4.27 / libxml vectors for the minLength and maxLength facets on xs:string and xs:token.
$prefix = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="r">';
$suffix = '</xs:element></xs:schema>';
$restriction = fn (string $base, string $facets) => $prefix . '<xs:simpleType><xs:restriction base="xs:' . $base . '">' . $facets . '</xs:restriction></xs:simpleType>' . $suffix;
$schemas = [
    'string-min' => $restriction('string', '<xs:minLength value="1"/>'),
    'string-max' => $restriction('string', '<xs:maxLength value="3"/>'),
    'string-range' => $restriction('string', '<xs:minLength value="2"/><xs:maxLength value="+03"/>'),
    'token-min' => $restriction('token', '<xs:minLength value="2"/>'),
    'token-max' => $restriction('token', '<xs:maxLength value="3"/>'),
];
$values = ['', 'a', 'ab', 'abc', 'abcd', ' a ', '  ', " a\tb ", 'a  b', 'é', 'éé', 'éééé', '😀', '😀😀😀😀', "a\nb"];
libxml_use_internal_errors(true);
$cases = [];
foreach ($schemas as $schema) {
    foreach ($values as $value) {
        $xml = '<r>' . htmlspecialchars($value, ENT_QUOTES | ENT_XML1, 'UTF-8') . '</r>';
        libxml_clear_errors(); $doc = new DOMDocument(); $doc->loadXML($xml);
        $valid = $doc->schemaValidateSource($schema); $errors = [];
        foreach (libxml_get_errors() as $e) { $errors[] = [$e->code, trim($e->message)]; }
        $cases[] = ['schema' => $schema, 'xml' => $xml, 'valid' => $valid, 'errors' => $errors];
    }
}
echo json_encode(['cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
