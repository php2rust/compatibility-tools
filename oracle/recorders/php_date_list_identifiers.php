<?php
// What DateTimeZone::listIdentifiers() answers on PHP 8.4.27's bundled
// timezone database, for crates/php2rs-compatibility-tools/tests/date/data/list_identifiers.json
// (scripts/record.sh date-list-identifiers), which also writes the
// crate's data/timezonedb.tsv from it:
//
// - version: timezone_version_get();
// - all_with_bc: listIdentifiers(ALL_WITH_BC), the whole index;
// - groups: listIdentifiers($group) for each group bit, ALL, and masks
//   that mix bits (with ALL_WITH_BC's and PER_COUNTRY's bits too);
// - countries: listIdentifiers(PER_COUNTRY, $code) for every two-letter
//   upper-case code that has zones;
// - country_codes: answers (or the ValueError) for other codes;
// - locations: (new DateTimeZone($id))->getLocation() for every identifier
//   of all_with_bc (country_code, latitude, longitude, comments).
//
// Exceptions are written as {"class", "message"}.

function thrown(Throwable $e): array
{
    return ['class' => $e::class, 'message' => $e->getMessage()];
}

function attempt(callable $f): mixed
{
    try {
        return $f();
    } catch (Throwable $e) {
        return thrown($e);
    }
}

$groups = [];
$masks = [0, 1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2047, 4095, 2048, 4096 + 1, 2049, 3, 6, 1025, 1536, 2046, 4094, 4096 | 2047, 8191, 8192, 8193, -1, -2, -4096, PHP_INT_MAX, PHP_INT_MIN];
foreach ($masks as $mask) {
    $groups[] = ['group' => $mask, 'ids' => attempt(fn () => DateTimeZone::listIdentifiers($mask))];
}

$countries = [];
foreach (range('A', 'Z') as $a) {
    foreach (range('A', 'Z') as $b) {
        $ids = DateTimeZone::listIdentifiers(DateTimeZone::PER_COUNTRY, $a.$b);
        if ($ids) {
            $countries[$a.$b] = $ids;
        }
    }
}

$codes = [];
foreach ([null, '', 'F', 'fr', 'Fr', 'FRA', 'ZZ', 'AA', 'F1', '12', ' F', "F\0", 'É', 'FR '] as $code) {
    $codes[] = ['code' => $code, 'ids' => attempt(fn () => DateTimeZone::listIdentifiers(DateTimeZone::PER_COUNTRY, $code))];
}
// A country code with another group is not used.
$codes[] = ['code' => 'FR', 'group' => DateTimeZone::EUROPE, 'ids' => DateTimeZone::listIdentifiers(DateTimeZone::EUROPE, 'FR')];

$locations = [];
foreach (DateTimeZone::listIdentifiers(DateTimeZone::ALL_WITH_BC) as $id) {
    $locations[$id] = (new DateTimeZone($id))->getLocation();
}

echo json_encode([
    'version' => timezone_version_get(),
    'all_with_bc' => DateTimeZone::listIdentifiers(DateTimeZone::ALL_WITH_BC),
    'groups' => $groups,
    'countries' => $countries,
    'country_codes' => $codes,
    'locations' => $locations,
], JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
