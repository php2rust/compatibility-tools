<?php
// sprintf()'s %g and %G conversions, without flags or width: for each
// value and precision (null: the default), [value, precision, %g, %G].
// Values are given as their var_export() text so that JSON keeps them.
$values = [
    0.0, -0.0, 1.0, -1.0, 1.25, -1.25, 0.1, 0.5, 1/3, 2/3, 10.0, 100.0, 123456.0, 1234567.0,
    12345678.9, 0.0001, 0.00001, 0.000012345, 1e-10, 1.5e-7, 1e15, 1e20, 1.7976931348623157e308,
    5e-324, 999999.5, 9999995.0, 0.99999, 123.456, -0.000123, 3.0e5, 1e6, 1e5, 99999.95,
    INF, -INF, NAN, 42, PHP_INT_MAX,
];
$cases = [];
foreach ($values as $value) {
    foreach ([null, 0, 1, 2, 3, 6, 10, 14, 17, 20, 40, 53] as $precision) {
        $p = $precision === null ? '' : '.'.$precision;
        $cases[] = [
            var_export($value, true),
            $precision,
            sprintf("%{$p}g", $value),
            sprintf("%{$p}G", $value),
        ];
    }
}
echo json_encode($cases, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES), "\n";
