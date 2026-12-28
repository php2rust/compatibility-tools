<?php
// What a <meta charset> makes DOMDocument::loadHTML() read each byte from
// 0x80 on as (PHP 8.4.27, libxml 2.9.14, which leaves most charsets to
// iconv): the text of "a", the byte and "b" after it, or null where libxml
// reports XML_I18N_CONV_FAILED; and the text of a few words.
//
// Output: crates/php2rs-compatibility-tools/tests/dom_html/data/encodings.json
// (scripts/record.sh dom-html-encodings); strings are base64.

const XML_I18N_CONV_FAILED = 6003;

$labels = [
    'utf-8', 'iso-8859-1', 'latin1', 'us-ascii', 'iso-8859-2', 'iso-8859-3', 'iso-8859-4', 'iso-8859-5',
    'iso-8859-6', 'iso-8859-7', 'iso-8859-8', 'iso-8859-9', 'iso-8859-10', 'iso-8859-11', 'iso-8859-13',
    'iso-8859-14', 'iso-8859-15', 'iso-8859-16', 'ibm866', 'koi8-r', 'koi8-u', 'macintosh', 'tis-620',
    'windows-874', 'windows-1250', 'windows-1251', 'windows-1252', 'x-cp1252', 'windows-1253', 'windows-1254',
    'windows-1255', 'windows-1256', 'windows-1257', 'x-mac-cyrillic', 'gb2312', 'gb18030', 'shift_jis',
    'windows-31j', 'iso-2022-jp', 'visual',
];
$words = [
    ['windows-1251', "\xCF\xF0\xE8\xE2\xE5\xF2"],
    [' Shift_JIS ', "\x93\xFA\x96\x7B\x8C\xEA \xB1\xB2"],
    ['EUC-JP', "\xC6\xFC\xCB\xDC\xB8\xEC"],
    ['iso-2022-jp', "\x1B\$BF|K\\8l\x1B(B."],
    ['gb2312', "\xD6\xD0\xCE\xC4 \xA1\xA4\xA1\xAA"],
    ['gbk', "\xD6\xD0\xCE\xC4 \x81\x40"],
    ['gb18030', "\xD6\xD0\xCE\xC4 \x81\x30\x84\x36"],
    ['big5', "\xA4\xA4\xA4\xE5"],
    ['euc-kr', "\xC7\xD1\xB1\xB9\xBE\xEE"],
    ['windows-949', "\xC7\xD1 \x81\x41"],
];

/** @return array{encoding: string|null, text: string|null} */
function load(string $charset, string $bytes): array
{
    libxml_clear_errors();
    $doc = new DOMDocument();
    $doc->loadHTML('<?xml encoding="UTF-8"><meta charset="'.$charset.'"><p>'.$bytes.'</p>');
    $codes = array_map(static fn (LibXMLError $error): int => $error->code, libxml_get_errors());
    $text = $doc->getElementsByTagName('p')->item(0)?->textContent;

    return [
        'encoding' => $doc->encoding,
        'text' => in_array(XML_I18N_CONV_FAILED, $codes, true) ? null : base64_encode((string) $text),
    ];
}

libxml_use_internal_errors(true);
$out = ['bytes' => [], 'words' => []];
foreach ($labels as $label) {
    $texts = [];
    for ($byte = 0x80; $byte <= 0xFF; ++$byte) {
        $texts[] = load($label, 'a'.chr($byte).'b')['text'];
    }
    $out['bytes'][$label] = $texts;
}
foreach ($words as [$charset, $bytes]) {
    $out['words'][] = ['charset' => $charset, 'bytes' => base64_encode($bytes)] + load($charset, $bytes);
}
echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
