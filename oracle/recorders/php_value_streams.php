<?php
// Stream resources in php-value (crates/php2rs-compatibility-tools/src/value/stream.rs), for
// crates/php2rs-compatibility-tools/tests/value/data/streams.json (scripts/record.sh
// value-streams):
// - streams: fopen($uri, $mode) (and tmpfile()) on php://memory,
//   php://temp, data: URIs and a file, then one script of stream calls;
//   each step records its answer, the warnings and notices it raised and
//   any exception;
// - values: a stream resource as a value: casts, comparisons, gettype(),
//   var_dump(), serialize(), json_encode(), as an array key.
// A resource's id is written as "<id>" and the file's path as "<file>",
// since both differ from run to run.

error_reporting(E_ALL);

$file = sys_get_temp_dir() . '/php2rust-stream-test.txt';
$errors = [];
set_error_handler(function (int $level, string $message) use (&$errors): bool {
    $errors[] = $message;
    return true;
});

function mask(mixed $value, array $ids, string $file): mixed
{
    if (is_string($value)) {
        $value = str_replace($file, '<file>', $value);
        foreach ($ids as $id) {
            $value = preg_replace('/(Resource id #|resource\(|ID#|\()' . $id . '\b/', '${1}<id>', $value);
        }
        return $value;
    }
    if (is_array($value)) {
        return array_map(fn ($v) => mask($v, $ids, $file), $value);
    }
    return $value;
}

function step(callable $call, array &$errors): array
{
    $errors = [];
    try {
        $result = $call();
        $thrown = null;
    } catch (Throwable $e) {
        $result = null;
        $thrown = [get_class($e), $e->getMessage()];
    }
    if (is_resource($result)) {
        $result = 'resource';
    }
    return [$result, $errors, $thrown];
}

$opens = [
    ['php://memory', 'r'], ['php://memory', 'rb+'], ['php://memory', 'w'], ['php://memory', 'a+'],
    ['php://temp', 'rb+'], ['php://temp', 'r'], ['php://temp/maxmemory:16', 'w+'],
    ['data://text/plain;base64,' . base64_encode('hello world'), 'r'],
    ['data://text/plain;base64,' . base64_encode('hello world'), 'r+'],
    ['data:text/plain,hello%20world', 'rb'], ['data://text/plain,abc', 'r'],
    ['data://application/octet-stream;base64,' . base64_encode("\x00\x8b\xff"), 'rb'],
    ['data://text/plain;base64,!!!', 'r'], ['data://text/plain', 'r'],
    ['data:,abc', 'r'], ['data:text/plain;charset=utf-8,abc', 'r'], ['data:;base64,YWJj', 'r'],
    ['data://text/plain;foo=bar;base64,YWJj', 'r'], ['data:text/plain;base64,YWJ', 'r'],
    ['data:text/plain;base64,YW Jj', 'r'], ['data:a,b', 'r'], ['data:text/plain;x,abc', 'r'],
    ['data:,a+b%41', 'r'], ['data:,abc', 'w'],
    ['php://nothing', 'r'], ['php://memory', 'q'], ['PHP://Memory', 'w'], ['php://tempx', 'r'],
    ['<file>', 'r'], ['<file>', 'r+'], ['<file>', 'w'], ['<file>', 'w+'], ['<file>', 'a'], ['<file>', 'a+'],
    ['<file>', 'x+'], ['<file>', 'c+'], ['<file>', 'rb'], ['<file>', 'rw'], ['<file>', 'q'], ['<file>', ''],
    ['<missing>', 'r'], ['<missing>', 'x+'], ['<missing>', 'c'],
    ['<tmpfile>', ''],
];

$streams = [];
foreach ($opens as [$uri, $mode]) {
    @unlink($file);
    if ($uri === '<file>' && $mode !== 'x+') {
        file_put_contents($file, '0123456789');
    }
    $path = match ($uri) {
        '<file>', '<missing>' => $file,
        default => $uri,
    };
    $errors = [];
    $f = $uri === '<tmpfile>' ? tmpfile() : fopen($path, $mode);
    $openErrors = $errors;
    if ($f === false) {
        $streams[] = [$uri, $mode, false, mask($openErrors, [], $file), []];
        continue;
    }
    $ids = [(int) $f];
    $meta = stream_get_meta_data($f);
    if ($uri === '<tmpfile>') {
        $meta['uri'] = '<tmpfile>';
    }
    $steps = [];
    $script = [
        ['meta', fn () => $meta],
        ['is_resource', fn () => is_resource($f)],
        ['get_resource_type', fn () => get_resource_type($f)],
        ['gettype', fn () => gettype($f)],
        ['get_debug_type', fn () => get_debug_type($f)],
        ['feof', fn () => feof($f)],
        ['ftell', fn () => ftell($f)],
        ['fread 4', fn () => fread($f, 4)],
        ['feof', fn () => feof($f)],
        ['fwrite hello world', fn () => fwrite($f, 'hello world')],
        ['ftell', fn () => ftell($f)],
        ['rewind', fn () => rewind($f)],
        ['fread 5', fn () => fread($f, 5)],
        ['feof', fn () => feof($f)],
        ['fread 100', fn () => fread($f, 100)],
        ['feof', fn () => feof($f)],
        ['ftell', fn () => ftell($f)],
        ['fread 1', fn () => fread($f, 1)],
        ['feof', fn () => feof($f)],
        ['fseek 2', fn () => fseek($f, 2)],
        ['feof', fn () => feof($f)],
        ['stream_get_contents', fn () => stream_get_contents($f)],
        ['feof', fn () => feof($f)],
        ['fseek -3 end', fn () => fseek($f, -3, SEEK_END)],
        ['fread 10', fn () => fread($f, 10)],
        ['fseek 1 cur', fn () => fseek($f, 1, SEEK_CUR)],
        ['ftell', fn () => ftell($f)],
        ['fseek -100', fn () => fseek($f, -100)],
        ['ftell', fn () => ftell($f)],
        ['fseek 20', fn () => fseek($f, 20)],
        ['ftell', fn () => ftell($f)],
        ['fwrite XY', fn () => fwrite($f, 'XY')],
        ['ftell', fn () => ftell($f)],
        ['stream_get_contents -1 0', fn () => stream_get_contents($f, -1, 0)],
        ['stream_get_contents 3 1', fn () => stream_get_contents($f, 3, 1)],
        ['stream_get_contents null 50', fn () => stream_get_contents($f, null, 50)],
        ['rewind', fn () => rewind($f)],
        ['fread 3', fn () => fread($f, 3)],
        ['feof', fn () => feof($f)],
        ['stream_get_contents 2', fn () => stream_get_contents($f, 2)],
        ['feof', fn () => feof($f)],
        ['stream_get_contents 0', fn () => stream_get_contents($f, 0)],
        ['stream_get_contents -2', fn () => stream_get_contents($f, -2)],
        ['fread 0', fn () => fread($f, 0)],
        ['fwrite empty', fn () => fwrite($f, '')],
        ['fclose', fn () => fclose($f)],
        ['is_resource', fn () => is_resource($f)],
        ['get_resource_type', fn () => get_resource_type($f)],
        ['gettype', fn () => gettype($f)],
        ['get_debug_type', fn () => get_debug_type($f)],
        ['fread 1', fn () => fread($f, 1)],
        ['fwrite a', fn () => fwrite($f, 'a')],
        ['feof', fn () => feof($f)],
        ['ftell', fn () => ftell($f)],
        ['fseek 0', fn () => fseek($f, 0)],
        ['rewind', fn () => rewind($f)],
        ['stream_get_contents', fn () => stream_get_contents($f)],
        ['stream_get_meta_data', fn () => stream_get_meta_data($f)],
        ['fclose', fn () => fclose($f)],
    ];
    foreach ($script as [$name, $call]) {
        $steps[] = [$name, ...mask(step($call, $errors), $ids, $file)];
    }
    if ($uri === '<file>' || $uri === '<missing>') {
        $steps[] = ['file contents', is_file($file) ? file_get_contents($file) : false, [], null];
    }
    $streams[] = [$uri, $mode, true, mask($openErrors, $ids, $file), $steps];
}
@unlink($file);

// A resource as a value.
$a = fopen('php://memory', 'r+');
$b = fopen('php://memory', 'r+');
$ids = [(int) $a, (int) $b];
ob_start();
var_dump($a);
$dump = ob_get_clean();
$values = [
    ['(int) is the id', (int) $a === $ids[0]],
    ['(string)', (string) $a],
    ['(bool)', (bool) $a],
    ['(float) is the id', (float) $a === (float) $ids[0]],
    ['== its id', $a == $ids[0]],
    ['== its id as string', $a == (string) $ids[0]],
    ['== "Resource id #N"', $a == "Resource id #{$ids[0]}"],
    ['== true', $a == true],
    ['== null', $a == null],
    ['== itself', $a == $a],
    ['== another', $a == $b],
    ['=== itself', $a === $a],
    ['=== another', $a === $b],
    ['<=> another', $a <=> $b],
    ['id order', $ids[0] < $ids[1]],
    ['var_dump', $dump],
    ['serialize', serialize($a)],
    ['serialize in array', serialize([$a])],
    ['json_encode', json_encode($a)],
    ['json_last_error_msg', json_last_error_msg()],
    ['json_encode partial', json_encode([$a, 1], JSON_PARTIAL_OUTPUT_ON_ERROR)],
    ['is_scalar', is_scalar($a)],
    ['empty', empty($a)],
];
$errors = [];
$array = [];
$array[$a] = 'x';
$values[] = ['array key', array_keys($array) === [$ids[0]], $errors];
fclose($a);
$values[] = ['closed (string)', (string) $a];
$values[] = ['closed (int) is the id', (int) $a === $ids[0]];
$values[] = ['closed (bool)', (bool) $a];
ob_start();
var_dump($a);
$values[] = ['closed var_dump', ob_get_clean()];
$values[] = ['closed == itself', $a == $a];

echo json_encode([
    'streams' => $streams,
    'values' => mask($values, $ids, $file),
], JSON_PRETTY_PRINT | JSON_THROW_ON_ERROR | JSON_INVALID_UTF8_SUBSTITUTE), "\n";
