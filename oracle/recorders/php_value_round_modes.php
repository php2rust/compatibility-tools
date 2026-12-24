<?php

// Records round() with each rounding mode, for tests/value/round_modes.rs.
// Floats are written as the hex of their bytes. A record is the number, the
// precision and the result of each mode, in the order of
// RoundingMode::cases().

function digits(int $count): string
{
    $digits = '';
    while ($count-- > 0) {
        $digits .= mt_rand(0, 9);
    }

    return $digits;
}

/** The float `$steps` floats after `$float`. */
function neighbour(float $float, int $steps): float
{
    return unpack('E', pack('J', unpack('J', pack('E', $float))[1] + $steps))[1];
}

function number(int $precision): float
{
    $exponent = 'e'.-$precision;
    switch (mt_rand(0, 6)) {
        case 0: // Exact at this precision,
            return (float) (mt_rand(0, 99999).$exponent);
        case 1: // next to that,
            return neighbour((float) (mt_rand(1, 99999).$exponent), mt_rand(-2, 2));
        case 2: // a tie,
        case 3:
            return (float) (mt_rand(0, 99999).'.5'.$exponent);
        case 4: // next to a tie,
            return neighbour((float) (mt_rand(0, 99999).'.5'.$exponent), mt_rand(-2, 2));
        case 5: // with 15 or 16 digits,
            return neighbour((float) (mt_rand(1, 99999999).digits(mt_rand(6, 8)).'.5'.$exponent), mt_rand(-2, 2));
        default: // or anything.
            return (float) (digits(mt_rand(1, 6)).'.'.digits(mt_rand(1, 8)));
    }
}

function hex(float $number): string
{
    return bin2hex(pack('E', $number));
}

function record(float $number, int $precision): array
{
    $results = array_map(static fn (RoundingMode $mode) => hex(round($number, $precision, $mode)), RoundingMode::cases());

    return [hex($number), $precision, ...$results];
}

mt_srand((int) ($argv[1] ?? 1));
$recorded = ['modes' => array_column(RoundingMode::cases(), 'name'), 'cases' => []];
for ($i = 0; $i < (int) ($argv[2] ?? 3000); ++$i) {
    $precision = 0 === $i % 10 ? mt_rand(-30, 30) : mt_rand(-3, 8);
    $number = number($precision);
    $recorded['cases'][] = record(1 === mt_rand(0, 1) ? -$number : $number, $precision);
}
foreach ([0.0, -0.0, NAN, INF, -INF, 0.5, -0.5, 0.49999999999999994, 0.1, -0.1, 5e-324, PHP_FLOAT_MAX, 1e15, 123456789012345678.0] as $number) {
    foreach ([0, 1, -1, 22, 23, -23, 308, 309, -309, -400] as $precision) {
        $recorded['cases'][] = record($number, $precision);
    }
}
echo json_encode($recorded, JSON_THROW_ON_ERROR), "\n";
