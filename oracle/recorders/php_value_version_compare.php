<?php
// version_compare() results (scripts/record.sh value-version-compare) for
// php2rs_compatibility_tools::value's version module.
//
//   php php_value_version_compare.php

$versions = [
    '', '1', '1.0', '1.0.0', '1.0.1', '1.1.0', '1.2.0', '1.10', '1.9', '2',
    '3.2.1', '4.0.1', '4.17.21', '5.3.1', '5.3.2', 'not_a_version', '*',
    '1.0.0-beta', '1.0.0-alpha', '1.0.0RC1', '1.0.0rc2', '1.0.0dev', '1.0.0pl1',
    '1.0.0p', '1.0.0#', '1.0.0-patch', 'v1.0.0', '1.0.0.0', '1..0', '1.',
    '1.0-1', '1.0+1', '1a', '1b', '1#2', 'dev', 'alpha', 'RC', '#', '-',
];
$operators = ['<', 'lt', '<=', 'le', '>', 'gt', '>=', 'ge', '==', '=', 'eq', '!=', '<>', 'ne'];

$out = [];
foreach ($versions as $a) {
    foreach ($versions as $b) {
        $row = ['a' => $a, 'b' => $b, 'compare' => version_compare($a, $b), 'operators' => []];
        foreach ($operators as $op) {
            $row['operators'][$op] = version_compare($a, $b, $op);
        }
        $out[] = $row;
    }
}

echo json_encode($out, JSON_UNESCAPED_SLASHES | JSON_THROW_ON_ERROR), "\n";
