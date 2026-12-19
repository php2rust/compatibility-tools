<?php
// The constants of the curl extension, and curl_version().
//
// Run on PHP 8.4.27 with curl-sys's libcurl 8.22.0 (curl.Dockerfile).

$constants = get_defined_constants(true)['curl'];
ksort($constants);
$errors = static fn (string $function, int $last) => array_map($function, range(-1, $last));
echo json_encode([
    'constants' => $constants,
    'version' => curl_version(),
    'strerror' => $errors('curl_strerror', 102),
    'multi_strerror' => $errors('curl_multi_strerror', 15),
    'share_strerror' => $errors('curl_share_strerror', 7),
], \JSON_PRETTY_PRINT | \JSON_UNESCAPED_SLASHES | \JSON_THROW_ON_ERROR), "\n";
