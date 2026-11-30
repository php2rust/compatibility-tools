<?php
// PHP 8.4.27/libxml vectors for XML Schema's name-character pattern escape.
$patterns = ['\c', '[\c]+'];
$inputs = array_map('chr', range(32, 126));
array_push($inputs, "é", "\u{203F}", "\u{10000}", "\u{200C}", "\u{00B7}", "\u{F900}");
libxml_use_internal_errors(true);
$cases = [];
foreach ($patterns as $pattern) {
    $schema = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="r"><xs:simpleType><xs:restriction base="xs:string"><xs:pattern value="' . $pattern . '"/></xs:restriction></xs:simpleType></xs:element></xs:schema>';
    foreach ($inputs as $input) {
        $xml = '<r>' . htmlspecialchars($input, ENT_QUOTES | ENT_XML1, 'UTF-8') . '</r>';
        libxml_clear_errors();
        $doc = new DOMDocument();
        $doc->loadXML($xml);
        $valid = $doc->schemaValidateSource($schema);
        $errors = [];
        foreach (libxml_get_errors() as $error) { $errors[] = [$error->code, trim($error->message)]; }
        $cases[] = ['pattern' => $pattern, 'schema' => $schema, 'input' => $input, 'xml' => $xml, 'valid' => $valid, 'errors' => $errors];
    }
}
echo json_encode(['cases' => $cases], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
