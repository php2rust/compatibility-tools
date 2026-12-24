<?php
// mt_srand(), mt_rand(), mt_rand($min, $max) and shuffle() answers for
// crates/php2rs-compatibility-tools/tests/value/data/mt_rand.json (scripts/record.sh
// value-mt-rand): for each seed, 20 draws of mt_rand(), then (seeded again)
// 20 draws in each range, then (seeded again) shuffle() of lists of 1 to
// 12 values.

error_reporting(E_ALL);

$seeds = [0, 1, 2, 42, 987, -1, 4294967295, 4294967296, PHP_INT_MAX, PHP_INT_MIN, 20261217];
$ranges = [[0, 0], [1, 1], [1, 2], [1, 3], [1, 10], [0, 255], [-5, 5], [1, 1000], [0, 2147483647],
    [0, 4294967295], [0, 4294967296], [-2147483648, 2147483647], [PHP_INT_MIN, PHP_INT_MAX], [0, PHP_INT_MAX], [5, 1]];
$out = [];
foreach ($seeds as $seed) {
    $row = ['seed' => $seed];
    mt_srand($seed);
    for ($i = 0; $i < 20; ++$i) {
        $row['mt_rand'][] = mt_rand();
    }
    foreach ($ranges as [$min, $max]) {
        mt_srand($seed);
        $draws = [];
        try {
            for ($i = 0; $i < 20; ++$i) {
                $draws[] = mt_rand($min, $max);
            }
        } catch (\Throwable $e) {
            $draws = ['throws' => [$e::class, $e->getMessage()]];
        }
        $row['ranges'][] = ['min' => $min, 'max' => $max, 'draws' => $draws];
    }
    foreach (range(1, 12) as $n) {
        mt_srand($seed);
        $list = range(0, $n - 1);
        shuffle($list);
        $row['shuffle'][] = $list;
    }
    $out[] = $row;
}
echo json_encode($out, JSON_PRETTY_PRINT), "\n";
