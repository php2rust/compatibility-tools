<?php
// Empty complexContent extensions, recorded from PHP 8.4.27/libxml.
$schema = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:complexType name="base"><xs:sequence><xs:element name="child" type="xs:string"/></xs:sequence><xs:attribute name="id" type="xs:string" use="required"/></xs:complexType><xs:complexType name="derived"><xs:complexContent><xs:extension base="base"/></xs:complexContent></xs:complexType><xs:complexType name="twice"><xs:complexContent><xs:extension base="derived"/></xs:complexContent></xs:complexType><xs:element name="r" type="twice"/></xs:schema>';
$inputs = ['<r id="x"><child>ok</child></r>', '<r><child>ok</child></r>', '<r id="x"/>', '<r id="x"><child>ok</child><other/></r>'];
libxml_use_internal_errors(true);
$cases = [];
foreach ($inputs as $xml) {
    libxml_clear_errors();
    $doc = new DOMDocument();
    $doc->loadXML($xml);
    $valid = $doc->schemaValidateSource($schema);
    $errors = [];
    foreach (libxml_get_errors() as $error) { $errors[] = [$error->code, trim($error->message)]; }
    $cases[] = ['xml' => $xml, 'valid' => $valid, 'errors' => $errors];
}
echo json_encode(['schema' => $schema, 'cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
