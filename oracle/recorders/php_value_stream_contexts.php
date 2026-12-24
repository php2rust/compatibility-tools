<?php
// Stream context options on stream resources in php-value
// (crates/php2rs-compatibility-tools/src/value/stream.rs), for
// crates/php2rs-compatibility-tools/tests/value/data/stream_contexts.json (scripts/record.sh
// value-stream-contexts). Each case opens a stream, then runs a list of
// steps; each step records its answer, the warnings and deprecations it
// raised and any exception. Steps:
// - ["set", wrapper, option, value]: stream_context_set_option() with 4 arguments;
// - ["set3", wrapper, option]: the same with 3 arguments;
// - ["set_array", options]: stream_context_set_option() with 2 arguments;
// - ["set_array_option", options, option]: with an array and an option name;
// - ["set_options", options]: stream_context_set_options();
// - ["get"]: stream_context_get_options();
// - ["meta"]: stream_get_meta_data();
// - ["close"]: fclose().
// Step arguments and answers are typed as lib/typed.php does.

error_reporting(E_ALL);

require __DIR__ . '/lib/typed.php';

$errors = [];
set_error_handler(function (int $level, string $message) use (&$errors): bool {
    $errors[] = $message;
    return true;
});

function run(array $step, $f): mixed
{
    return match ($step[0]) {
        'set' => stream_context_set_option($f, $step[1], $step[2], $step[3]),
        'set3' => stream_context_set_option($f, $step[1], $step[2]),
        'set_array' => stream_context_set_option($f, $step[1]),
        'set_array_option' => stream_context_set_option($f, $step[1], $step[2]),
        'set_options' => stream_context_set_options($f, $step[1]),
        'get' => stream_context_get_options($f),
        'meta' => stream_get_meta_data($f),
        'close' => fclose($f),
    };
}

$cases = [
    'fresh memory stream' => ['php://memory', 'r+', [['get']]],
    'fresh temp stream' => ['php://temp', 'r+', [['get']]],
    'fresh data stream' => ['data:,abc', 'r', [['get']]],
    'set then get' => ['php://memory', 'r+', [
        ['set', 'http', 'filename', 'test.txt'],
        ['set', 'http', 'content_type', 'text/plain'],
        ['get'],
    ]],
    'set replaces an option in place' => ['php://memory', 'r+', [
        ['set', 'http', 'filename', 'a.txt'],
        ['set', 'ssl', 'verify_peer', false],
        ['set', 'http', 'content_type', 'text/plain'],
        ['set', 'http', 'filename', 'b.txt'],
        ['get'],
    ]],
    'values of any type' => ['php://memory', 'r+', [
        ['set', 'http', 'header', ['A: 1', 'B: 2']],
        ['set', 'http', 'timeout', 1.5],
        ['set', 'http', 'max_redirects', 3],
        ['set', 'http', 'proxy', null],
        ['get'],
    ]],
    'empty names' => ['php://memory', 'r+', [
        ['set', '', '', 'x'],
        ['get'],
    ]],
    'options do not change the meta data' => ['php://memory', 'r+', [
        ['set', 'http', 'filename', 'test.txt'],
        ['meta'],
    ]],
    'set with an array (deprecated)' => ['php://memory', 'r+', [
        ['set', 'http', 'filename', 'a.txt'],
        ['set_array', ['http' => ['a' => 1], 'ftp' => ['b' => 2]]],
        ['get'],
    ]],
    'set_options' => ['php://memory', 'r+', [
        ['set_options', ['http' => ['filename' => 'a.txt', 'method' => 'POST'], 'ssl' => ['verify_peer' => true]]],
        ['set_options', ['http' => ['method' => 'PUT']]],
        ['get'],
    ]],
    'set_options with an empty array' => ['php://memory', 'r+', [
        ['set_options', []],
        ['get'],
    ]],
    'set_options with integer keys' => ['php://memory', 'r+', [
        ['set_options', [['a' => 1]]],
        ['set_options', ['http' => [1 => 'x']]],
        ['get'],
    ]],
    'set_options with a scalar wrapper' => ['php://memory', 'r+', [
        ['set_options', ['http' => ['a' => 1], 'ftp' => 1]],
        ['get'],
    ]],
    'set with an array of a scalar wrapper' => ['php://memory', 'r+', [
        ['set_array', ['http' => 1]],
        ['get'],
    ]],
    'set without a value' => ['php://memory', 'r+', [
        ['set3', 'http', 'filename'],
        ['get'],
    ]],
    'set with an array and an option name' => ['php://memory', 'r+', [
        ['set_array_option', ['http' => ['a' => 1]], 'x'],
        ['get'],
    ]],
    'closed stream' => ['php://memory', 'r+', [
        ['set', 'http', 'filename', 'a.txt'],
        ['close'],
        ['get'],
        ['set', 'http', 'filename', 'b.txt'],
        ['set_options', ['http' => ['a' => 1]]],
    ]],
];

$out = [];
foreach ($cases as $name => [$uri, $mode, $steps]) {
    $f = fopen($uri, $mode);
    $recorded = [];
    foreach ($steps as $step) {
        $errors = [];
        try {
            $result = run($step, $f);
            $thrown = null;
        } catch (Throwable $e) {
            $result = null;
            $thrown = [get_class($e), $e->getMessage()];
        }
        $recorded[] = [
            [$step[0], ...array_map('typed_value', \array_slice($step, 1))],
            typed_value($result),
            $errors,
            $thrown,
        ];
    }
    $out[] = [$name, $uri, $mode, $recorded];
}

echo json_encode($out, JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR), "\n";
