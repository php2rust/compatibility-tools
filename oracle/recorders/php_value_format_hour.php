<?php
// PHP 8.4.27 DateTime and DateTimeImmutable hour formatting.
$cases = [];
for ($hour = 0; $hour < 24; ++$hour) {
    $text = sprintf('2010-01-01 %02d:11:12', $hour);
    $zone = new DateTimeZone('UTC');
    $mutable = new DateTime($text, $zone);
    $immutable = new DateTimeImmutable($text, $zone);
    $cases[] = [$hour, $mutable->format('G H \\G'), $immutable->format('G H \\G')];
}
echo json_encode($cases, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
