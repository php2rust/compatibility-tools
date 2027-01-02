<?php
// Zone corrections after texts without a time (`+1 hour +05:00`), for
// crates/php2rs-compatibility-tools/tests/date/data/zone_after.json
// (scripts/record.sh date-zone-after). A case is the zone given to the
// constructor (`UTC` is the default zone), the text, and its offset,
// zone name and zone type, and the seconds from now (in tens), or the time of the day
// after a word such as `tomorrow` (`time`); or the message of the exception.

date_default_timezone_set('UTC');

$texts = ['', 'now', 'tomorrow', 'noon', '+1 hour', '-90 minutes', '+2 days', '1 day', '+1 week 2 days', '2026-05-14', '2026-05-14 10:00', '10:00', 'UTC'];
$zones = ['+05:00', '-03:00', '+0530', '+5', '-5', '+10', '+530', '+24', '+25', '+2460', '+05:60', '+05:00:30', '+050030', '+05000', '-3600', '+5:30', '+05:3', ' + 05:00', ' + 5', '+05:00 +1 day', '+05:00 1 day', '+05:00 UTC', '+05:00 +06:00', '+1 day +05:00', '+0200 noon', '+02:00 +3 hours', 'UTC', 'EST', 'Asia/Kolkata', '+0', '-00:00', '+05:00x', '+05x'];

$cases = [];
foreach ([null, 'Asia/Tokyo'] as $given) {
    foreach ($texts as $text) {
        foreach ($zones as $zone) {
            foreach (['', ' '] as $space) {
                if ($text === '' && $space !== '') {
                    continue;
                }
                $case = ['given' => $given, 'text' => $text . $space . $zone];
                try {
                    $date = new DateTimeImmutable($case['text'], $given === null ? null : new DateTimeZone($given));
                    $case += ['offset' => $date->getOffset(), 'name' => $date->getTimezone()->getName(), 'type' => ((array) $date)['timezone_type']];
                    $absolute = $text === 'tomorrow' || $text === 'noon' || str_contains($case['text'], '10:00') || str_contains($zone, 'noon') || str_starts_with($text, '2026');
                    $case += $absolute ? ['time' => $date->format('H:i:s')] : ['seconds' => 10 * (int) floor(($date->getTimestamp() - time() + 5) / 10)];
                } catch (Exception $e) {
                    $case['message'] = $e->getMessage();
                }
                $cases[] = $case;
            }
        }
    }
}
// An identifier after another zone, in an hour that occurs twice: the DST
// flag of the first zone chooses the time.
foreach (['2016-11-06T01:30:00', '2016-11-06 01:30:00', '2016-11-06T01:30:00.5', '2016-07-06T01:30:00'] as $text) {
    foreach (['-05:00', '-04:00', '+09:00', 'Z', ' UTC', ' EST', ' EDT', ''] as $zone) {
        foreach (['America/New_York', 'Europe/Paris', 'EST'] as $second) {
            $case = ['given' => null, 'text' => "$text$zone $second"];
            try {
                $date = new DateTimeImmutable($case['text']);
                $case += ['offset' => $date->getOffset(), 'name' => $date->getTimezone()->getName(), 'type' => ((array) $date)['timezone_type'], 'time' => $date->format('H:i:s')];
            } catch (Exception $e) {
                $case['message'] = $e->getMessage();
            }
            $cases[] = $case;
        }
    }
}
echo "[\n", implode(",\n", array_map(static fn (array $case): string => json_encode($case, JSON_THROW_ON_ERROR | JSON_UNESCAPED_SLASHES), $cases)), "\n]\n";
