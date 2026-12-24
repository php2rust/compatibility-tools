<?php
// What IntlTimeZone tells of its rules, and the IntlCalendar getters
// var-dumper's IntlCaster reads, on ICU 78.3 (the php-icu78 service), for
// crates/php2rs-compatibility-tools/tests/intl_format/data/time_zone.json (scripts/record.sh
// intl-format-time-zone).
//
// - zones: per zone and locale, getDisplayName() (standard, long),
//   getRawOffset(), getDSTSavings(), useDaylightTime(). These depend on the
//   day of the recording (`recorded`): the current rules of each zone.
// - in_daylight_time: IntlCalendar::inDaylightTime() after setTime() at
//   fixed instants, per zone.
// - calendars: per zone, the default getters of
//   IntlCalendar::createInstance($zone, 'en'): getType(),
//   getRepeatedWallTimeOption(), getSkippedWallTimeOption(), isLenient(),
//   getTimeZone()->getID(); and of an IntlDateFormatter in the zone:
//   getTimeZone()->getID().
$zones = [
    'UTC', 'Etc/GMT', 'GMT+05:30', 'GMT-03:00', 'America/Los_Angeles', 'America/New_York',
    'America/Sao_Paulo', 'America/Santiago', 'Europe/London', 'Europe/Paris', 'Europe/Moscow',
    'Europe/Dublin', 'Asia/Bangkok', 'Asia/Tokyo', 'Asia/Kolkata', 'Asia/Tehran',
    'Australia/Sydney', 'Australia/Lord_Howe', 'Australia/Brisbane', 'Pacific/Auckland',
    'Pacific/Chatham', 'Africa/Casablanca', 'Africa/Cairo', 'America/Phoenix',
];
$locales = ['en', 'fr', 'de', 'ja'];
$instants = [0, 946684800000, 1215000000000, 1700000000000, 1720000000000, 1735000000000, 1750000000000];
$out = ['recorded' => gmdate('Y-m-d'), 'zones' => [], 'in_daylight_time' => [], 'calendars' => []];
foreach ($zones as $zone) {
    $tz = IntlTimeZone::createTimeZone($zone);
    foreach ($locales as $locale) {
        $out['zones'][] = [
            'zone' => $zone,
            'locale' => $locale,
            'display_name' => $tz->getDisplayName(false, IntlTimeZone::DISPLAY_LONG, $locale),
            'raw_offset' => $tz->getRawOffset(),
            'dst_savings' => $tz->getDSTSavings(),
            'use_daylight_time' => $tz->useDaylightTime(),
        ];
    }
    $cal = IntlCalendar::createInstance($zone, 'en');
    foreach ($instants as $at) {
        $cal->setTime($at);
        $out['in_daylight_time'][] = ['zone' => $zone, 'time' => $at, 'dst' => $cal->inDaylightTime()];
    }
    $cal = IntlCalendar::createInstance($zone, 'en');
    $df = new IntlDateFormatter('en', IntlDateFormatter::FULL, IntlDateFormatter::FULL, $zone);
    $out['calendars'][] = [
        'zone' => $zone,
        'type' => $cal->getType(),
        'repeated_wall_time_option' => $cal->getRepeatedWallTimeOption(),
        'skipped_wall_time_option' => $cal->getSkippedWallTimeOption(),
        'is_lenient' => $cal->isLenient(),
        'time_zone' => $cal->getTimeZone()->getID(),
        'formatter_time_zone' => $df->getTimeZone()->getID(),
    ];
}
echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES), "\n";
