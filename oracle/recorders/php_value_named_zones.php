<?php
// Named time zones in php-value's DateTimeImmutable, for
// crates/php2rs-compatibility-tools/tests/value/data/named_zones.json
// (scripts/record.sh value-named-zones):
// - construct: new DateTimeImmutable($local, new DateTimeZone($zone)),
//   local times in and around DST gaps and folds;
// - set_timezone: (new DateTimeImmutable("@$ts"))->setTimezone($zone);
// - default: date_default_timezone_set($zone), then the constructor and
//   createFromFormat() without a zone;
// - default_set: what date_default_timezone_set() returns and what
//   date_default_timezone_get() then gives.
// Each date is [format(FORMAT), timezone_type].

error_reporting(E_ALL);

const FORMAT = 'Y-m-d H:i:s.u P O T e Z U';

$zones = [
    'Europe/Berlin', 'America/Vancouver', 'America/New_York', 'Australia/Lord_Howe', 'Asia/Kolkata',
    'America/Sao_Paulo', 'Pacific/Chatham', 'Africa/Casablanca', 'europe/paris', 'UTC',
];
$locals = [
    '2010-04-05 10:10:10', '2009-08-01 00:00:00', '2009-11-01 00:00:00', '1970-01-01 00:00:00',
    '1900-01-01 00:00:00', '2100-07-01 12:00:00', '2021-03-28 02:30:00', '2021-10-31 02:30:00',
    '2021-03-14 02:30:00', '2021-11-07 01:30:00', '2021-10-03 02:15:00', '2021-04-04 01:45:00',
    '2016-01-01 15:58:59.123456',
];
$timestamps = [
    0, 1270487410, 1616894999, 1616895000, 1635641999, 1635642000, 1635645600, -2208988800,
    4102444800, -86400 * 365 * 100,
];

function shown(DateTimeInterface $d): array
{
    return [$d->format(FORMAT), ((array) $d)['timezone_type']];
}

date_default_timezone_set('UTC');

$construct = [];
foreach ($zones as $zone) {
    foreach ($locals as $local) {
        $construct[] = [$zone, $local, shown(new DateTimeImmutable($local, new DateTimeZone($zone)))];
    }
}

$setTimezone = [];
foreach ($zones as $zone) {
    foreach ($timestamps as $ts) {
        $setTimezone[] = [$zone, $ts, shown((new DateTimeImmutable("@$ts"))->setTimezone(new DateTimeZone($zone)))];
    }
}

$default = [];
foreach ($zones as $zone) {
    date_default_timezone_set($zone);
    foreach ($locals as $local) {
        $date = substr($local, 0, 10);
        $fromFormat = DateTimeImmutable::createFromFormat('Y-m-d H:i:s', substr($local, 0, 19));
        $default[] = [
            $zone,
            $local,
            shown(new DateTimeImmutable($local)),
            shown(DateTimeImmutable::createFromFormat('!Y-m-d', $date)),
            false === $fromFormat ? null : shown($fromFormat),
        ];
    }
}
date_default_timezone_set('UTC');

$defaultSet = [];
foreach (['Europe/Berlin', 'europe/berlin', 'UTC', 'America/Vancouver', 'Etc/Unknown', '+02:00', 'Nowhere/City', '', 'Europe/Berlin ', 'GMT'] as $name) {
    date_default_timezone_set('UTC');
    $set = @date_default_timezone_set($name);
    $defaultSet[] = [$name, $set, date_default_timezone_get()];
}
date_default_timezone_set('UTC');

echo json_encode([
    'format' => FORMAT,
    'construct' => $construct,
    'set_timezone' => $setTimezone,
    'default' => $default,
    'default_set' => $defaultSet,
], JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR), "\n";
