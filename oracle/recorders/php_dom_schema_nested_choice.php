<?php
// PHP 8.4.27 / libxml vectors for repeated choices with nested choices.
$schema = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="r"><xs:complexType><xs:choice minOccurs="0" maxOccurs="unbounded"><xs:element name="a"/><xs:choice minOccurs="0"><xs:element name="b"/><xs:element name="c"/></xs:choice><xs:element name="d"/></xs:choice></xs:complexType></xs:element></xs:schema>';
$xmls=['<r/>','<r><a/></r>','<r><b/><c/><a/><d/></r>','<r><a/><a/><b/><b/></r>','<r><x/></r>','<r><b/><x/></r>','<r><c/><a/><x/></r>'];
libxml_use_internal_errors(true); $cases=[];
foreach ($xmls as $xml) {
    libxml_clear_errors(); $doc = new DOMDocument(); $doc->loadXML($xml);
    $valid = $doc->schemaValidateSource($schema); $errors = [];
    foreach (libxml_get_errors() as $e) { $errors[] = [$e->code, trim($e->message)]; }
    $cases[] = ['schema'=>$schema, 'xml'=>$xml, 'valid'=>$valid, 'errors'=>$errors];
}
echo json_encode(['cases'=>$cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
