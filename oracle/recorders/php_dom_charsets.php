<?php
// The charsets with one byte per character that DOMDocument::loadXML() reads
// through iconv (glibc 2.36's; PHP 8.4.27 with Debian's libxml 2.9.14). For a
// name iconv does not know, that libxml asks ICU 72.
//
// Output: crates/php2rs-compatibility-tools/tests/dom/data/charsets.json
// (scripts/record.sh dom-charsets, which also writes data/dom/charsets.tsv).
//
// `tables`: [names, the characters of the bytes 0x80 to 0xFF (hex; "-":
// none; "5b4+e9.f2": U+05B4, which iconv puts together with the character
// of a byte 0xE9 or 0xF2 before it)].
// `other`: the names iconv and libxml know that are not in `tables`: more
// than one byte per character, or not ASCII below 0x80.
// `icu`: the names ICU knows.
// `documents`: [encoding, a text's bytes (base64), the text (null: not
// loaded), $doc->encoding, the errors (level, code, message, line, column)].

ini_set('display_errors', 'stderr');
libxml_use_internal_errors(true);

// The names libxml has itself (xmlParseCharEncoding()), and its aliases.
const LIBXML = [
    'ISO-LATIN-1', 'ISO LATIN 1', 'ISO-LATIN-2', 'ISO LATIN 2', 'ISO-10646-UCS-2', 'ISO-10646-UCS-4', 'UCS-2', 'UCS2',
    'UCS-4', 'UCS4', 'UTF-16', 'UTF16', 'UTF-16LE', 'UTF-16BE', 'UTF-8', 'UTF8', 'HTML', 'EBCDIC', 'EUC-JP', 'SHIFT_JIS',
    'ISO-2022-JP', 'ASCII', 'US-ASCII',
];

function load(string $name, string $bytes): array
{
    libxml_clear_errors();
    $doc = new DOMDocument();
    $loaded = $doc->loadXML('<?xml version="1.0" encoding="'.$name.'"?><a>'.$bytes.'</a>');
    $errors = array_map(static fn (LibXMLError $e): array => [$e->level, $e->code, trim($e->message), $e->line, $e->column], libxml_get_errors());

    return [$name, base64_encode($bytes), $loaded ? $doc->documentElement->textContent : null, $doc->encoding, $errors];
}

/** The column of the characters, or null for another kind of charset. */
function table(string $name): ?string
{
    $ascii = implode('', array_map(chr(...), range(0x20, 0x7E)));
    if (@iconv($name, 'UTF-8', $ascii) !== $ascii) {
        return null;
    }
    $chars = $joined = [];
    foreach (range(0x80, 0xFF) as $byte) {
        $text = @iconv($name, 'UTF-8', chr($byte));
        $chars[$byte] = false !== $text && 1 === mb_strlen($text, 'UTF-8') ? $text : null;
    }
    foreach (range(0x20, 0xFF) as $first) {
        foreach (range(0x80, 0xFF) as $second) {
            $text = @iconv($name, 'UTF-8', chr($first).chr($second));
            if (false === $text) {
                continue;
            }
            $start = $first < 0x80 ? chr($first) : $chars[$first];
            if (null === $start) {
                return null;
            }
            if ($text !== $start.$chars[$second]) {
                $joined[$second][] = dechex($first);
            }
        }
    }

    if (!array_filter($chars)) {
        return null;
    }

    return implode(' ', array_map(static fn (?string $c, int $byte): string => match (true) {
        null === $c => '-',
        default => dechex(mb_ord($c, 'UTF-8')).(isset($joined[$byte]) ? '+'.implode('.', $joined[$byte]) : ''),
    }, $chars, array_keys($chars)));
}

$names = preg_split('/\s+/', str_replace('//', '', (string) shell_exec('iconv -l')), -1, PREG_SPLIT_NO_EMPTY);
$tables = $other = [];
$icu = [];
foreach (UConverter::getAvailable() as $converter) {
    array_push($icu, ...(UConverter::getAliases($converter) ?: [$converter]));
}
foreach (array_unique(array_merge($names, LIBXML)) as $name) {
    $row = table($name);
    if (null === $row && str_starts_with($name, 'ISO-LATIN-')) {
        $row = table('ISO-8859-'.substr($name, 10));
    }
    if (null === $row) {
        $other[] = $name;
        continue;
    }
    $tables[$row][] = $name;
}
$out = ['tables' => [], 'other' => $other, 'icu' => $icu, 'documents' => []];
foreach ($tables as $row => $names) {
    $out['tables'][] = [$names, (string) $row];
    foreach ($names as $i => $name) {
        if (!preg_match('/^[A-Za-z][A-Za-z0-9._-]*$/D', $name)) {
            continue;
        }
        $bytes = '';
        foreach (explode(' ', (string) $row) as $at => $char) {
            $bytes .= '-' === $char || str_contains($char, '+') ? '' : chr(0x80 + $at);
        }
        $out['documents'][] = load(0 === $i ? strtolower($name) : $name, 0 === $i ? $bytes : substr($bytes, 0, 9));
    }
}
$out['documents'][] = load('windows-1255', "a\xC4 \xE7\xC4");
foreach (['FOO', 'koi', 'xcp1252', 'x-user-defined', 'ISO-8859-12', 'windows-1259', 'utf-9'] as $name) {
    $out['documents'][] = load($name, 'abc');
    $out['documents'][] = load($name, "a\xE9c");
}
echo json_encode($out, JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
