<?php
// PHP 8.4.27 / libxml vectors for XML Schema token whitespace and enumeration.
$schema = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="r"><xs:simpleType><xs:restriction base="xs:token"><xs:enumeration value="hello world"/></xs:restriction></xs:simpleType></xs:element></xs:schema>';
$inputs = [
    '<r>hello world</r>',
    '<r> hello   world </r>',
    "<r>hello\t\nworld</r>",
    '<r>hello&#xA0;world</r>',
    '<r>other</r>',
    '<r></r>',
];
libxml_use_internal_errors(true);
$cases = [];
foreach ($inputs as $xml) {
    libxml_clear_errors();
    $doc = new DOMDocument();
    $doc->loadXML($xml);
    $valid = $doc->schemaValidateSource($schema);
    $errors = [];
    foreach (libxml_get_errors() as $error) {
        $errors[] = [$error->code, trim($error->message)];
    }
    $cases[] = ['xml' => $xml, 'valid' => $valid, 'errors' => $errors];
}
$nbspSchema = str_replace('value="hello world"', 'value="hello&#xA0;world"', $schema);
foreach (['<r>hello&#xA0;world</r>', '<r>hello world</r>'] as $xml) {
    libxml_clear_errors();
    $doc = new DOMDocument();
    $doc->loadXML($xml);
    $valid = $doc->schemaValidateSource($nbspSchema);
    $errors = [];
    foreach (libxml_get_errors() as $error) {
        $errors[] = [$error->code, trim($error->message)];
    }
    $cases[] = ['schema' => $nbspSchema, 'xml' => $xml, 'valid' => $valid, 'errors' => $errors];
}
echo json_encode(['schema' => $schema, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
