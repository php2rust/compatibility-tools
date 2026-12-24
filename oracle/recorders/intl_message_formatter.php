<?php
// ext/intl's MessageFormatter on ICU 78.3 (crates/php2rs-compatibility-tools/tests/intl_format/data/message_formatter.json,
// scripts/record.sh intl-format-message, the php-icu78 service):
//
// - cases: [locale, pattern, arguments]; for each, what the constructor
//   does (the exception's class and message, intl_get_error_code() and
//   intl_get_error_message() when it fails) and what format($arguments)
//   returns (a string, or false with getErrorCode() and getErrorMessage());
// - The arguments are a PHP array written as a list of [key, value] pairs
//   (keys keep their type); a value is a JSON scalar, or
//   {"date": "<ISO 8601>"} for a DateTime, {"float": "<repr>"} for a
//   float that JSON cannot hold (INF, NAN, -0.0), {"array": [...]} and
//   {"object": "stdClass"}.
//
// The time zone is UTC (date.timezone and the intl default).

ini_set('display_errors', 'stderr');
ini_set('date.timezone', 'UTC');
ini_set('intl.default_locale', 'en_US');
Locale::setDefault('en_US');
date_default_timezone_set('UTC');

function decode_value($v)
{
    if (is_array($v)) {
        if (array_key_exists('date', $v)) {
            return new DateTimeImmutable($v['date']);
        }
        if (array_key_exists('float', $v)) {
            return match ($v['float']) { 'INF' => INF, '-INF' => -INF, 'NAN' => NAN, '-0.0' => -0.0, default => (float) $v['float'] };
        }
        if (array_key_exists('array', $v)) {
            return array_map('decode_value', $v['array']);
        }
        if (array_key_exists('object', $v)) {
            return new stdClass();
        }
    }
    return $v;
}

function encode_result($r)
{
    if (is_float($r)) {
        return ['float' => var_export($r, true)];
    }
    return $r;
}

$cases = json_decode(file_get_contents(__DIR__.'/intl_message_formatter_cases.json'), true, 512, JSON_THROW_ON_ERROR);

$out = ['icu' => INTL_ICU_VERSION, 'php' => PHP_VERSION, 'cases' => []];
foreach ($cases as [$locale, $pattern, $args]) {
    $arguments = [];
    foreach ($args as [$k, $v]) {
        $arguments[$k] = decode_value($v);
    }
    $row = ['locale' => $locale, 'pattern' => $pattern, 'args' => $args];
    try {
        $formatter = new MessageFormatter($locale, $pattern);
        $row['construct'] = null;
    } catch (Throwable $e) {
        $row['construct'] = ['class' => $e::class, 'message' => $e->getMessage(), 'code' => intl_get_error_code(), 'error' => intl_get_error_message()];
        $out['cases'][] = $row;
        continue;
    }
    $row['pattern_back'] = $formatter->getPattern();
    set_error_handler(static function ($no, $str) use (&$row) { $row['warnings'][] = $str; return true; });
    try {
        $r = $formatter->format($arguments);
    } catch (Throwable $e) {
        $r = null;
        $row['throws'] = ['class' => $e::class, 'message' => $e->getMessage()];
    }
    restore_error_handler();
    $row['result'] = $r;
    if (false === $r) {
        $row['code'] = $formatter->getErrorCode();
        $row['error'] = $formatter->getErrorMessage();
    }
    $out['cases'][] = $row;
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE | JSON_PRESERVE_ZERO_FRACTION | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
