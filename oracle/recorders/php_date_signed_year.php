<?php
// ISO dates whose year has a sign and four or more digits
// (`+99999999-07-01 09:00`), for
// crates/php2rs-compatibility-tools/tests/date/data/signed_year.json
// (scripts/record.sh date-signed-year). A case is the text and the date in
// UTC, or the message of the exception.

date_default_timezone_set('UTC');

$years = ['+2026', '-2026', '+0044', '-0044', '+0000', '-0000', '+12345', '-12345', '+99999999', '+292277026596', '-292277022657', '+123', '-1'];
$rests = ['-07-01', '-07-01 09:00', '-02-30', '-12-31 24:00', '-07-01T10:00:00Z', '-07-01T10:00:00.5+02:00', '-07-01 +1 day', '-00-00'];
$texts = ['10:00 +12345-07-01', '2020-01-01 +12345-07-01', '+12345-07-01 2020-01-01', '+12345-07-01 -12345-07-01', '+ 12345-07-01'];
foreach ($years as $year) {
    foreach ($rests as $rest) {
        $texts[] = $year.$rest;
    }
}

$cases = [];
foreach ($texts as $text) {
    try {
        $cases[] = ['text' => $text, 'date' => (new DateTimeImmutable($text))->format('Y-m-d H:i:s.v P')];
    } catch (Exception $e) {
        $cases[] = ['text' => $text, 'message' => $e->getMessage()];
    }
}
echo "[\n", implode(",\n", array_map(static fn (array $case): string => json_encode($case, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), $cases)), "\n]\n";
